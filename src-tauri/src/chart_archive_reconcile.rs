//! Bounded, account-bound retries of already-authorized durable mutations.
//! This does not invent local charts or discard conflicts.
use super::*;

const MAX_ATTEMPTS: usize = 3;
const MAX_REPORTED_CONFLICTS: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Create,
    Update,
    Delete,
}

struct Work {
    id: String,
    kind: Kind,
    conflict: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Conflict {
    chart_id: String,
    kind: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateIssue { chart_id:String, reason:&'static str }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    attempted: usize,
    completed: usize,
    completed_ids: Vec<String>,
    pending: usize,
    blocked: usize,
    conflicts: Vec<Conflict>,
    create_issue: Option<CreateIssue>,
    more_conflicts: bool,
    interrupted: bool,
}

pub(crate) struct Pass {
    pub(crate) report: Report,
    pub(crate) next: Option<String>,
}

fn work(paths: &ArchivePaths, keys: &dyn KeyStore, profile: &str) -> Result<Vec<Work>, Failure> {
    if !valid_id(profile) {
        return Err("invalid_request");
    }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let archive = open_session(paths, keys)?;
    let version: i64 = archive
        .connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| classify(&e))?;
    if version == SCHEMA_VERSION {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    let queries = [
        (
            "SELECT chart_id,'pending' FROM chart_sync_create_outbox WHERE profile_ref=?1",
            Kind::Create,
        ),
        (
            "SELECT chart_id,state FROM chart_sync_delete_outbox WHERE profile_ref=?1",
            Kind::Delete,
        ),
        (
            "SELECT chart_id,state FROM chart_sync_update_outbox WHERE profile_ref=?1",
            Kind::Update,
        ),
    ];
    for (index, (query, kind)) in queries.into_iter().enumerate() {
        if (index == 1 && version < DELETE_SCHEMA_VERSION)
            || (index == 2 && version < UPDATE_SCHEMA_VERSION)
        {
            continue;
        }
        let mut stmt = archive
            .connection
            .prepare(query)
            .map_err(|e| classify(&e))?;
        let rows = stmt
            .query_map([profile], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| classify(&e))?;
        for row in rows {
            let (id, state) = row.map_err(|e| classify(&e))?;
            if !valid_id(&id)
                || !["pending", "conflict"].contains(&state.as_str())
                || result.len() >= MAX_CHARTS as usize
            {
                return Err("archive_corrupt");
            }
            result.push(Work {
                id,
                kind,
                conflict: state == "conflict",
            });
        }
    }
    result.sort_by(|a, b| a.id.cmp(&b.id));
    if result.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err("archive_corrupt");
    }
    Ok(result)
}

#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn run_after<
    T: super::chart_archive_sync::CreateTransport
        + super::chart_archive_delete::LifecycleTransport
        + crate::android_connected_session::SessionTransport,
>(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &crate::android_connected_session::VerifiedSession,
    transport: &T,
    after: Option<&str>,
    now: impl Fn() -> std::time::Instant,
) -> Result<Pass, Failure> {
    if after.is_some_and(|id| !valid_id(id)) { return Err("invalid_request"); }
    if session.remaining_seconds(now()) == 0 {
        return Err("authorization");
    }
    let profile = session.profile_ref();
    let allowed = |kind| match kind {
        Kind::Create | Kind::Update => session.scope().can_write(),
        Kind::Delete => session.scope().can_manage(),
    };
    let mut attempted = 0;
    let mut completed = 0;
    let mut completed_ids = Vec::new();
    let mut create_issue = None;
    let mut interrupted = false;
    let mut eligible: Vec<Work> = work(paths, keys, profile)?
        .into_iter()
        .filter(|item| !item.conflict && allowed(item.kind))
        .collect();
    // Continue after the last attempted chart, wrapping around once. One
    // uncertain mutation still stops this pass, but cannot starve others on
    // every subsequent pass. Exact queued payloads remain authoritative.
    if let Some(after) = after {
        let start=eligible.partition_point(|item| item.id.as_str()<=after);
        if start<eligible.len() { eligible.rotate_left(start); }
    }
    let mut last=None;
    for item in eligible.into_iter().take(MAX_ATTEMPTS) {
        attempted += 1;
        last=Some(item.id.clone());
        let result = match item.kind {
            Kind::Create => super::chart_archive_sync::send_pending(
                paths, keys, session, transport, &item.id, &now,
            ),
            Kind::Update => super::chart_archive_update::retry_for_session(
                paths, keys, session, transport, &item.id, &now,
            ),
            Kind::Delete => super::chart_archive_delete::retry_for_session(
                paths, keys, session, transport, &item.id, &now,
            ),
        };
        match result {
            Ok(()) => {completed += 1;completed_ids.push(item.id.clone());},
            Err(reason @ ("create_archive_full"|"create_invalid_request"|"create_mutation_conflict"|"create_write_scope_required"|"create_rate_limited")) => {
                create_issue=Some(CreateIssue{chart_id:item.id.clone(),reason});interrupted=true;break;
            }
            Err("update_conflict") => {}
            // A local mismatch is not necessarily a confirmed server conflict.
            // Keep the outbox and avoid spinning on it in this pass.
            Err("sync_conflict") => {
                interrupted = true;
                break;
            }
            Err("authorization") => return Err("authorization"),
            Err("network" | "sync_unconfirmed") => {
                interrupted = true;
                break;
            }
            Err(error) => return Err(error),
        }
    }
    let mut pending = 0;
    let mut blocked = 0;
    let mut conflicts = Vec::new();
    let mut more_conflicts = false;
    for item in work(paths, keys, profile)? {
        if item.conflict {
            if conflicts.len() < MAX_REPORTED_CONFLICTS {
                conflicts.push(Conflict {
                    chart_id: item.id,
                    kind: match item.kind {
                        Kind::Create => "create",
                        Kind::Update => "update",
                        Kind::Delete => "delete",
                    },
                });
            } else {
                more_conflicts = true;
            }
        } else if allowed(item.kind) {
            pending += 1;
        } else {
            blocked += 1;
        }
    }
    let report=Report {
        attempted,
        completed,
        completed_ids,
        pending,
        blocked,
        conflicts,
        create_issue,
        more_conflicts,
        interrupted,
    };
    Ok(Pass {next:if report.pending>0 {last} else {None},report})
}

#[cfg(all(test, feature = "android-write-sync-experimental"))]
fn run<T: super::chart_archive_sync::CreateTransport + super::chart_archive_delete::LifecycleTransport + crate::android_connected_session::SessionTransport>(
    paths:&ArchivePaths, keys:&dyn KeyStore, session:&crate::android_connected_session::VerifiedSession,
    transport:&T, now:impl Fn()->std::time::Instant,
) -> Result<Report, Failure> {
    Ok(run_after(paths,keys,session,transport,None,now)?.report)
}

#[cfg(all(test, feature = "android-write-sync-experimental"))]
mod tests {
    use super::super::chart_archive_delete::{LifecycleResponse, LifecycleTransport};
    use super::super::chart_archive_sync::{CreateResponse, CreateTransport};
    use super::*;
    use crate::android_connected_session::{self, SessionResponse, SessionTransport};
    use crate::android_token_exchange::{TokenScope, UnverifiedGrant};
    use crate::archive_keys::fake::FakeKeyStore;
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    const PROFILE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const OTHER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    const A: &str = "11111111-1111-4111-8111-111111111111";
    const B: &str = "22222222-2222-4222-8222-222222222222";
    const C: &str = "33333333-3333-4333-8333-333333333333";
    const D: &str = "44444444-4444-4444-8444-444444444444";
    const REMOTE_B: &str = "55555555-5555-4555-8555-555555555555";
    const REMOTE_C: &str = "66666666-6666-4666-8666-666666666666";
    const REMOTE_A: &str = "77777777-7777-4777-8777-777777777777";
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    fn payload(mutation: &str, name: &str) -> serde_json::Value {
        serde_json::json!({"mutationId":mutation,"name":name,"localDate":"2001-02-03",
        "localTime":"04:05:06","timeUnknown":false,"utcIso":"2001-02-03T04:05:06.000Z","timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]})
    }
    fn chart(id: &str, name: &str) -> ChartRecordV1 {
        ChartRecordV1 {
            id: id.into(),
            name: name.into(),
            utc_iso: "2001-02-03T04:05:06.000Z".into(),
            time_zone: "UTC".into(),
            lat_micro: 0,
            lng_micro: 0,
            place_name: String::new(),
        }
    }
    struct Fixture {
        folder: PathBuf,
        paths: ArchivePaths,
        keys: FakeKeyStore,
    }
    impl Fixture {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!(
                "vs-auto-sync-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let paths = ArchivePaths::in_folder(&folder);
            let keys = FakeKeyStore::empty();
            for id in [A, B, C, D] {
                let req = ArchiveRequestV1 {
                    protocol_version: 1,
                    operation: "save".into(),
                    chart: Some(chart(id, "Original")),
                    id: None,
                };
                assert_eq!(handle(&paths, &keys, &req, 1).status, "ok");
            }
            {
                let _guard = ARCHIVE_LOCK.lock().unwrap();
                let archive = open_session(&paths, &keys).unwrap();
                archive
                    .connection
                    .execute_batch(super::super::chart_archive_sync::SYNC_SCHEMA)
                    .unwrap();
                archive
                    .connection
                    .execute_batch(super::super::chart_archive_delete::DELETE_SCHEMA)
                    .unwrap();
                archive.connection.execute_batch("CREATE TABLE chart_sync_update_outbox (chart_id TEXT PRIMARY KEY NOT NULL,profile_ref TEXT NOT NULL,remote_sync_id TEXT NOT NULL,mutation_id TEXT NOT NULL UNIQUE,baseline_json TEXT NOT NULL,target_json TEXT NOT NULL,chart_token TEXT,state TEXT NOT NULL) STRICT; PRAGMA user_version=4;").unwrap();
                let m1 = "81111111-1111-4111-8111-111111111111";
                let m2 = "82222222-2222-4222-8222-222222222222";
                let m3 = "83333333-3333-4333-8333-333333333333";
                let m4 = "84444444-4444-4444-8444-444444444444";
                let link_b = "85555555-5555-4555-8555-555555555555";
                let link_c = "86666666-6666-4666-8666-666666666666";
                archive
                    .connection
                    .execute(
                        "INSERT INTO chart_sync_create_outbox VALUES(?1,?2,?3,?4)",
                        params![A, PROFILE, m1, payload(m1, "Original").to_string()],
                    )
                    .unwrap();
                archive
                    .connection
                    .execute(
                        "INSERT INTO chart_sync_create_outbox VALUES(?1,?2,?3,?4)",
                        params![D, OTHER, m4, payload(m4, "Original").to_string()],
                    )
                    .unwrap();
                for (id, remote, mutation) in [(B, REMOTE_B, link_b), (C, REMOTE_C, link_c)] {
                    archive
                        .connection
                        .execute(
                            "INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,'1')",
                            params![id, PROFILE, mutation, remote],
                        )
                        .unwrap();
                }
                let draft =
                    serde_json::json!({"chart":chart(B,"Edited"),"payload":payload(m2,"Edited")})
                        .to_string();
                archive.connection.execute("INSERT INTO chart_sync_update_outbox VALUES(?1,?2,?3,?4,?5,?6,NULL,'pending')",params![B,PROFILE,REMOTE_B,m2,payload(m2,"Original").to_string(),draft]).unwrap();
                archive.connection.execute("INSERT INTO chart_sync_delete_outbox VALUES(?1,?2,?3,?4,?5,NULL,'pending')",params![C,PROFILE,REMOTE_C,m3,"a".repeat(64)]).unwrap();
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
                .is_some_and(|n| n.starts_with("vs-auto-sync-"))
                && path.as_ref().and_then(|p| p.parent()) == temp.as_deref()
                && fs::symlink_metadata(&self.folder).is_ok_and(|m| !m.file_type().is_symlink())
            {
                let _ = fs::remove_dir_all(&self.folder);
            }
        }
    }
    struct Server {
        scope: &'static str,
        fail_create: Cell<bool>,
        create_full: Cell<bool>,
        fail_update: Cell<bool>,
        conflict_update: Cell<bool>,
        revoked: Cell<bool>,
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
            if self.revoked.get() {
                return Ok(SessionResponse {
                    status: 403,
                    content_type: String::new(),
                    body: vec![],
                });
            }
            Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(r#"{{"contractVersion":1,"status":"active","scope":"{}","profileRef":"{PROFILE}"}}"#,self.scope).into_bytes()})
        }
    }
    impl CreateTransport for Server {
        fn post_create(
            &self,
            _: &str,
            _: &str,
            body: &str,
            _: Duration,
            _: usize,
        ) -> Result<CreateResponse, ()> {
            self.calls.borrow_mut().push(body.into());
            if self.fail_create.get() { return Err(()); }
            if self.create_full.get() { return Ok(CreateResponse{status:409,content_type:"application/json".into(),body:br#"{"error":"archive_full"}"#.to_vec()}); }
            Ok(CreateResponse{status:201,content_type:"application/json".into(),body:format!(r#"{{"contractVersion":1,"status":"created","syncId":"{REMOTE_A}","revision":"1"}}"#).into_bytes()})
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
            let value: serde_json::Value = serde_json::from_str(body).unwrap();
            let operation = value["operation"].as_str().unwrap();
            let content_type = "application/json".to_owned();
            if operation == "prepareUpdate" {
                return Ok(LifecycleResponse {
                    status: 200,
                    content_type,
                    body: format!(
                        r#"{{"contractVersion":1,"syncId":"{REMOTE_B}","chartToken":"{}"}}"#,
                        "b".repeat(64)
                    )
                    .into_bytes(),
                });
            }
            if operation == "update" && self.conflict_update.get() {
                return Ok(LifecycleResponse {
                    status: 409,
                    content_type,
                    body: br#"{"error":"conflict"}"#.to_vec(),
                });
            }
            if operation == "update" && self.fail_update.get() {
                return Err(());
            }
            let remote = if operation == "update" {
                REMOTE_B
            } else {
                assert_eq!(operation, "deleteChecked");
                REMOTE_C
            };
            Ok(LifecycleResponse{status:200,content_type,body:format!(r#"{{"contractVersion":1,"status":"replayed","syncId":"{remote}","revision":"2"}}"#).into_bytes()})
        }
    }
    fn session(
        server: &Server,
        scope: TokenScope,
        now: Instant,
    ) -> crate::android_connected_session::VerifiedSession {
        android_connected_session::verify(
            server,
            UnverifiedGrant::synthetic(scope, now + Duration::from_secs(60)),
            || now,
        )
        .ok()
        .unwrap()
    }
    #[test]
    fn automatic_retry_keeps_exact_payload_and_isolates_other_accounts() {
        let f = Fixture::new();
        let server = Server {
            scope: TokenScope::ReadWriteAndManage.as_str(),
            fail_create: Cell::new(false),
            create_full: Cell::new(false),
            fail_update: Cell::new(true),
            conflict_update: Cell::new(false),
            revoked: Cell::new(false),
            calls: RefCell::new(vec![]),
        };
        let now = Instant::now();
        let session = session(&server, TokenScope::ReadWriteAndManage, now);
        let first = run(&f.paths, &f.keys, &session, &server, || now).unwrap();
        assert_eq!(
            (
                first.attempted,
                first.completed,
                first.pending,
                first.interrupted
            ),
            (2, 1, 2, true)
        );
        let update_body = server.calls.borrow().last().unwrap().clone();
        server.fail_update.set(false);
        let second = run(&f.paths, &f.keys, &session, &server, || now).unwrap();
        assert_eq!(
            (second.attempted, second.completed, second.pending),
            (2, 2, 0)
        );
        assert_eq!(server.calls.borrow()[3], update_body);
        let other = work(&f.paths, &f.keys, OTHER).unwrap();
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].id, D);
        let archive = open_session(&f.paths, &f.keys).unwrap();
        assert!(super::super::chart_archive_delete::stored_chart_matches(
            &archive.connection,
            &chart(B, "Edited")
        )
        .unwrap());
        assert!(!super::super::chart_archive_delete::stored_chart_matches(
            &archive.connection,
            &chart(C, "Original")
        )
        .unwrap());
    }
    #[test]
    fn reports_conflicts_and_missing_scope_without_discarding_work() {
        let f = Fixture::new();
        {
            let _guard = ARCHIVE_LOCK.lock().unwrap();
            let archive = open_session(&f.paths, &f.keys).unwrap();
            archive
                .connection
                .execute(
                    "UPDATE chart_sync_delete_outbox SET state='conflict' WHERE chart_id=?1",
                    [C],
                )
                .unwrap();
            persist(&f.paths, &f.keys, &archive.connection).unwrap();
        }
        let server = Server {
            scope: TokenScope::ReadAndChartWrite.as_str(),
            fail_create: Cell::new(false),
            create_full: Cell::new(false),
            fail_update: Cell::new(false),
            conflict_update: Cell::new(true),
            revoked: Cell::new(false),
            calls: RefCell::new(vec![]),
        };
        let now = Instant::now();
        let session = session(&server, TokenScope::ReadAndChartWrite, now);
        let report = run(&f.paths, &f.keys, &session, &server, || now).unwrap();
        assert_eq!(
            (report.attempted, report.completed, report.pending),
            (2, 1, 0)
        );
        assert_eq!(report.conflicts.len(), 2);
        assert!(report
            .conflicts
            .iter()
            .any(|c| c.chart_id == B && c.kind == "update"));
        assert!(report
            .conflicts
            .iter()
            .any(|c| c.chart_id == C && c.kind == "delete"));
        assert_eq!(work(&f.paths, &f.keys, OTHER).unwrap().len(), 1);
    }
    #[test]
    fn read_only_session_reports_blocked_work_without_network_writes() {
        let f = Fixture::new();
        let server = Server {
            scope: TokenScope::Read.as_str(),
            fail_create: Cell::new(false),
            create_full: Cell::new(false),
            fail_update: Cell::new(false),
            conflict_update: Cell::new(false),
            revoked: Cell::new(false),
            calls: RefCell::new(vec![]),
        };
        let now = Instant::now();
        let session = session(&server, TokenScope::Read, now);
        let report = run(&f.paths, &f.keys, &session, &server, || now).unwrap();
        assert_eq!(
            (report.attempted, report.completed, report.blocked),
            (0, 0, 3)
        );
        assert!(server.calls.borrow().is_empty());
    }
    #[test]
    fn revoked_grant_never_sends_or_discards_pending_writes() {
        let f = Fixture::new();
        let server = Server {
            scope: TokenScope::ReadWriteAndManage.as_str(),
            fail_create: Cell::new(false),
            create_full: Cell::new(false),
            fail_update: Cell::new(false),
            conflict_update: Cell::new(false),
            revoked: Cell::new(false),
            calls: RefCell::new(vec![]),
        };
        let now = Instant::now();
        let session = session(&server, TokenScope::ReadWriteAndManage, now);
        server.revoked.set(true);
        assert!(matches!(
            run(&f.paths, &f.keys, &session, &server, || now),
            Err("authorization")
        ));
        assert!(server.calls.borrow().is_empty());
        assert_eq!(work(&f.paths, &f.keys, PROFILE).unwrap().len(), 3);
    }

    #[test]
    fn uncertain_create_does_not_starve_other_queued_mutations() {
        let f=Fixture::new();
        let server=Server {scope:TokenScope::ReadWriteAndManage.as_str(),fail_create:Cell::new(true),create_full:Cell::new(false),
            fail_update:Cell::new(false),conflict_update:Cell::new(false),revoked:Cell::new(false),calls:RefCell::new(vec![])};
        let now=Instant::now();let session=session(&server,TokenScope::ReadWriteAndManage,now);
        let first=run_after(&f.paths,&f.keys,&session,&server,None,||now).unwrap();
        assert_eq!((first.report.attempted,first.report.completed,first.report.pending,first.report.interrupted),(1,0,3,true));
        assert_eq!(first.next.as_deref(),Some(A));
        let original=server.calls.borrow()[0].clone();
        let second=run_after(&f.paths,&f.keys,&session,&server,first.next.as_deref(),||now).unwrap();
        assert_eq!((second.report.attempted,second.report.completed,second.report.pending,second.report.interrupted),(3,2,1,true));
        assert_eq!(second.next.as_deref(),Some(A));
        assert_eq!(server.calls.borrow().last().unwrap(),&original);
        assert_eq!(work(&f.paths,&f.keys,OTHER).unwrap().len(),1);
        server.fail_create.set(false);
        let third=run_after(&f.paths,&f.keys,&session,&server,second.next.as_deref(),||now).unwrap();
        assert_eq!((third.report.completed,third.report.pending),(1,0));
        assert!(third.next.is_none());
        assert_eq!(server.calls.borrow().last().unwrap(),&original);
    }

    #[test]
    fn rejected_create_is_reported_without_discarding_its_original_mutation() {
        let f=Fixture::new();
        let server=Server {scope:TokenScope::ReadWriteAndManage.as_str(),fail_create:Cell::new(false),create_full:Cell::new(true),
            fail_update:Cell::new(false),conflict_update:Cell::new(false),revoked:Cell::new(false),calls:RefCell::new(vec![])};
        let now=Instant::now();let session=session(&server,TokenScope::ReadWriteAndManage,now);
        let first=run_after(&f.paths,&f.keys,&session,&server,None,||now).unwrap();
        let json=serde_json::to_value(&first.report).unwrap();
        assert_eq!(json["createIssue"],serde_json::json!({"chartId":A,"reason":"create_archive_full"}));
        assert_eq!(json["pending"],3);assert_eq!(json["completedIds"],serde_json::json!([]));
        let original=server.calls.borrow()[0].clone();
        server.create_full.set(false);
        let second=run_after(&f.paths,&f.keys,&session,&server,first.next.as_deref(),||now).unwrap();
        let json=serde_json::to_value(second.report).unwrap();
        assert!(json["completedIds"].as_array().unwrap().iter().any(|id|id==A));
        assert_eq!(server.calls.borrow().last().unwrap(),&original);
        assert_eq!(work(&f.paths,&f.keys,OTHER).unwrap().len(),1);
    }
}
