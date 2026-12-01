//! Reconcile only existing account links, after an authenticated full snapshot.
//! The snapshot is a projection: server preparation must confirm that changed
//! fields are exactly representable before any local archive change.
use super::chart_archive_delete::{
    stored_chart_matches, LifecycleTransport, LIFECYCLE_ENDPOINT, MAX_LIFECYCLE_RESPONSE,
};
use super::*;
use crate::android_chart_snapshot::{RemoteChart, VerifiedSnapshot};
use crate::android_connected_session::{self, SessionTransport, VerifiedSession};
use rusqlite::OptionalExtension;
use std::collections::{HashMap,HashSet};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MAX_NETWORK_CHECKS: usize = 3;
const MAX_UNRESOLVED: usize = 100;
const MAX_IMPORT_SCAN: usize = 100;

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
    updated_ids: Vec<String>,
    blocked: usize,
    protected: usize,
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
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct ImportIssue { remote_id:String, reason:&'static str }
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct ImportedChart {chart_id:String,remote_id:String}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct ImportReport {
    imported:Vec<ImportedChart>, linked:Vec<String>, issues:Vec<ImportIssue>, more:bool, interrupted:bool, interruption:Option<&'static str>,
}
pub(crate) struct ImportPass {pub(crate) report:ImportReport,pub(crate) next:Option<String>}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConflictView {
    chart_id: String,
    draft: ChartRecordV1,
    remote: Option<RemoteChart>,
    review_token: String,
}

fn review_token(snapshot: &VerifiedSnapshot, profile: &str, id: &str, mutation: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"virgostars-conflict-review-v1\0");
    hasher.update(profile.as_bytes());
    hasher.update(id.as_bytes());
    hasher.update(mutation.as_bytes());
    hasher.update(snapshot.json());
    let mut out = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) fn conflict_view(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &VerifiedSession,
    snapshot: &VerifiedSnapshot,
    id: &str,
    now: Instant,
) -> Result<ConflictView, Failure> {
    if session.remaining_seconds(now) == 0 || snapshot.profile_ref() != session.profile_ref() {
        return Err("authorization");
    }
    let draft =
        super::chart_archive_update::conflict_draft_for_session(paths, keys, session, id, now)?;
    let remote = snapshot
        .remote_charts()
        .map_err(|_| "unavailable")?
        .into_iter()
        .find(|r| r.id == draft.remote);
    Ok(ConflictView {
        chart_id: id.into(),
        draft: draft.chart,
        remote,
        review_token: review_token(snapshot, session.profile_ref(), id, &draft.mutation),
    })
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

fn pending_creates(paths:&ArchivePaths,keys:&dyn KeyStore,profile:&str)->Result<bool,Failure> {
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let archive=open_session(paths,keys)?;
    let version:i64=archive.connection.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if version==SCHEMA_VERSION {return Ok(false);}
    archive.connection.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE profile_ref=?1)",[profile],|r|r.get(0)).map_err(|e|classify(&e))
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
    Match(String),
    Missing,
    Unresolved,
    Interrupted,
}

/// Import one verified online chart as an account-owned archive record.
/// Used by bounded foreground reconciliation after a verified snapshot.
pub(crate) fn import_one<T:LifecycleTransport+SessionTransport>(
    paths:&ArchivePaths, keys:&dyn KeyStore, session:&VerifiedSession,
    snapshot:&VerifiedSnapshot, transport:&T, remote_id:&str, now:impl Fn()->Instant,
) -> Result<String,Failure> {
    if !valid_id(remote_id) {return Err("invalid_request");}
    let profile=session.profile_ref();
    if session.remaining_seconds(now())==0 || snapshot.profile_ref()!=profile || !session.scope().can_write() {return Err("authorization");}
    if pending_creates(paths,keys,profile)? {return Err("pending_creates");}
    let remote=snapshot.remote_charts().map_err(|_|"unavailable")?.into_iter().find(|r|r.id==remote_id).ok_or("remote_missing")?;
    android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
    if let Some(link)=links(paths,keys,profile)?.into_iter().find(|link|link.remote==remote_id) {return Ok(link.id);}
    let id=new_mutation()?;let chart=projected(&id,&remote).ok_or("unsupported")?;
    let link=Link{id:id.clone(),remote:remote_id.into(),chart:chart.clone(),pending:false};
    match check(transport,session,&link,&chart)? {
        Check::Match(_)=>{},Check::Missing=>return Err("remote_missing"),
        Check::Unresolved=>return Err("review_changed"),Check::Interrupted=>return Err("network"),
    }
    android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let mut archive=open_session(paths,keys)?;
    let tx=archive.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e|classify(&e))?;
    let version:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if version==SCHEMA_VERSION {tx.execute_batch(super::chart_archive_sync::SYNC_SCHEMA).map_err(|e|classify(&e))?;}
    if version<=SYNC_SCHEMA_VERSION {tx.execute_batch(super::chart_archive_delete::DELETE_SCHEMA).map_err(|e|classify(&e))?;}
    if version<=DELETE_SCHEMA_VERSION {tx.execute_batch(super::chart_archive_update::UPDATE_SCHEMA).map_err(|e|classify(&e))?;}
    if version<=UPDATE_SCHEMA_VERSION {tx.execute_batch(OWNED_SCHEMA).map_err(|e|classify(&e))?;}
    let pending:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE profile_ref=?1)",[profile],|r|r.get(0)).map_err(|e|classify(&e))?;
    if pending {return Err("pending_creates");}
    let existing:Option<String>=tx.query_row("SELECT chart_id FROM chart_sync_create_links WHERE profile_ref=?1 AND remote_sync_id=?2",params![profile,remote_id],|r|r.get(0))
        .optional().map_err(|e|classify(&e))?;
    if let Some(existing)=existing {return if valid_id(&existing) {Ok(existing)} else {Err("archive_corrupt")};}
    let count:i64=tx.query_row("SELECT COUNT(*) FROM saved_charts",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if count>=MAX_CHARTS {return Err("archive_full");}
    let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"archive_unavailable")?.as_millis();
    let stamp=i64::try_from(stamp).map_err(|_|"archive_unavailable")?;
    let mutation=new_mutation()?;
    tx.execute("INSERT INTO saved_charts VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)",params![id,chart.name,chart.utc_iso,chart.time_zone,chart.lat_micro,chart.lng_micro,chart.place_name,stamp]).map_err(|e|classify(&e))?;
    tx.execute("INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,?5)",params![id,profile,mutation,remote_id,remote.revision.to_string()]).map_err(|e|classify(&e))?;
    tx.execute("INSERT INTO chart_account_ownership VALUES(?1,?2)",params![id,profile]).map_err(|e|classify(&e))?;
    if session.remaining_seconds(now())==0 {return Err("authorization");}
    tx.commit().map_err(|e|classify(&e))?;
    persist(paths,keys,&archive.connection).map_err(|_|"sync_unconfirmed")?;
    Ok(id)
}

/// Bounded, resumable import scan. A server rejection for one chart is
/// reported and does not starve later charts; an uncertain result is retried
/// from the previous cursor so a committed write can be discovered on replay.
/// It is scheduled only in the explicitly enabled experimental Android path.
pub(crate) fn import_pass<T:LifecycleTransport+SessionTransport>(
    paths:&ArchivePaths, keys:&dyn KeyStore, session:&VerifiedSession,
    snapshot:&VerifiedSnapshot, transport:&T, after:Option<&str>, now:impl Fn()->Instant,
) -> Result<ImportPass,Failure> {
    if after.is_some_and(|id|!valid_id(id)) {return Err("invalid_request");}
    if session.remaining_seconds(now())==0 || snapshot.profile_ref()!=session.profile_ref() || !session.scope().can_write() {return Err("authorization");}
    let profile=session.profile_ref();
    if pending_creates(paths,keys,profile)? {return Err("pending_creates");}
    let existing:HashSet<String>=links(paths,keys,profile)?.into_iter().map(|link|link.remote).collect();
    let mut remote=snapshot.remote_charts().map_err(|_|"unavailable")?;
    remote.sort_by(|a,b|a.id.cmp(&b.id));
    let mut report=ImportReport{imported:vec![],linked:vec![],issues:vec![],more:false,interrupted:false,interruption:None};
    let mut last=after.map(str::to_owned);let mut scanned=0usize;let mut attempted=0usize;
    for chart in remote {
        if after.is_some_and(|id|chart.id.as_str()<=id) {continue;}
        if scanned>=MAX_IMPORT_SCAN || (!existing.contains(&chart.id) && attempted>=MAX_NETWORK_CHECKS) {report.more=true;break;}
        scanned+=1;
        if existing.contains(&chart.id) {report.linked.push(chart.id.clone());last=Some(chart.id);continue;}
        attempted+=1;
        match import_one(paths,keys,session,snapshot,transport,&chart.id,&now) {
            Ok(id)=>report.imported.push(ImportedChart{chart_id:id,remote_id:chart.id.clone()}),
            Err("unsupported")=>report.issues.push(ImportIssue{remote_id:chart.id.clone(),reason:"unsupported"}),
            Err("review_changed"|"remote_missing")=>report.issues.push(ImportIssue{remote_id:chart.id.clone(),reason:"changed"}),
            Err("network"|"sync_unconfirmed")=>{report.interrupted=true;report.interruption=Some("retry");break;},
            Err("archive_full")=>{report.interrupted=true;report.interruption=Some("archive_full");break;},
            Err(error)=>return Err(error),
        }
        last=Some(chart.id);
    }
    let next=if report.more || report.interrupted {last} else {None};
    Ok(ImportPass{report,next})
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
    Ok(Check::Match(reply.chart_token))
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

/// Keep a missing remote chart as a device-local chart. This only removes the
/// link; it never deletes the local record or an outstanding mutation.
pub(crate) fn keep_missing<T: SessionTransport>(
    paths: &ArchivePaths, keys: &dyn KeyStore, session: &VerifiedSession,
    snapshot: &VerifiedSnapshot, transport: &T, id: &str, remote_id: &str,
    now: impl Fn() -> Instant,
) -> Result<(), Failure> {
    if !valid_id(id) || !valid_id(remote_id) { return Err("invalid_request"); }
    let profile = session.profile_ref();
    if session.remaining_seconds(now()) == 0 || snapshot.profile_ref() != profile { return Err("authorization"); }
    if snapshot.remote_charts().map_err(|_| "unavailable")?.iter().any(|chart| chart.id == remote_id) {
        return Err("review_changed");
    }
    let link = links(paths, keys, profile)?.into_iter()
        .find(|link| link.id == id && link.remote == remote_id).ok_or("review_changed")?;
    if link.pending { return Err("sync_conflict"); }
    android_connected_session::revalidate(transport, session, &now).map_err(|_| "authorization")?;
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut archive = open_session(paths, keys)?;
    let tx = archive.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e| classify(&e))?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| classify(&e))?;
    if !stored_chart_matches(&tx, &link.chart)? { return Err("review_changed"); }
    let create: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE chart_id=?1)", [id], |r| r.get(0)).map_err(|e| classify(&e))?;
    let delete = version >= DELETE_SCHEMA_VERSION && tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1)", [id], |r| r.get::<_,bool>(0)).map_err(|e| classify(&e))?;
    let update = version >= UPDATE_SCHEMA_VERSION && tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1)", [id], |r| r.get::<_,bool>(0)).map_err(|e| classify(&e))?;
    if create || delete || update { return Err("sync_conflict"); }
    let removed = tx.execute("DELETE FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3", params![id,profile,remote_id]).map_err(|e| classify(&e))?;
    if removed != 1 { return Err("review_changed"); }
    if version==OWNED_SCHEMA_VERSION {tx.execute("DELETE FROM chart_account_ownership WHERE chart_id=?1 AND profile_ref=?2",params![id,profile]).map_err(|e|classify(&e))?;}
    if session.remaining_seconds(now()) == 0 { return Err("authorization"); }
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &archive.connection).map_err(|_| "sync_unconfirmed")
}

/// Applies the reviewed server version only after another exact server check.
/// The old draft is removed atomically with the local replacement; a pending
/// or unconfirmed mutation is never discarded by this operation.
pub(crate) fn resolve_with_remote<T: LifecycleTransport + SessionTransport>(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &VerifiedSession,
    snapshot: &VerifiedSnapshot,
    transport: &T,
    id: &str,
    reviewed: &str,
    now: impl Fn() -> Instant,
) -> Result<(), Failure> {
    if reviewed.len() != 64
        || !reviewed
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid_request");
    }
    let profile = session.profile_ref();
    if session.remaining_seconds(now()) == 0 || snapshot.profile_ref() != profile {
        return Err("authorization");
    }
    let draft =
        super::chart_archive_update::conflict_draft_for_session(paths, keys, session, id, now())?;
    if review_token(snapshot, profile, id, &draft.mutation) != reviewed {
        return Err("review_changed");
    }
    let remote = snapshot
        .remote_charts()
        .map_err(|_| "unavailable")?
        .into_iter()
        .find(|r| r.id == draft.remote);
    let target = match remote.as_ref() {
        Some(remote) => Some(projected(id, remote).ok_or("unsupported")?),
        None => None,
    };
    let link = links(paths, keys, profile)?
        .into_iter()
        .find(|link| link.id == id && link.remote == draft.remote)
        .ok_or("review_changed")?;
    if !link.pending {
        return Err("review_changed");
    }
    android_connected_session::revalidate(transport, session, &now).map_err(|_| "authorization")?;
    match (
        target.as_ref(),
        check(
            transport,
            session,
            &link,
            target.as_ref().unwrap_or(&link.chart),
        )?,
    ) {
        (Some(_), Check::Match(_)) | (None, Check::Missing) => {}
        (_, Check::Interrupted) => return Err("network"),
        _ => return Err("review_changed"),
    }
    android_connected_session::revalidate(transport, session, &now).map_err(|_| "authorization")?;
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut archive = open_session(paths, keys)?;
    let tx = archive
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| classify(&e))?;
    if !stored_chart_matches(&tx, &link.chart)? {
        return Err("review_changed");
    }
    let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox u JOIN chart_sync_create_links l ON l.chart_id=u.chart_id AND l.profile_ref=u.profile_ref AND l.remote_sync_id=u.remote_sync_id WHERE u.chart_id=?1 AND u.profile_ref=?2 AND u.remote_sync_id=?3 AND u.mutation_id=?4 AND u.state='conflict')",
        params![id,profile,draft.remote,draft.mutation],|r|r.get(0)).map_err(|e|classify(&e))?;
    let deleting: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1)",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| classify(&e))?;
    if !valid || deleting {
        return Err("review_changed");
    }
    let removed=tx.execute("DELETE FROM chart_sync_update_outbox WHERE chart_id=?1 AND profile_ref=?2 AND mutation_id=?3 AND state='conflict'",
        params![id,profile,draft.mutation]).map_err(|e|classify(&e))?;
    let (changed, linked) = if let (Some(target), Some(remote)) = (target.as_ref(), remote.as_ref())
    {
        let updated_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "archive_unavailable")?
            .as_millis();
        let updated_at = i64::try_from(updated_at).map_err(|_| "archive_unavailable")?;
        let changed=tx.execute("UPDATE saved_charts SET name=?2,utc_iso=?3,time_zone=?4,lat_micro=?5,lng_micro=?6,place_name=?7,updated_at_ms=MAX(updated_at_ms,?8) WHERE id=?1",
            params![id,target.name,target.utc_iso,target.time_zone,target.lat_micro,target.lng_micro,target.place_name,updated_at]).map_err(|e|classify(&e))?;
        let linked=tx.execute("UPDATE chart_sync_create_links SET revision=?1 WHERE chart_id=?2 AND profile_ref=?3 AND remote_sync_id=?4",
            params![remote.revision.to_string(),id,profile,draft.remote]).map_err(|e|classify(&e))?;
        (changed, linked)
    } else {
        let linked=tx.execute("DELETE FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3",params![id,profile,draft.remote]).map_err(|e|classify(&e))?;
        let version:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
        if version==OWNED_SCHEMA_VERSION {tx.execute("DELETE FROM chart_account_ownership WHERE chart_id=?1 AND profile_ref=?2",params![id,profile]).map_err(|e|classify(&e))?;}
        let changed = tx
            .execute("DELETE FROM saved_charts WHERE id=?1", [id])
            .map_err(|e| classify(&e))?;
        (changed, linked)
    };
    if changed != 1 || linked != 1 || removed != 1 {
        return Err("review_changed");
    }
    if session.remaining_seconds(now()) == 0 {
        return Err("authorization");
    }
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &archive.connection).map_err(|_| "sync_unconfirmed")
}

/// Build a new, idempotent update from explicitly selected local/remote
/// fields. The server precondition and replacement outbox are sealed before
/// the automatic sender can issue a write.
pub(crate) fn resolve_with_merge<T:LifecycleTransport+SessionTransport>(
    paths:&ArchivePaths,keys:&dyn KeyStore,session:&VerifiedSession,snapshot:&VerifiedSnapshot,transport:&T,
    id:&str,reviewed:&str,target:&ChartRecordV1,payload:&super::chart_archive_sync::CreatePayload,
    now:impl Fn()->Instant)->Result<(),Failure> {
    use super::chart_archive_sync::payload_matches;
    use super::chart_archive_update::Draft;
    if reviewed.len()!=64 || !reviewed.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)) || target.id!=id || !payload_matches(target,payload) {return Err("invalid_request");}
    let profile=session.profile_ref();
    if session.remaining_seconds(now())==0 || snapshot.profile_ref()!=profile {return Err("authorization");}
    let old=super::chart_archive_update::conflict_draft_for_session(paths,keys,session,id,now())?;
    if review_token(snapshot,profile,id,&old.mutation)!=reviewed {return Err("review_changed");}
    let remote=snapshot.remote_charts().map_err(|_|"unavailable")?.into_iter().find(|r|r.id==old.remote).ok_or("remote_missing")?;
    let base=projected(id,&remote).ok_or("unsupported")?;
    let same_time=|a:&ChartRecordV1,b:&ChartRecordV1| a.time_zone==b.time_zone && matches!((a.utc_iso.parse::<jiff::Timestamp>(),b.utc_iso.parse::<jiff::Timestamp>()),(Ok(x),Ok(y)) if x==y);
    let same_place=|a:&ChartRecordV1,b:&ChartRecordV1| a.lat_micro==b.lat_micro && a.lng_micro==b.lng_micro && a.place_name==b.place_name;
    if !(target.name==old.chart.name || target.name==base.name) || !(same_time(target,&old.chart)||same_time(target,&base))
        || !(same_place(target,&old.chart)||same_place(target,&base)) {return Err("invalid_request");}
    let link=links(paths,keys,profile)?.into_iter().find(|link|link.id==id && link.remote==old.remote).ok_or("review_changed")?;
    if !link.pending {return Err("review_changed");}
    android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
    let token=match check(transport,session,&link,&base)? {Check::Match(token)=>token,Check::Interrupted=>return Err("network"),_=>return Err("review_changed")};
    android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
    let mut before=baseline(&base)?;before["mutationId"]=payload.mutation_id.clone().into();
    let before=serde_json::to_string(&before).map_err(|_|"invalid_request")?;
    let after=serde_json::to_string(&Draft{chart:target.clone(),payload:payload.clone()}).map_err(|_|"invalid_request")?;
    if before.len()>4096 || after.len()>8192 {return Err("invalid_request");}
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let mut archive=open_session(paths,keys)?;
    let tx=archive.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e|classify(&e))?;
    if !stored_chart_matches(&tx,&link.chart)? {return Err("review_changed");}
    let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox u JOIN chart_sync_create_links l ON l.chart_id=u.chart_id AND l.profile_ref=u.profile_ref AND l.remote_sync_id=u.remote_sync_id WHERE u.chart_id=?1 AND u.profile_ref=?2 AND u.remote_sync_id=?3 AND u.mutation_id=?4 AND u.state='conflict')",
        params![id,profile,old.remote,old.mutation],|r|r.get(0)).map_err(|e|classify(&e))?;
    let collision:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE mutation_id=?1 UNION ALL SELECT 1 FROM chart_sync_create_outbox WHERE mutation_id=?1 UNION ALL SELECT 1 FROM chart_sync_delete_outbox WHERE mutation_id=?1 UNION ALL SELECT 1 FROM chart_sync_update_outbox WHERE mutation_id=?1)",
        [&payload.mutation_id],|r|r.get(0)).map_err(|e|classify(&e))?;
    let deleting:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1)",[id],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !valid||collision||deleting {return Err("review_changed");}
    let updated_at=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"archive_unavailable")?.as_millis();
    let updated_at=i64::try_from(updated_at).map_err(|_|"archive_unavailable")?;
    let changed=tx.execute("UPDATE saved_charts SET name=?2,utc_iso=?3,time_zone=?4,lat_micro=?5,lng_micro=?6,place_name=?7,updated_at_ms=MAX(updated_at_ms,?8) WHERE id=?1",
        params![id,base.name,base.utc_iso,base.time_zone,base.lat_micro,base.lng_micro,base.place_name,updated_at]).map_err(|e|classify(&e))?;
    let linked=tx.execute("UPDATE chart_sync_create_links SET revision=?1 WHERE chart_id=?2 AND profile_ref=?3 AND remote_sync_id=?4",
        params![remote.revision.to_string(),id,profile,old.remote]).map_err(|e|classify(&e))?;
    let replaced=tx.execute("UPDATE chart_sync_update_outbox SET mutation_id=?1,baseline_json=?2,target_json=?3,chart_token=?4,state='pending' WHERE chart_id=?5 AND profile_ref=?6 AND mutation_id=?7 AND state='conflict'",
        params![payload.mutation_id,before,after,token,id,profile,old.mutation]).map_err(|_|"review_changed")?;
    if changed!=1||linked!=1||replaced!=1 {return Err("review_changed");}
    if session.remaining_seconds(now())==0 {return Err("authorization");}
    tx.commit().map_err(|e|classify(&e))?;
    persist(paths,keys,&archive.connection).map_err(|_|"sync_unconfirmed")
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
    run_protected(paths, keys, session, snapshot, transport, after, None, now)
}

pub(crate) fn run_protected<T: LifecycleTransport + SessionTransport>(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &VerifiedSession,
    snapshot: &VerifiedSnapshot,
    transport: &T,
    after: Option<&str>,
    protected: Option<&str>,
    now: impl Fn() -> Instant,
) -> Result<Pass, Failure> {
    if session.remaining_seconds(now()) == 0 || snapshot.profile_ref() != session.profile_ref() {
        return Err("authorization");
    }
    if after.is_some_and(|id| !valid_id(id)) || protected.is_some_and(|id| !valid_id(id)) {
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
        updated_ids: vec![],
        blocked: 0,
        protected: 0,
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
        if protected == Some(link.id.as_str()) {
            report.protected += 1;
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
            (Some((chart, revision)), Check::Match(_)) => {
                if !same_chart(&link.chart, chart) {
                    apply(paths, keys, profile, &link, chart, *revision, &now, session)?;
                    report.updated += 1;
                    report.updated_ids.push(link.id.clone());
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
            if value["operation"]=="update" && self.mode.get()==0 {
                return Ok(LifecycleResponse{status:200,content_type,body:format!(r#"{{"contractVersion":1,"status":"applied","syncId":"{remote}","revision":"3"}}"#).into_bytes()});
            }
            match self.mode.get() {
                4 => Err(()),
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
    fn set_conflict(f: &Fixture, state: &str) {
        let _guard = ARCHIVE_LOCK.lock().unwrap();
        let archive = open_session(&f.paths, &f.keys).unwrap();
        archive
            .connection
            .execute_batch(super::super::chart_archive_delete::DELETE_SCHEMA)
            .unwrap();
        archive
            .connection
            .execute_batch(super::super::chart_archive_update::UPDATE_SCHEMA)
            .unwrap();
        let mutation = "44444444-4444-4444-8444-444444444444";
        let payload = serde_json::json!({"mutationId":mutation,"name":"Old","localDate":"2001-02-03","localTime":"04:05:06","timeUnknown":false,
            "utcIso":"2001-02-03T04:05:06.000Z","timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]});
        let mut draft = chart();
        draft.name = "Local draft".into();
        let mut draft_payload = payload.clone();
        draft_payload["name"] = "Local draft".into();
        let target = serde_json::json!({"chart":draft,"payload":draft_payload});
        archive
            .connection
            .execute(
                "INSERT INTO chart_sync_update_outbox VALUES(?1,?2,?3,?4,?5,?6,NULL,?7)",
                params![
                    LOCAL,
                    PROFILE,
                    REMOTE,
                    mutation,
                    payload.to_string(),
                    target.to_string(),
                    state
                ],
            )
            .unwrap();
        persist(&f.paths, &f.keys, &archive.connection).unwrap();
    }
    fn add_pending_create(f:&Fixture,profile:&str) {
        let mut extra=chart();extra.id="88888888-8888-4888-8888-888888888888".into();extra.name="Pending".into();
        let save=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(extra.clone()),id:None};
        assert_eq!(handle(&f.paths,&f.keys,&save,2).status,"ok");
        let _guard=ARCHIVE_LOCK.lock().unwrap();let archive=open_session(&f.paths,&f.keys).unwrap();
        archive.connection.execute("INSERT INTO chart_sync_create_outbox VALUES(?1,?2,'99999999-9999-4999-8999-999999999999','{}')",params![extra.id,profile]).unwrap();
        persist(&f.paths,&f.keys,&archive.connection).unwrap();
    }
    #[test]
    fn imports_wait_for_unconfirmed_creates_for_the_same_profile() {
        let f=Fixture::new();let server=server(0);let now=Instant::now();let session=session(&server,now);
        add_pending_create(&f,PROFILE);
        let remote_id="77777777-7777-4777-8777-777777777777";let mut item=remote();item["syncId"]=remote_id.into();let snap=snapshot(PROFILE,vec![item]);
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now),Err("pending_creates")));
        assert!(matches!(import_pass(&f.paths,&f.keys,&session,&snap,&server,None,||now),Err("pending_creates")));
        assert!(server.calls.borrow().is_empty());assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
        {
            let _guard=ARCHIVE_LOCK.lock().unwrap();let archive=open_session(&f.paths,&f.keys).unwrap();
            archive.connection.execute("UPDATE chart_sync_create_outbox SET profile_ref=?1",[OTHER]).unwrap();persist(&f.paths,&f.keys,&archive.connection).unwrap();
        }
        assert!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now).is_ok());
    }
    #[test]
    fn import_rechecks_pending_creates_after_server_preparation() {
        struct Racing<'a> {base:&'a Server,fixture:&'a Fixture,fired:Cell<bool>}
        impl SessionTransport for Racing<'_> {
            fn get_session(&self,a:&str,b:&str,c:Duration,d:usize)->Result<SessionResponse,()> {self.base.get_session(a,b,c,d)}
        }
        impl LifecycleTransport for Racing<'_> {
            fn post_lifecycle(&self,a:&str,b:&str,c:&str,d:Duration,e:usize)->Result<LifecycleResponse,()> {
                if !self.fired.replace(true) {add_pending_create(self.fixture,PROFILE);}
                self.base.post_lifecycle(a,b,c,d,e)
            }
        }
        let f=Fixture::new();let base=server(0);let racing=Racing{base:&base,fixture:&f,fired:Cell::new(false)};let now=Instant::now();
        let session=android_connected_session::verify(&racing,UnverifiedGrant::synthetic(TokenScope::ReadAndChartWrite,now+Duration::from_secs(60)),||now).ok().unwrap();
        let id="77777777-7777-4777-8777-777777777777";let mut item=remote();item["syncId"]=id.into();let snap=snapshot(PROFILE,vec![item]);
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&racing,id,||now),Err("pending_creates")));
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);assert!(pending_creates(&f.paths,&f.keys,PROFILE).unwrap());
    }
    #[test]
    fn import_is_profile_scoped_durable_idempotent_and_atomic_on_write_failure() {
        let f=Fixture::new();let server=server(0);let now=Instant::now();let session=session(&server,now);
        let remote_id="77777777-7777-4777-8777-777777777777";
        let mut online=remote();online["syncId"]=remote_id.into();let snap=snapshot(PROFILE,vec![online]);
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snapshot(OTHER,vec![]),&server,remote_id,||now),Err("authorization")));
        server.mode.set(1);
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now),Err("review_changed")));
        server.mode.set(0);fs::create_dir(&f.paths.staging).unwrap();
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now),Err("sync_unconfirmed")));
        fs::remove_dir(&f.paths.staging).unwrap();
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
        let imported=import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now).unwrap();
        assert_ne!(imported,LOCAL);assert_eq!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now).unwrap(),imported);
        let list=ArchiveRequestV1{protocol_version:1,operation:"list".into(),chart:None,id:None};
        let owned=handle_scoped(&f.paths,&f.keys,&list,1,Some(PROFILE)).charts.unwrap();
        let other=handle_scoped(&f.paths,&f.keys,&list,1,Some(OTHER)).charts.unwrap();
        assert_eq!(owned.len(),2);assert_eq!(other.len(),1);assert_eq!(other[0].id,LOCAL);
        assert!(owned.iter().any(|chart|chart.id==imported && chart.name=="New"));
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now+Duration::from_secs(61)),Err("authorization")));
    }
    #[test]
    fn import_refuses_unrepresentable_and_revoked_online_charts() {
        let f=Fixture::new();let server=server(0);let now=Instant::now();let session=session(&server,now);
        let remote_id="77777777-7777-4777-8777-777777777777";
        let mut online=remote();online["syncId"]=remote_id.into();online["birth"]["timeUnknown"]=true.into();online["birth"]["localTime"]=serde_json::Value::Null;
        let snap=snapshot(PROFILE,vec![online]);
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now),Err("unsupported")));
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
        let mut online=remote();online["syncId"]=remote_id.into();let snap=snapshot(PROFILE,vec![online]);
        server.mode.set(3);server.sessions.set(2);
        assert!(matches!(import_one(&f.paths,&f.keys,&session,&snap,&server,remote_id,||now),Err("authorization")));
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
    }
    #[test]
    fn import_scan_advances_past_unsupported_charts_in_bounded_batches() {
        let f=Fixture::new();let server=server(0);let now=Instant::now();let session=session(&server,now);
        let ids=["33333333-3333-4333-8333-333333333333","44444444-4444-4444-8444-444444444444",
            "55555555-5555-4555-8555-555555555555","66666666-6666-4666-8666-666666666666"];
        let mut charts=vec![remote()];
        for (index,id) in ids.iter().enumerate() {
            let mut item=remote();item["syncId"]=(*id).into();
            if index==0 {item["birth"]["timeUnknown"]=true.into();item["birth"]["localTime"]=serde_json::Value::Null;}
            charts.push(item);
        }
        let snap=snapshot(PROFILE,charts);
        assert!(matches!(import_pass(&f.paths,&f.keys,&session,&snap,&server,Some("not-a-cursor"),||now),Err("invalid_request")));
        assert!(matches!(import_pass(&f.paths,&f.keys,&session,&snapshot(OTHER,vec![]),&server,None,||now),Err("authorization")));
        let first=import_pass(&f.paths,&f.keys,&session,&snap,&server,None,||now).unwrap();
        assert_eq!(first.report.imported.len(),2);assert_eq!(first.report.issues.len(),1);
        assert_eq!(first.report.issues[0].remote_id,ids[0]);assert_eq!(first.report.issues[0].reason,"unsupported");
        assert!(first.report.more);assert_eq!(first.next.as_deref(),Some(ids[2]));
        let second=import_pass(&f.paths,&f.keys,&session,&snap,&server,first.next.as_deref(),||now).unwrap();
        assert_eq!(second.report.imported.len(),1);assert!(!second.report.more);assert!(second.next.is_none());
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),4);
        let scan=import_pass(&f.paths,&f.keys,&session,&snap,&server,None,||now).unwrap();
        assert!(scan.report.imported.is_empty());assert_eq!(scan.report.issues.len(),1);
    }
    #[test]
    fn interrupted_import_scan_retries_the_same_chart() {
        let f=Fixture::new();let server=server(0);let now=Instant::now();let session=session(&server,now);
        let id="33333333-3333-4333-8333-333333333333";let mut item=remote();item["syncId"]=id.into();
        let snap=snapshot(PROFILE,vec![item]);server.mode.set(4);
        let failed=import_pass(&f.paths,&f.keys,&session,&snap,&server,None,||now).unwrap();
        assert!(failed.report.interrupted);assert!(failed.report.imported.is_empty());assert!(failed.next.is_none());
        server.mode.set(0);
        let retried=import_pass(&f.paths,&f.keys,&session,&snap,&server,failed.next.as_deref(),||now).unwrap();
        assert_eq!(retried.report.imported.len(),1);assert!(!retried.report.interrupted);
    }
    #[test]
    fn keeping_missing_chart_requires_current_owner_and_retains_record() {
        let f=Fixture::new(); let server=server(0); let now=Instant::now(); let session=session(&server,now);
        assert!(matches!(keep_missing(&f.paths,&f.keys,&session,&snapshot(OTHER,vec![]),&server,LOCAL,REMOTE,||now),Err("authorization")));
        assert!(matches!(keep_missing(&f.paths,&f.keys,&session,&snapshot(PROFILE,vec![remote()]),&server,LOCAL,REMOTE,||now),Err("review_changed")));
        assert!(matches!(keep_missing(&f.paths,&f.keys,&session,&snapshot(PROFILE,vec![]),&server,LOCAL,OTHER,||now),Err("review_changed")));
        fs::create_dir(&f.paths.staging).unwrap();
        assert!(matches!(keep_missing(&f.paths,&f.keys,&session,&snapshot(PROFILE,vec![]),&server,LOCAL,REMOTE,||now),Err("sync_unconfirmed")));
        fs::remove_dir(&f.paths.staging).unwrap();
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
        assert_eq!(keep_missing(&f.paths,&f.keys,&session,&snapshot(PROFILE,vec![]),&server,LOCAL,REMOTE,||now),Ok(()));
        assert!(links(&f.paths,&f.keys,PROFILE).unwrap().is_empty());
        assert!(stored_chart_matches(&open_session(&f.paths,&f.keys).unwrap().connection,&chart()).unwrap());
    }
    #[test]
    fn keeping_missing_never_discards_a_pending_mutation_or_a_revoked_session() {
        let f=Fixture::new(); set_conflict(&f,"pending"); let first_server=server(0); let now=Instant::now(); let first_session=session(&first_server,now);
        assert!(matches!(keep_missing(&f.paths,&f.keys,&first_session,&snapshot(PROFILE,vec![]),&first_server,LOCAL,REMOTE,||now),Err("sync_conflict")));
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
        let f=Fixture::new(); let server=server(3); let session=session(&server,now);
        // Simulate a revocation at the fresh authorization check.
        server.sessions.set(2);
        assert!(matches!(keep_missing(&f.paths,&f.keys,&session,&snapshot(PROFILE,vec![]),&server,LOCAL,REMOTE,||now),Err("authorization")));
        assert_eq!(links(&f.paths,&f.keys,PROFILE).unwrap().len(),1);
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
    fn open_chart_is_not_replaced_while_user_may_have_unsaved_edits() {
        let f = Fixture::new();
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let snap = snapshot(PROFILE, vec![remote()]);
        let pass = run_protected(
            &f.paths,
            &f.keys,
            &session,
            &snap,
            &server,
            None,
            Some(LOCAL),
            || now,
        )
        .unwrap_or_else(|_| panic!("protected scan failed"));
        assert_eq!(pass.report.protected, 1);
        assert_eq!(pass.report.updated, 0);
        assert!(server.calls.borrow().is_empty());
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &chart()
        )
        .unwrap());
    }
    #[test]
    fn stale_open_chart_cannot_overwrite_a_newer_remote_version() {
        use super::super::chart_archive_sync::CreatePayload;
        use super::super::chart_archive_update::{update_for_session, Draft};
        let f = Fixture::new();
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let original = chart();
        let snap = snapshot(PROFILE, vec![remote()]);
        let pass = run(&f.paths, &f.keys, &session, &snap, &server, None, || now)
            .ok()
            .unwrap();
        assert_eq!(pass.report.updated, 1);
        let mut edited = original.clone();
        edited.name = "Unsent local edit".into();
        let mutation = "44444444-4444-4444-8444-444444444444";
        let before:CreatePayload=serde_json::from_value(serde_json::json!({"mutationId":mutation,"name":"Old","localDate":"2001-02-03","localTime":"04:05:06","timeUnknown":false,
            "utcIso":"2001-02-03T04:05:06.000Z","timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]})).unwrap();
        let mut payload = serde_json::to_value(&before).unwrap();
        payload["name"] = "Unsent local edit".into();
        let draft = Draft {
            chart: edited.clone(),
            payload: serde_json::from_value(payload).unwrap(),
        };
        let calls_before = server.calls.borrow().len();
        assert!(matches!(
            update_for_session(
                &f.paths,
                &f.keys,
                &session,
                &server,
                &original,
                &before,
                &draft,
                || now
            ),
            Err("sync_conflict")
        ));
        assert_eq!(server.calls.borrow().len(), calls_before);
        let target = snapshot(PROFILE, vec![remote()]);
        let changed = run(&f.paths, &f.keys, &session, &target, &server, None, || now)
            .ok()
            .unwrap();
        assert_eq!(changed.report.updated, 0);
        let mut expected = original;
        expected.name = "New".into();
        expected.utc_iso = "2001-02-03T04:05:06Z".into();
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &expected
        )
        .unwrap());
        assert_eq!(edited.name, "Unsent local edit");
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
    #[test]
    fn reviewed_remote_choice_is_atomic_and_rechecks_snapshot_and_server() {
        let f = Fixture::new();
        set_conflict(&f, "conflict");
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let snap = snapshot(PROFILE, vec![remote()]);
        let view = conflict_view(&f.paths, &f.keys, &session, &snap, LOCAL, now).unwrap();
        assert_eq!(view.draft.name, "Local draft");
        assert_eq!(view.remote.as_ref().unwrap().name, "New");
        let mut changed = remote();
        changed["name"] = "Other".into();
        let newer = snapshot(PROFILE, vec![changed]);
        assert!(matches!(
            resolve_with_remote(
                &f.paths,
                &f.keys,
                &session,
                &newer,
                &server,
                LOCAL,
                &view.review_token,
                || now
            ),
            Err("review_changed")
        ));
        assert!(server.calls.borrow().is_empty());
        server.mode.set(1);
        assert!(matches!(
            resolve_with_remote(
                &f.paths,
                &f.keys,
                &session,
                &snap,
                &server,
                LOCAL,
                &view.review_token,
                || now
            ),
            Err("review_changed")
        ));
        assert_eq!(
            conflict_view(&f.paths, &f.keys, &session, &snap, LOCAL, now)
                .unwrap()
                .draft
                .name,
            "Local draft"
        );
        server.mode.set(0);
        fs::create_dir(&f.paths.staging).unwrap();
        assert!(matches!(
            resolve_with_remote(
                &f.paths,
                &f.keys,
                &session,
                &snap,
                &server,
                LOCAL,
                &view.review_token,
                || now
            ),
            Err("sync_unconfirmed")
        ));
        fs::remove_dir(&f.paths.staging).unwrap();
        assert_eq!(
            conflict_view(&f.paths, &f.keys, &session, &snap, LOCAL, now)
                .unwrap()
                .draft
                .name,
            "Local draft"
        );
        assert_eq!(
            resolve_with_remote(
                &f.paths,
                &f.keys,
                &session,
                &snap,
                &server,
                LOCAL,
                &view.review_token,
                || now
            ),
            Ok(())
        );
        assert!(matches!(
            conflict_view(&f.paths, &f.keys, &session, &snap, LOCAL, now),
            Err("not_conflict")
        ));
        let mut expected = chart();
        expected.name = "New".into();
        expected.utc_iso = "2001-02-03T04:05:06Z".into();
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &expected
        )
        .unwrap());
    }
    #[test]
    fn remote_deletion_requires_confirmed_conflict_and_a_fresh_missing_check() {
        let f = Fixture::new();
        set_conflict(&f, "pending");
        let server = server(0);
        let now = Instant::now();
        let session = session(&server, now);
        let snap = snapshot(PROFILE, vec![remote()]);
        assert!(matches!(
            conflict_view(&f.paths, &f.keys, &session, &snap, LOCAL, now),
            Err("not_conflict")
        ));
        {
            let _guard = ARCHIVE_LOCK.lock().unwrap();
            let archive = open_session(&f.paths, &f.keys).unwrap();
            archive
                .connection
                .execute(
                    "UPDATE chart_sync_update_outbox SET state='conflict' WHERE chart_id=?1",
                    [LOCAL],
                )
                .unwrap();
            persist(&f.paths, &f.keys, &archive.connection).unwrap();
        }
        let missing = snapshot(PROFILE, vec![]);
        let view = conflict_view(&f.paths, &f.keys, &session, &missing, LOCAL, now).unwrap();
        assert!(view.remote.is_none());
        assert!(matches!(
            resolve_with_remote(
                &f.paths,
                &f.keys,
                &session,
                &missing,
                &server,
                LOCAL,
                &view.review_token,
                || now
            ),
            Err("review_changed")
        ));
        assert!(stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &chart()
        )
        .unwrap());
        server.mode.set(2);
        assert_eq!(
            resolve_with_remote(
                &f.paths,
                &f.keys,
                &session,
                &missing,
                &server,
                LOCAL,
                &view.review_token,
                || now
            ),
            Ok(())
        );
        assert!(!stored_chart_matches(
            &open_session(&f.paths, &f.keys).unwrap().connection,
            &chart()
        )
        .unwrap());
        assert!(matches!(
            conflict_view(&f.paths, &f.keys, &session, &missing, LOCAL, now),
            Err("not_conflict")
        ));
    }
    #[test]
    fn field_merge_queues_only_reviewed_choices_and_survives_storage_failure() {
        use super::super::chart_archive_sync::CreatePayload;
        let f=Fixture::new();set_conflict(&f,"conflict");let server=server(0);let now=Instant::now();let session=session(&server,now);
        let mut online=remote();online["birth"]["localDate"]="2001-02-04".into();online["place"]["latitudeMicrodegrees"]=1_000_000.into();
        let snap=snapshot(PROFILE,vec![online]);let view=conflict_view(&f.paths,&f.keys,&session,&snap,LOCAL,now).unwrap();
        let mut target=chart();target.name="Local draft".into();target.utc_iso="2001-02-04T04:05:06.000Z".into();target.lat_micro=1_000_000;
        let mutation="55555555-5555-4555-8555-555555555555";
        let payload:CreatePayload=serde_json::from_value(serde_json::json!({"mutationId":mutation,"name":target.name,"localDate":"2001-02-04","localTime":"04:05:06","timeUnknown":false,
            "utcIso":target.utc_iso,"timeZone":"UTC","latMicro":1_000_000,"lngMicro":0,"placeName":"","groups":[]})).unwrap();
        let mut illegal=target.clone();illegal.place_name="Unreviewed".into();
        let mut wrong=serde_json::to_value(&payload).unwrap();wrong["placeName"]="Unreviewed".into();let wrong:CreatePayload=serde_json::from_value(wrong).unwrap();
        assert!(matches!(resolve_with_merge(&f.paths,&f.keys,&session,&snap,&server,LOCAL,&view.review_token,&illegal,&wrong,||now),Err("invalid_request")));
        assert!(server.calls.borrow().is_empty());
        server.mode.set(1);
        assert!(matches!(resolve_with_merge(&f.paths,&f.keys,&session,&snap,&server,LOCAL,&view.review_token,&target,&payload,||now),Err("review_changed")));
        server.mode.set(0);fs::create_dir(&f.paths.staging).unwrap();
        assert!(matches!(resolve_with_merge(&f.paths,&f.keys,&session,&snap,&server,LOCAL,&view.review_token,&target,&payload,||now),Err("sync_unconfirmed")));
        fs::remove_dir(&f.paths.staging).unwrap();
        assert_eq!(conflict_view(&f.paths,&f.keys,&session,&snap,LOCAL,now).unwrap().draft.name,"Local draft");
        assert_eq!(resolve_with_merge(&f.paths,&f.keys,&session,&snap,&server,LOCAL,&view.review_token,&target,&payload,||now),Ok(()));
        assert!(matches!(conflict_view(&f.paths,&f.keys,&session,&snap,LOCAL,now),Err("not_conflict")));
        let archive=open_session(&f.paths,&f.keys).unwrap();
        let (stored_id,token,state,target_json):(String,String,String,String)=archive.connection.query_row("SELECT mutation_id,chart_token,state,target_json FROM chart_sync_update_outbox WHERE chart_id=?1",[LOCAL],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!((stored_id.as_str(),token.as_str(),state.as_str()),(mutation,"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","pending"));
        let queued:serde_json::Value=serde_json::from_str(&target_json).unwrap();assert_eq!(queued["chart"]["name"],"Local draft");assert_eq!(queued["chart"]["latMicro"],1_000_000);
        let mut expected=chart();expected.name="New".into();expected.utc_iso="2001-02-04T04:05:06Z".into();expected.lat_micro=1_000_000;
        assert!(stored_chart_matches(&archive.connection,&expected).unwrap());drop(archive);
        assert_eq!(super::super::chart_archive_update::retry_for_session(&f.paths,&f.keys,&session,&server,LOCAL,||now),Ok(()));
        assert!(stored_chart_matches(&open_session(&f.paths,&f.keys).unwrap().connection,&target).unwrap());
    }
}
