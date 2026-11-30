//! Reconcile only existing account links, after an authenticated full snapshot.
//! The snapshot is a projection: server preparation must confirm that changed
//! fields are exactly representable before any local archive change.
use super::chart_archive_delete::{
    stored_chart_matches, LifecycleTransport, LIFECYCLE_ENDPOINT, MAX_LIFECYCLE_RESPONSE,
};
use super::*;
use crate::android_chart_snapshot::{RemoteChart, VerifiedSnapshot};
use crate::android_connected_session::{self, SessionTransport, VerifiedSession};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MAX_NETWORK_CHECKS: usize = 3;
const MAX_UNRESOLVED: usize = 100;

struct Link {
    id: String,
    remote: String,
    chart: ChartRecordV1,
    pending: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Unresolved {
    chart_id: String,
    remote_id: String,
    reason: &'static str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InboundReport {
    updated: usize,
    blocked: usize,
    verified: Vec<String>,
    unresolved: Vec<Unresolved>,
    unresolved_truncated: bool,
    more: bool,
    interrupted: bool,
}
pub(crate) struct Pass {
    pub(crate) report: InboundReport,
    pub(crate) next: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Prepared {
    contract_version: u8,
    sync_id: String,
    chart_token: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServerError {
    error: String,
}

fn links(paths: &ArchivePaths, keys: &dyn KeyStore, profile: &str) -> Result<Vec<Link>, Failure> {
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let archive = open_session(paths, keys)?;
    let version: i64 = archive
        .connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| classify(&e))?;
    if version == SCHEMA_VERSION {
        return Ok(Vec::new());
    }
    let mut statement=archive.connection.prepare("SELECT l.chart_id,l.remote_sync_id,s.name,s.utc_iso,s.time_zone,s.lat_micro,s.lng_micro,s.place_name FROM chart_sync_create_links l JOIN saved_charts s ON s.id=l.chart_id WHERE l.profile_ref=?1 ORDER BY l.chart_id").map_err(|e|classify(&e))?;
    let rows = statement
        .query_map([profile], |r| {
            let id: String = r.get(0)?;
            Ok((
                id.clone(),
                r.get::<_, String>(1)?,
                ChartRecordV1 {
                    id,
                    name: r.get(2)?,
                    utc_iso: r.get(3)?,
                    time_zone: r.get(4)?,
                    lat_micro: r.get(5)?,
                    lng_micro: r.get(6)?,
                    place_name: r.get(7)?,
                },
            ))
        })
        .map_err(|e| classify(&e))?;
    let mut result = Vec::new();
    for row in rows {
        let (id, remote, chart) = row.map_err(|e| classify(&e))?;
        if !valid_id(&id)
            || !valid_id(&remote)
            || !valid_record(&chart)
            || result.len() >= MAX_CHARTS as usize
        {
            return Err("archive_corrupt");
        }
        let mut pending: bool = archive
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE chart_id=?1)",
                [&id],
                |r| r.get(0),
            )
            .map_err(|e| classify(&e))?;
        if version >= DELETE_SCHEMA_VERSION {
            pending |= archive
                .connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1)",
                    [&id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(|e| classify(&e))?;
        }
        if version >= UPDATE_SCHEMA_VERSION {
            pending |= archive
                .connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1)",
                    [&id],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(|e| classify(&e))?;
        }
        result.push(Link {
            id,
            remote,
            chart,
            pending,
        });
    }
    Ok(result)
}

fn new_mutation() -> Result<String, Failure> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "unavailable")?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!("{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],bytes[1],bytes[2],bytes[3],bytes[4],bytes[5],bytes[6],bytes[7],bytes[8],bytes[9],bytes[10],bytes[11],bytes[12],bytes[13],bytes[14],bytes[15]))
}

/// A fold or gap cannot be inferred. No time, coordinate or text is rounded.
fn projected(local_id: &str, remote: &RemoteChart) -> Option<ChartRecordV1> {
    if remote.place_mode != "manual" {
        return None;
    }
    let (time, zone, lat, lng) = (
        remote.local_time.as_ref()?,
        remote.time_zone.as_ref()?,
        remote.latitude?,
        remote.longitude?,
    );
    let civil: jiff::civil::DateTime = format!("{}T{}", remote.local_date, time).parse().ok()?;
    let tz = jiff::tz::TimeZone::get(zone).ok()?;
    let utc = tz
        .to_ambiguous_timestamp(civil)
        .unambiguous()
        .ok()?
        .to_string();
    let chart = ChartRecordV1 {
        id: local_id.into(),
        name: remote.name.clone(),
        utc_iso: utc,
        time_zone: zone.clone(),
        lat_micro: lat,
        lng_micro: lng,
        place_name: remote.place_name.clone(),
    };
    valid_record(&chart).then_some(chart)
}

fn same_chart(a: &ChartRecordV1, b: &ChartRecordV1) -> bool {
    let a_time = a.utc_iso.parse::<jiff::Timestamp>();
    let b_time = b.utc_iso.parse::<jiff::Timestamp>();
    matches!((a_time,b_time),(Ok(x),Ok(y)) if x==y)
        && a.id == b.id
        && a.name == b.name
        && a.time_zone == b.time_zone
        && a.lat_micro == b.lat_micro
        && a.lng_micro == b.lng_micro
        && a.place_name == b.place_name
}

fn baseline(chart: &ChartRecordV1) -> Result<serde_json::Value, Failure> {
    let utc: jiff::Timestamp = chart.utc_iso.parse().map_err(|_| "invalid_request")?;
    if utc.subsec_nanosecond() != 0 {
        return Err("invalid_request");
    }
    let tz = jiff::tz::TimeZone::get(&chart.time_zone).map_err(|_| "invalid_request")?;
    let civil = utc.to_zoned(tz).datetime().to_string();
    let (date, time) = civil.split_once('T').ok_or("invalid_request")?;
    // Server verifies this civil/UTC pairing and exact underlying precision.
    Ok(
        serde_json::json!({"mutationId":new_mutation()?,"name":chart.name,"localDate":date,"localTime":time,
        "timeUnknown":false,"utcIso":utc.to_string(),"timeZone":chart.time_zone,"latMicro":chart.lat_micro,
        "lngMicro":chart.lng_micro,"placeName":chart.place_name,"groups":[]}),
    )
}

enum Check {
    Match,
    Missing,
    Unresolved,
    Interrupted,
}
fn check<T: LifecycleTransport>(
    transport: &T,
    session: &VerifiedSession,
    link: &Link,
    chart: &ChartRecordV1,
) -> Result<Check, Failure> {
    let payload = match baseline(chart) {
        Ok(v) => v,
        Err("invalid_request") => return Ok(Check::Unresolved),
        Err(e) => return Err(e),
    };
    let body = Zeroizing::new(
        serde_json::to_string(
            &serde_json::json!({"operation":"prepareUpdate","syncId":link.remote,"chart":payload}),
        )
        .map_err(|_| "unavailable")?,
    );
    let response = match transport.post_lifecycle(
        LIFECYCLE_ENDPOINT,
        session.bearer(),
        &body,
        Duration::from_secs(10),
        MAX_LIFECYCLE_RESPONSE,
    ) {
        Ok(v) => v,
        Err(_) => return Ok(Check::Interrupted),
    };
    if response.status == 400 {
        return Ok(Check::Unresolved);
    }
    if response.body.is_empty()
        || response.body.len() > MAX_LIFECYCLE_RESPONSE
        || !matches!(
            response.content_type.to_ascii_lowercase().as_str(),
            "application/json" | "application/json; charset=utf-8"
        )
    {
        return Ok(Check::Interrupted);
    }
    if response.status == 404 || response.status == 409 {
        let error: ServerError = match serde_json::from_slice(&response.body) {
            Ok(v) => v,
            Err(_) => return Ok(Check::Interrupted),
        };
        return Ok(match (response.status, error.error.as_str()) {
            (404, "not_found") => Check::Missing,
            (409, "conflict") => Check::Unresolved,
            _ => Check::Interrupted,
        });
    }
    if response.status != 200 {
        return Ok(Check::Interrupted);
    }
    let reply: Prepared = match serde_json::from_slice(&response.body) {
        Ok(v) => v,
        Err(_) => return Ok(Check::Interrupted),
    };
    if reply.contract_version != 1
        || reply.sync_id != link.remote
        || reply.chart_token.len() != 64
        || !reply
            .chart_token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Ok(Check::Interrupted);
    }
    Ok(Check::Match)
}

fn apply(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    profile: &str,
    link: &Link,
    chart: &ChartRecordV1,
    revision: u64,
    now: &impl Fn() -> Instant,
    session: &VerifiedSession,
) -> Result<(), Failure> {
    if session.remaining_seconds(now()) == 0 || session.profile_ref() != profile {
        return Err("authorization");
    }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut archive = open_session(paths, keys)?;
    let tx = archive
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| classify(&e))?;
    let version: i64 = tx
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| classify(&e))?;
    if !stored_chart_matches(&tx, &link.chart)? {
        return Err("sync_conflict");
    }
    let linked:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3)",params![link.id,profile,link.remote],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !linked {
        return Err("sync_conflict");
    }
    let create: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE chart_id=?1)",
            [&link.id],
            |r| r.get(0),
        )
        .map_err(|e| classify(&e))?;
    let delete = if version >= DELETE_SCHEMA_VERSION {
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1)",
            [&link.id],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|e| classify(&e))?
    } else {
        false
    };
    let update = if version >= UPDATE_SCHEMA_VERSION {
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1)",
            [&link.id],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|e| classify(&e))?
    } else {
        false
    };
    if create || delete || update {
        return Err("sync_conflict");
    }
    if chart.id != link.id || !valid_record(chart) || revision == 0 {
        return Err("invalid_request");
    }
    let updated_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "archive_unavailable")?
        .as_millis();
    let updated_at = i64::try_from(updated_at).map_err(|_| "archive_unavailable")?;
    tx.execute("UPDATE saved_charts SET name=?2,utc_iso=?3,time_zone=?4,lat_micro=?5,lng_micro=?6,place_name=?7,updated_at_ms=MAX(updated_at_ms,?8) WHERE id=?1",params![link.id,chart.name,chart.utc_iso,chart.time_zone,chart.lat_micro,chart.lng_micro,chart.place_name,updated_at]).map_err(|e|classify(&e))?;
    tx.execute(
        "UPDATE chart_sync_create_links SET revision=?1 WHERE chart_id=?2 AND profile_ref=?3",
        params![revision.to_string(), link.id, profile],
    )
    .map_err(|e| classify(&e))?;
    if session.remaining_seconds(now()) == 0 {
        return Err("authorization");
    }
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &archive.connection)
}

pub(crate) fn run<T: LifecycleTransport + SessionTransport>(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &VerifiedSession,
    snapshot: &VerifiedSnapshot,
    transport: &T,
    after: Option<&str>,
    now: impl Fn() -> Instant,
) -> Result<Pass, Failure> {
    if session.remaining_seconds(now()) == 0 || snapshot.profile_ref() != session.profile_ref() {
        return Err("authorization");
    }
    if after.is_some_and(|id| !valid_id(id)) {
        return Err("invalid_request");
    }
    let profile = session.profile_ref();
    let remote = snapshot.remote_charts().map_err(|_| "unavailable")?;
    let remote: HashMap<&str, &RemoteChart> = remote
        .iter()
        .map(|chart| (chart.id.as_str(), chart))
        .collect();
    let mut report = InboundReport {
        updated: 0,
        blocked: 0,
        verified: vec![],
        unresolved: vec![],
        unresolved_truncated: false,
        more: false,
        interrupted: false,
    };
    let mut checked = 0;
    let mut last = after.map(str::to_owned);
    for link in links(paths, keys, profile)? {
        if after.is_some_and(|id| link.id.as_str() <= id) {
            continue;
        }
        if link.pending {
            last = Some(link.id);
            continue;
        }
        let candidate = match remote.get(link.remote.as_str()) {
            Some(remote) => match projected(&link.id, remote) {
                Some(chart) => Some((chart, remote.revision)),
                None => {
                    if report.unresolved.len() < MAX_UNRESOLVED {
                        report.unresolved.push(Unresolved {
                            chart_id: link.id.clone(),
                            remote_id: link.remote.clone(),
                            reason: "unsupported",
                        });
                    } else {
                        report.unresolved_truncated = true;
                    }
                    last = Some(link.id);
                    continue;
                }
            },
            None => {
                // Snapshot absence or a generic HTTP 404 alone is not an
                // authenticated tombstone. Preserve the local chart.
                if report.unresolved.len() < MAX_UNRESOLVED {
                    report.unresolved.push(Unresolved {
                        chart_id: link.id.clone(),
                        remote_id: link.remote.clone(),
                        reason: "missing",
                    });
                } else {
                    report.unresolved_truncated = true;
                }
                last = Some(link.id);
                continue;
            }
        };
        if !session.scope().can_write() {
            report.blocked += 1;
            last = Some(link.id);
            continue;
        }
        if checked >= MAX_NETWORK_CHECKS {
            report.more = true;
            break;
        }
        checked += 1;
        android_connected_session::revalidate(transport, session, &now)
            .map_err(|_| "authorization")?;
        let checked_chart = candidate
            .as_ref()
            .map(|(chart, _)| chart)
            .unwrap_or(&link.chart);
        let result = check(transport, session, &link, checked_chart)?;
        android_connected_session::revalidate(transport, session, &now)
            .map_err(|_| "authorization")?;
        match (candidate.as_ref(), result) {
            (Some((chart, revision)), Check::Match) => {
                if !same_chart(&link.chart, chart) {
                    apply(paths, keys, profile, &link, chart, *revision, &now, session)?;
                    report.updated += 1;
                }
                report.verified.push(link.id.clone());
            }
            (_, Check::Interrupted) => {
                report.interrupted = true;
                break;
            }
            _ => {
                if report.unresolved.len() < MAX_UNRESOLVED {
                    report.unresolved.push(Unresolved {
                        chart_id: link.id.clone(),
                        remote_id: link.remote.clone(),
                        reason: "changed",
                    });
                } else {
                    report.unresolved_truncated = true;
                }
            }
        }
        last = Some(link.id);
    }
    let next = if report.more || report.interrupted {
        last
    } else {
        None
    };
    Ok(Pass { report, next })
}

#[cfg(test)]
mod tests {
    use super::super::chart_archive_delete::LifecycleResponse;
    use super::*;
    use crate::android_chart_snapshot::VerifiedSnapshot;
    use crate::android_connected_session::{self, SessionResponse};
    use crate::android_token_exchange::{TokenScope, UnverifiedGrant};
    use crate::archive_keys::fake::FakeKeyStore;
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    const PROFILE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    const LOCAL: &str = "11111111-1111-4111-8111-111111111111";
    const REMOTE: &str = "22222222-2222-4222-8222-222222222222";
    const MUTATION: &str = "33333333-3333-4333-8333-333333333333";
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    fn chart() -> ChartRecordV1 {
        ChartRecordV1 {
            id: LOCAL.into(),
            name: "Old".into(),
            utc_iso: "2001-02-03T04:05:06.000Z".into(),
            time_zone: "UTC".into(),
            lat_micro: 0,
            lng_micro: 0,
            place_name: String::new(),
        }
    }
    fn remote() -> serde_json::Value {
        serde_json::json!({"contractVersion":1,"syncId":REMOTE,"name":"New","kind":"unclassified",
        "birth":{"localDate":"2001-02-03","localTime":"04:05:06","timeUnknown":false,"timeZoneIana":"UTC","resolvedInstantUtc":null,"utcOffsetSeconds":null},
        "place":{"mode":"manual","label":"","cityRef":null,"latitudeMicrodegrees":0,"longitudeMicrodegrees":0},"sex":null,"groups":[],"notes":null,"isAccountChart":false,
        "revision":2,"updatedAt":"2026-11-20T12:00:00.000Z"})
    }
    fn snapshot(profile: &str, charts: Vec<serde_json::Value>) -> VerifiedSnapshot {
        let value = serde_json::json!({"contractVersion":1,"cursor":{"epoch":profile,"changeSeq":"5"},"charts":charts});
        VerifiedSnapshot::from_cached(profile, Zeroizing::new(serde_json::to_vec(&value).unwrap()))
            .ok()
            .unwrap()
    }
    struct Fixture {
        folder: PathBuf,
        paths: ArchivePaths,
        keys: FakeKeyStore,
    }
    impl Fixture {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!(
                "vs-pull-sync-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let paths = ArchivePaths::in_folder(&folder);
            let keys = FakeKeyStore::empty();
            let req = ArchiveRequestV1 {
                protocol_version: 1,
                operation: "save".into(),
                chart: Some(chart()),
                id: None,
            };
            assert_eq!(handle(&paths, &keys, &req, 1).status, "ok");
            {
                let _guard = ARCHIVE_LOCK.lock().unwrap();
                let archive = open_session(&paths, &keys).unwrap();
                archive
                    .connection
                    .execute_batch(super::super::chart_archive_sync::SYNC_SCHEMA)
                    .unwrap();
                archive
                    .connection
                    .execute(
                        "INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,'1')",
                        params![LOCAL, PROFILE, MUTATION, REMOTE],
                    )
                    .unwrap();
                persist(&paths, &keys, &archive.connection).unwrap();
            }
            Self {
                folder,
                paths,
                keys,
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp = fs::canonicalize(std::env::temp_dir()).ok();
            let path = fs::canonicalize(&self.folder).ok();
            if self
                .folder
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("vs-pull-sync-"))
                && path.as_ref().and_then(|p| p.parent()) == temp.as_deref()
                && fs::symlink_metadata(&self.folder).is_ok_and(|m| !m.file_type().is_symlink())
            {
                let _ = fs::remove_dir_all(&self.folder);
            }
        }
    }
    struct Server {
        mode: Cell<u8>,
        sessions: Cell<u8>,
        calls: RefCell<Vec<String>>,
    }
    impl SessionTransport for Server {
        fn get_session(
            &self,
            _: &str,
            _: &str,
            _: Duration,
            _: usize,
        ) -> Result<SessionResponse, ()> {
            self.sessions.set(self.sessions.get() + 1);
            let status = if self.mode.get() == 3 && self.sessions.get() > 2 {
                403
            } else {
                200
            };
            Ok(SessionResponse{status,content_type:"application/json".into(),body:format!(r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read chart_sync:charts:write","profileRef":"{PROFILE}"}}"#).into_bytes()})
        }
    }
    impl LifecycleTransport for Server {
        fn post_lifecycle(
            &self,
            _: &str,
            _: &str,
            body: &str,
            _: Duration,
            _: usize,
        ) -> Result<LifecycleResponse, ()> {
            self.calls.borrow_mut().push(body.into());
            let content_type = "application/json".into();
            let value: serde_json::Value = serde_json::from_str(body).unwrap();
            let remote = value["syncId"].as_str().unwrap();
            match self.mode.get() {
                1 => Ok(LifecycleResponse {
                    status: 409,
                    content_type,
                    body: br#"{"error":"conflict"}"#.to_vec(),
                }),
                2 => Ok(LifecycleResponse {
                    status: 404,
                    content_type,
                    body: br#"{"error":"not_found"}"#.to_vec(),
                }),
                _ => Ok(LifecycleResponse {
                    status: 200,
                    content_type,
                    body: format!(
                        r#"{{"contractVersion":1,"syncId":"{remote}","chartToken":"{}"}}"#,
                        "a".repeat(64)
                    )
                    .into_bytes(),
                }),
            }
        }
    }
    fn session(server: &Server, now: Instant) -> VerifiedSession {
        android_connected_session::verify(
            server,
            UnverifiedGrant::synthetic(
                TokenScope::ReadAndChartWrite,
                now + Duration::from_secs(60),
            ),
            || now,
        )
        .ok()
        .unwrap()
    }
    fn server(mode: u8) -> Server {
        Server {
            mode: Cell::new(mode),
            sessions: Cell::new(0),
            calls: RefCell::new(vec![]),
        }
    }
    #[test]
    fn confirmed_remote_change_updates_only_linked_owner_and_uses_exact_baseline() {
        let f = Fixture::new();
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let result = run(
            &f.paths,
            &f.keys,
            &session,
            &snapshot(PROFILE, vec![remote()]),
            &server,
            None,
            || now,
        )
        .ok()
        .unwrap();
        assert_eq!(result.report.updated, 1);
        assert!(result.report.unresolved.is_empty());
        let sent: serde_json::Value = serde_json::from_str(&server.calls.borrow()[0]).unwrap();
        assert_eq!(sent["operation"], "prepareUpdate");
        assert_eq!(sent["chart"]["name"], "New");
        assert_eq!(sent["chart"]["localDate"], "2001-02-03");
        assert_eq!(sent["chart"]["localTime"], "04:05:06");
        assert_eq!(sent["chart"]["utcIso"], "2001-02-03T04:05:06Z");
        let mut expected = chart();
        expected.name = "New".into();
        expected.utc_iso = "2001-02-03T04:05:06Z".into();
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &expected
        )
        .unwrap());
        assert!(matches!(
            run(
                &f.paths,
                &f.keys,
                &session,
                &snapshot(OTHER, vec![]),
                &server,
                None,
                || now
            ),
            Err("authorization")
        ));
    }
    #[test]
    fn missing_remote_and_server_conflict_preserve_local_data() {
        for mode in [1, 2] {
            let f = Fixture::new();
            let server = server(mode);
            let now = Instant::now();
            let session = session(&server, now);
            let result = run(
                &f.paths,
                &f.keys,
                &session,
                &snapshot(PROFILE, vec![remote()]),
                &server,
                None,
                || now,
            )
            .ok()
            .unwrap();
            assert_eq!(result.report.updated, 0);
            assert_eq!(result.report.unresolved[0].chart_id, LOCAL);
            assert!(stored_chart_matches(
                &open_session(&f.paths, &f.keys).unwrap().connection,
                &chart()
            )
            .unwrap());
            let result = run(
                &f.paths,
                &f.keys,
                &session,
                &snapshot(PROFILE, vec![]),
                &server,
                None,
                || now,
            )
            .ok()
            .unwrap();
            assert_eq!(result.report.unresolved[0].chart_id, LOCAL);
            assert_eq!(result.report.unresolved[0].reason, "missing");
            assert!(stored_chart_matches(
                &open_session(&f.paths, &f.keys).unwrap().connection,
                &chart()
            )
            .unwrap());
        }
    }
    #[test]
    fn dst_ambiguity_and_missing_permission_never_invent_data() {
        let f = Fixture::new();
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let mut value = remote();
        value["birth"]["localDate"] = "2024-10-27".into();
        value["birth"]["localTime"] = "02:30:00".into();
        value["birth"]["timeZoneIana"] = "Europe/Rome".into();
        let result = run(
            &f.paths,
            &f.keys,
            &session,
            &snapshot(PROFILE, vec![value]),
            &server,
            None,
            || now,
        )
        .ok()
        .unwrap();
        assert_eq!(result.report.unresolved[0].chart_id, LOCAL);
        assert!(server.calls.borrow().is_empty());
    }
    #[test]
    fn session_revocation_after_server_check_keeps_original() {
        let f = Fixture::new();
        let server = server(3);
        let now = Instant::now();
        let session = session(&server, now);
        assert!(matches!(
            run(
                &f.paths,
                &f.keys,
                &session,
                &snapshot(PROFILE, vec![remote()]),
                &server,
                None,
                || now
            ),
            Err("authorization")
        ));
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &chart()
        )
        .unwrap());
    }
    #[test]
    fn pending_local_mutation_blocks_remote_application_even_if_it_arrives_after_read() {
        let f = Fixture::new();
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let captured = links(&f.paths, &f.keys, PROFILE).unwrap().remove(0);
        {
            let _guard = ARCHIVE_LOCK.lock().unwrap();
            let archive = open_session(&f.paths, &f.keys).unwrap();
            archive
                .connection
                .execute_batch(super::super::chart_archive_delete::DELETE_SCHEMA)
                .unwrap();
            archive
                .connection
                .execute(
                    "INSERT INTO chart_sync_delete_outbox VALUES(?1,?2,?3,?4,?5,NULL,'pending')",
                    params![
                        LOCAL,
                        PROFILE,
                        REMOTE,
                        "44444444-4444-4444-8444-444444444444",
                        "a".repeat(64)
                    ],
                )
                .unwrap();
            persist(&f.paths, &f.keys, &archive.connection).unwrap();
        }
        let mut target = chart();
        target.name = "New".into();
        assert!(matches!(
            apply(
                &f.paths,
                &f.keys,
                PROFILE,
                &captured,
                &target,
                2,
                &|| now,
                &session
            ),
            Err("sync_conflict")
        ));
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &chart()
        )
        .unwrap());
        let result = run(
            &f.paths,
            &f.keys,
            &session,
            &snapshot(PROFILE, vec![remote()]),
            &server,
            None,
            || now,
        )
        .ok()
        .unwrap();
        assert_eq!(result.report.updated, 0);
        assert!(server.calls.borrow().is_empty());
    }
    #[test]
    fn bounded_cursor_checks_every_link_without_repeating_the_first_batch() {
        let f = Fixture::new();
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let mut charts = vec![remote()];
        for n in 4..=7 {
            let id = format!("{n:08x}-1111-4111-8111-111111111111");
            let remote_id = format!("{n:08x}-2222-4222-8222-222222222222");
            let mutation = format!("{n:08x}-3333-4333-8333-333333333333");
            let mut item = chart();
            item.id = id.clone();
            let req = ArchiveRequestV1 {
                protocol_version: 1,
                operation: "save".into(),
                chart: Some(item),
                id: None,
            };
            assert_eq!(handle(&f.paths, &f.keys, &req, 1).status, "ok");
            {
                let _guard = ARCHIVE_LOCK.lock().unwrap();
                let archive = open_session(&f.paths, &f.keys).unwrap();
                archive
                    .connection
                    .execute(
                        "INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,'1')",
                        params![id, PROFILE, mutation, remote_id],
                    )
                    .unwrap();
                persist(&f.paths, &f.keys, &archive.connection).unwrap();
            }
            let mut item = remote();
            item["syncId"] = remote_id.into();
            charts.push(item);
        }
        let snap = snapshot(PROFILE, charts);
        let first = run(&f.paths, &f.keys, &session, &snap, &server, None, || now)
            .ok()
            .unwrap();
        assert_eq!(first.report.updated, 3);
        assert!(first.report.more);
        assert!(first.next.is_some());
        let second = run(
            &f.paths,
            &f.keys,
            &session,
            &snap,
            &server,
            first.next.as_deref(),
            || now,
        )
        .ok()
        .unwrap();
        assert_eq!(second.report.updated, 2);
        assert!(!second.report.more);
        assert!(second.next.is_none());
        assert_eq!(server.calls.borrow().len(), 5);
    }
}
