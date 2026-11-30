//! Durable draft and exact-retry state for an account-bound chart update.
use super::chart_archive_delete::{stored_chart_matches, DELETE_SCHEMA};
use super::chart_archive_sync::{payload_matches, CreatePayload};
use super::*;
use rusqlite::OptionalExtension;

pub(super) const UPDATE_SCHEMA: &str = "CREATE TABLE chart_sync_update_outbox (
    chart_id TEXT PRIMARY KEY NOT NULL REFERENCES saved_charts(id) ON DELETE RESTRICT,
    profile_ref TEXT NOT NULL, remote_sync_id TEXT NOT NULL, mutation_id TEXT NOT NULL UNIQUE,
    baseline_json TEXT NOT NULL, target_json TEXT NOT NULL, chart_token TEXT,
    state TEXT NOT NULL CHECK(state IN ('pending','conflict'))
  ) STRICT; PRAGMA user_version=4;";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Draft {
    pub(crate) chart: ChartRecordV1,
    pub(crate) payload: CreatePayload,
}

struct Pending {
    remote: String,
    mutation: String,
    baseline: CreatePayload,
    draft: Draft,
    token: Option<String>,
    state: String,
}

/// Returned only to the native coordinator after profile/session verification.
pub(crate) struct ConflictDraft {
    pub(crate) remote:String,
    pub(crate) mutation:String,
    pub(crate) chart:ChartRecordV1,
}

#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn conflict_draft_for_session(paths:&ArchivePaths,keys:&dyn KeyStore,
    session:&crate::android_connected_session::VerifiedSession,id:&str,now:std::time::Instant)->Result<ConflictDraft,Failure> {
    if !session.scope().can_write() || session.remaining_seconds(now)==0 {return Err("authorization");}
    let item=pending(paths,keys,session.profile_ref(),id)?.ok_or("not_conflict")?;
    if item.state!="conflict" {return Err("not_conflict");}
    Ok(ConflictDraft{remote:item.remote,mutation:item.mutation,chart:item.draft.chart})
}

fn queue(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    profile: &str,
    original: &ChartRecordV1,
    baseline: &CreatePayload,
    draft: &Draft,
) -> Result<(), Failure> {
    if !valid_id(profile)
        || original.id != draft.chart.id
        || !payload_matches(original, baseline)
        || !payload_matches(&draft.chart, &draft.payload)
        || baseline.mutation_id != draft.payload.mutation_id
    {
        return Err("invalid_request");
    }
    let before = serde_json::to_string(baseline).map_err(|_| "invalid_request")?;
    let after = serde_json::to_string(draft).map_err(|_| "invalid_request")?;
    if before.len() > 4096 || after.len() > 8192 {
        return Err("invalid_request");
    }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut session = open_session(paths, keys)?;
    let tx = session
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| classify(&e))?;
    let version: i64 = tx
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| classify(&e))?;
    if version == SYNC_SCHEMA_VERSION {
        tx.execute_batch(DELETE_SCHEMA).map_err(|e| classify(&e))?;
    }
    if version == SYNC_SCHEMA_VERSION || version == DELETE_SCHEMA_VERSION {
        tx.execute_batch(UPDATE_SCHEMA).map_err(|e| classify(&e))?;
    } else if version != UPDATE_SCHEMA_VERSION && version != OWNED_SCHEMA_VERSION {
        return Err("not_linked");
    }
    if !stored_chart_matches(&tx, original)? {
        return Err("sync_conflict");
    }
    let remote:Option<String>=tx.query_row("SELECT remote_sync_id FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2",
        params![original.id,profile],|r|r.get(0)).optional().map_err(|e|classify(&e))?;
    let remote = remote.ok_or("not_linked")?;
    let deleting: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1)",
            [&original.id],
            |r| r.get(0),
        )
        .map_err(|e| classify(&e))?;
    if deleting {
        return Err("sync_conflict");
    }
    let old:Option<(String,String,String,String)>=tx.query_row("SELECT profile_ref,mutation_id,baseline_json,target_json FROM chart_sync_update_outbox WHERE chart_id=?1",
        [&original.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(|e|classify(&e))?;
    if let Some(old) = old {
        return if old == (profile.into(), baseline.mutation_id.clone(), before, after) {
            Ok(())
        } else {
            Err("sync_conflict")
        };
    }
    let used:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE mutation_id=?1 UNION ALL SELECT 1 FROM chart_sync_create_outbox WHERE mutation_id=?1 UNION ALL SELECT 1 FROM chart_sync_delete_outbox WHERE mutation_id=?1)",
        [&baseline.mutation_id],|r|r.get(0)).map_err(|e|classify(&e))?;
    if used {
        return Err("sync_conflict");
    }
    tx.execute(
        "INSERT INTO chart_sync_update_outbox VALUES(?1,?2,?3,?4,?5,?6,NULL,'pending')",
        params![
            original.id,
            profile,
            remote,
            baseline.mutation_id,
            before,
            after
        ],
    )
    .map_err(|_| "sync_conflict")?;
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &session.connection)
}

fn pending(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    profile: &str,
    id: &str,
) -> Result<Option<Pending>, Failure> {
    if !valid_id(profile) || !valid_id(id) {
        return Err("invalid_request");
    }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let session = open_session(paths, keys)?;
    let version: i64 = session
        .connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| classify(&e))?;
    if version != UPDATE_SCHEMA_VERSION && version != OWNED_SCHEMA_VERSION {
        return Ok(None);
    }
    let row:Option<(String,String,String,String,Option<String>,String)>=session.connection.query_row(
        "SELECT remote_sync_id,mutation_id,baseline_json,target_json,chart_token,state FROM chart_sync_update_outbox WHERE chart_id=?1 AND profile_ref=?2",
        params![id,profile],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional().map_err(|e|classify(&e))?;
    row.map(|(remote, mutation, before, after, token, state)| {
        let baseline: CreatePayload =
            serde_json::from_str(&before).map_err(|_| "archive_corrupt")?;
        let draft: Draft = serde_json::from_str(&after).map_err(|_| "archive_corrupt")?;
        if !valid_id(&remote)
            || !valid_id(&mutation)
            || draft.chart.id != id
            || !payload_matches(&draft.chart, &draft.payload)
            || baseline.mutation_id != mutation
            || draft.payload.mutation_id != mutation
            || !["pending", "conflict"].contains(&state.as_str())
            || token.as_ref().is_some_and(|s| {
                s.len() != 64
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err("archive_corrupt");
        }
        Ok(Pending {
            remote,
            mutation,
            baseline,
            draft,
            token,
            state,
        })
    })
    .transpose()
}

fn set_precondition(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    profile: &str,
    id: &str,
    mutation: &str,
    token: &str,
) -> Result<(), Failure> {
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let session = open_session(paths, keys)?;
    let count=session.connection.execute("UPDATE chart_sync_update_outbox SET chart_token=?1 WHERE chart_id=?2 AND profile_ref=?3 AND mutation_id=?4 AND chart_token IS NULL AND state='pending'",
        params![token,id,profile,mutation]).map_err(|e|classify(&e))?;
    if count != 1 {
        return Err("sync_conflict");
    }
    persist(paths, keys, &session.connection)
}

fn finish(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    profile: &str,
    id: &str,
    item: &Pending,
    revision: Option<&str>,
) -> Result<(), Failure> {
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut session = open_session(paths, keys)?;
    let tx = session
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| classify(&e))?;
    let matches:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3 AND mutation_id=?4 AND chart_token IS ?5 AND state='pending')",
        params![id,profile,item.remote,item.mutation,item.token],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !matches {
        return Err("sync_conflict");
    }
    if let Some(revision) = revision {
        let c = &item.draft.chart;
        let changed=tx.execute("UPDATE saved_charts SET name=?2,utc_iso=?3,time_zone=?4,lat_micro=?5,lng_micro=?6,place_name=?7,updated_at_ms=MAX(updated_at_ms,?8) WHERE id=?1",
            params![id,c.name,c.utc_iso,c.time_zone,c.lat_micro,c.lng_micro,c.place_name,now_ms()?]).map_err(|e|classify(&e))?;
        let linked=tx.execute("UPDATE chart_sync_create_links SET revision=?1 WHERE chart_id=?2 AND profile_ref=?3 AND remote_sync_id=?4",
            params![revision,id,profile,item.remote]).map_err(|e|classify(&e))?;
        if changed != 1 || linked != 1 {
            return Err("sync_conflict");
        }
        tx.execute(
            "DELETE FROM chart_sync_update_outbox WHERE chart_id=?1 AND profile_ref=?2",
            params![id, profile],
        )
        .map_err(|e| classify(&e))?;
    } else {
        tx.execute("UPDATE chart_sync_update_outbox SET state='conflict' WHERE chart_id=?1 AND profile_ref=?2",params![id,profile]).map_err(|e|classify(&e))?;
    }
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &session.connection)
}

#[cfg(feature = "android-write-sync-experimental")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Prepared {
    contract_version: u8,
    sync_id: String,
    chart_token: String,
}
#[cfg(feature = "android-write-sync-experimental")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Applied {
    contract_version: u8,
    status: String,
    sync_id: String,
    revision: String,
}
#[cfg(feature = "android-write-sync-experimental")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServerError {
    error: String,
}

#[cfg(feature = "android-write-sync-experimental")]
fn valid_response(response: &super::chart_archive_delete::LifecycleResponse) -> bool {
    !response.body.is_empty()
        && response.body.len() <= super::chart_archive_delete::MAX_LIFECYCLE_RESPONSE
        && matches!(
            response.content_type.to_ascii_lowercase().as_str(),
            "application/json" | "application/json; charset=utf-8"
        )
}

#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn update_for_session<
    T: super::chart_archive_delete::LifecycleTransport
        + crate::android_connected_session::SessionTransport,
>(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &crate::android_connected_session::VerifiedSession,
    transport: &T,
    original: &ChartRecordV1,
    baseline: &CreatePayload,
    draft: &Draft,
    now: impl Fn() -> std::time::Instant,
) -> Result<(), Failure> {
    use super::chart_archive_delete::{LIFECYCLE_ENDPOINT, MAX_LIFECYCLE_RESPONSE};
    use zeroize::Zeroizing;
    if !session.scope().can_write() || session.remaining_seconds(now()) == 0 {
        return Err("authorization");
    }
    let profile = session.profile_ref();
    let existing = pending(paths, keys, profile, &original.id)?;
    if existing.is_none() {
        queue(paths, keys, profile, original, baseline, draft)?;
    }
    let mut item = pending(paths, keys, profile, &original.id)?.ok_or("sync_conflict")?;
    if item.state == "conflict" {
        return Err("update_conflict");
    }
    if item.draft.chart != draft.chart {
        return Err("sync_conflict");
    }
    crate::android_connected_session::revalidate(transport, session, &now)
        .map_err(|_| "authorization")?;
    if item.token.is_none() {
        let body=Zeroizing::new(serde_json::to_string(&serde_json::json!({"operation":"prepareUpdate","syncId":item.remote,"chart":item.baseline})).map_err(|_|"archive_corrupt")?);
        let reply = transport
            .post_lifecycle(
                LIFECYCLE_ENDPOINT,
                session.bearer(),
                &body,
                std::time::Duration::from_secs(10),
                MAX_LIFECYCLE_RESPONSE,
            )
            .map_err(|_| "network")?;
        if !valid_response(&reply) {
            return Err("network");
        }
        if reply.status == 409 || reply.status == 404 {
            let error: ServerError = serde_json::from_slice(&reply.body).map_err(|_| "network")?;
            if !((reply.status == 409 && error.error == "conflict")
                || (reply.status == 404 && error.error == "not_found"))
            {
                return Err("network");
            }
            finish(paths, keys, profile, &original.id, &item, None)?;
            return Err("update_conflict");
        }
        if reply.status != 200 {
            return Err("network");
        }
        let response: Prepared = serde_json::from_slice(&reply.body).map_err(|_| "network")?;
        if response.contract_version != 1
            || response.sync_id != item.remote
            || response.chart_token.len() != 64
            || !response
                .chart_token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("network");
        }
        crate::android_connected_session::revalidate(transport, session, &now)
            .map_err(|_| "authorization")?;
        set_precondition(
            paths,
            keys,
            profile,
            &original.id,
            &item.mutation,
            &response.chart_token,
        )?;
        item.token = Some(response.chart_token);
    }
    let body=Zeroizing::new(serde_json::to_string(&serde_json::json!({"operation":"update","syncId":item.remote,"mutationId":item.mutation,"chartToken":item.token,"chart":item.draft.payload})).map_err(|_|"archive_corrupt")?);
    let reply = transport
        .post_lifecycle(
            LIFECYCLE_ENDPOINT,
            session.bearer(),
            &body,
            std::time::Duration::from_secs(10),
            MAX_LIFECYCLE_RESPONSE,
        )
        .map_err(|_| "sync_unconfirmed")?;
    if !valid_response(&reply) {
        return Err("sync_unconfirmed");
    }
    if reply.status == 409 {
        let error: ServerError =
            serde_json::from_slice(&reply.body).map_err(|_| "sync_unconfirmed")?;
        if error.error != "conflict" {
            return Err("sync_unconfirmed");
        }
        crate::android_connected_session::revalidate(transport, session, &now)
            .map_err(|_| "sync_unconfirmed")?;
        finish(paths, keys, profile, &original.id, &item, None).map_err(|_| "sync_unconfirmed")?;
        return Err("update_conflict");
    }
    if reply.status != 200 {
        return Err("sync_unconfirmed");
    }
    let response: Applied = serde_json::from_slice(&reply.body).map_err(|_| "sync_unconfirmed")?;
    if response.contract_version != 1
        || !["applied", "replayed"].contains(&response.status.as_str())
        || response.sync_id != item.remote
        || response.revision.starts_with('0')
        || !response.revision.bytes().all(|b| b.is_ascii_digit())
        || response.revision.parse::<i64>().ok().is_none_or(|n| n <= 0)
    {
        return Err("sync_unconfirmed");
    }
    crate::android_connected_session::revalidate(transport, session, &now)
        .map_err(|_| "sync_unconfirmed")?;
    finish(
        paths,
        keys,
        profile,
        &original.id,
        &item,
        Some(&response.revision),
    )
    .map_err(|_| "sync_unconfirmed")
}

#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn retry_for_session<
    T: super::chart_archive_delete::LifecycleTransport
        + crate::android_connected_session::SessionTransport,
>(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &crate::android_connected_session::VerifiedSession,
    transport: &T,
    id: &str,
    now: impl Fn() -> std::time::Instant,
) -> Result<(), Failure> {
    if !session.scope().can_write() || session.remaining_seconds(now()) == 0 {
        return Err("authorization");
    }
    let item = pending(paths, keys, session.profile_ref(), id)?.ok_or("not_pending")?;
    let original = {
        let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let archive = open_session(paths, keys)?;
        archive.connection.query_row("SELECT id,name,utc_iso,time_zone,lat_micro,lng_micro,place_name FROM saved_charts WHERE id=?1",[id],
            |r|Ok(ChartRecordV1{id:r.get(0)?,name:r.get(1)?,utc_iso:r.get(2)?,time_zone:r.get(3)?,lat_micro:r.get(4)?,lng_micro:r.get(5)?,place_name:r.get(6)?}))
            .optional().map_err(|e|classify(&e))?.ok_or("archive_corrupt")?
    };
    update_for_session(
        paths,
        keys,
        session,
        transport,
        &original,
        &item.baseline,
        &item.draft,
        now,
    )
}

/// A confirmed conflict can be detached as a local draft; an unconfirmed
/// mutation must never be discarded because the server may have applied it.
#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn keep_conflict_for_session(
    paths: &ArchivePaths,
    keys: &dyn KeyStore,
    session: &crate::android_connected_session::VerifiedSession,
    id: &str,
    now: std::time::Instant,
) -> Result<(), Failure> {
    if !session.scope().can_write() || session.remaining_seconds(now) == 0 {
        return Err("authorization");
    }
    let profile = session.profile_ref();
    let item = pending(paths, keys, profile, id)?.ok_or("not_pending")?;
    if item.state != "conflict" {
        return Err("sync_unconfirmed");
    }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut archive = open_session(paths, keys)?;
    let tx = archive
        .connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| classify(&e))?;
    let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3 AND mutation_id=?4 AND state='conflict')",
        params![id,profile,item.remote,item.mutation],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !exists {
        return Err("sync_conflict");
    }
    let c = &item.draft.chart;
    let changed=tx.execute("UPDATE saved_charts SET name=?2,utc_iso=?3,time_zone=?4,lat_micro=?5,lng_micro=?6,place_name=?7,updated_at_ms=MAX(updated_at_ms,?8) WHERE id=?1",
        params![id,c.name,c.utc_iso,c.time_zone,c.lat_micro,c.lng_micro,c.place_name,now_ms()?]).map_err(|e|classify(&e))?;
    let removed = tx
        .execute(
            "DELETE FROM chart_sync_update_outbox WHERE chart_id=?1 AND profile_ref=?2",
            params![id, profile],
        )
        .map_err(|e| classify(&e))?;
    let unlinked=tx.execute("DELETE FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3",
        params![id,profile,item.remote]).map_err(|e|classify(&e))?;
    let version:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if version==OWNED_SCHEMA_VERSION {tx.execute("DELETE FROM chart_account_ownership WHERE chart_id=?1 AND profile_ref=?2",params![id,profile]).map_err(|e|classify(&e))?;}
    if changed != 1 || removed != 1 || unlinked != 1 {
        return Err("sync_conflict");
    }
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &archive.connection)
}

fn now_ms() -> Result<i64, Failure> {
    let value = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "archive_unavailable")?
        .as_millis();
    i64::try_from(value).map_err(|_| "archive_unavailable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive_keys::fake::FakeKeyStore;
    use std::time::{SystemTime, UNIX_EPOCH};
    const LOCAL: &str = "11111111-1111-4111-8111-111111111111";
    const PROFILE: &str = "22222222-2222-4222-8222-222222222222";
    const OTHER: &str = "33333333-3333-4333-8333-333333333333";
    const REMOTE: &str = "44444444-4444-4444-8444-444444444444";
    const MUTATION: &str = "55555555-5555-4555-8555-555555555555";
    #[cfg(feature = "android-write-sync-experimental")]
    struct Server {
        calls: std::cell::RefCell<Vec<String>>,
        available: std::cell::Cell<bool>,
        conflict: std::cell::Cell<bool>,
        missing: bool,
    }
    #[cfg(feature = "android-write-sync-experimental")]
    impl crate::android_connected_session::SessionTransport for Server {
        fn get_session(
            &self,
            _: &str,
            _: &str,
            _: std::time::Duration,
            _: usize,
        ) -> Result<crate::android_connected_session::SessionResponse, ()> {
            Ok(crate::android_connected_session::SessionResponse{status:200,content_type:"application/json".into(),body:format!(r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read chart_sync:charts:write","profileRef":"{PROFILE}"}}"#).into_bytes()})
        }
    }
    #[cfg(feature = "android-write-sync-experimental")]
    impl super::super::chart_archive_delete::LifecycleTransport for Server {
        fn post_lifecycle(
            &self,
            _: &str,
            _: &str,
            body: &str,
            _: std::time::Duration,
            _: usize,
        ) -> Result<super::super::chart_archive_delete::LifecycleResponse, ()> {
            use super::super::chart_archive_delete::LifecycleResponse;
            self.calls.borrow_mut().push(body.into());
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            if self.conflict.get()
                && ((self.missing && body["operation"] == "prepareUpdate")
                    || (!self.missing && body["operation"] == "update"))
            {
                return Ok(LifecycleResponse {
                    status: if self.missing { 404 } else { 409 },
                    content_type: "application/json".into(),
                    body: if self.missing {
                        br#"{"error":"not_found"}"#.to_vec()
                    } else {
                        br#"{"error":"conflict"}"#.to_vec()
                    },
                });
            }
            if body["operation"] == "prepareUpdate" {
                return Ok(LifecycleResponse {
                    status: 200,
                    content_type: "application/json".into(),
                    body: format!(
                        r#"{{"contractVersion":1,"syncId":"{REMOTE}","chartToken":"{}"}}"#,
                        "a".repeat(64)
                    )
                    .into_bytes(),
                });
            }
            if !self.available.get() {
                return Err(());
            }
            Ok(LifecycleResponse{status:200,content_type:"application/json".into(),body:format!(r#"{{"contractVersion":1,"status":"replayed","syncId":"{REMOTE}","revision":"2"}}"#).into_bytes()})
        }
    }
    #[test]
    fn draft_is_sealed_durable_and_profile_bound_and_blocks_delete() {
        exercise(false);
        exercise(true);
    }
    fn exercise(_missing: bool) {
        let folder = std::env::temp_dir().join(format!(
            "vs-update-sync-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = ArchivePaths::in_folder(&folder);
        let keys = FakeKeyStore::empty();
        let chart = ChartRecordV1 {
            id: LOCAL.into(),
            name: "Old fictional name".into(),
            utc_iso: "2001-02-03T04:05:06.000Z".into(),
            time_zone: "UTC".into(),
            lat_micro: 0,
            lng_micro: 0,
            place_name: String::new(),
        };
        let payload:CreatePayload=serde_json::from_value(serde_json::json!({"mutationId":MUTATION,"name":chart.name,"localDate":"2001-02-03",
            "localTime":"04:05:06","timeUnknown":false,"utcIso":chart.utc_iso,"timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]})).unwrap();
        let save = ArchiveRequestV1 {
            protocol_version: 1,
            operation: "save".into(),
            chart: Some(chart.clone()),
            id: None,
        };
        assert_eq!(handle(&paths, &keys, &save, 1).status, "ok");
        {
            let _guard = ARCHIVE_LOCK.lock().unwrap();
            let session = open_session(&paths, &keys).unwrap();
            session
                .connection
                .execute_batch(super::super::chart_archive_sync::SYNC_SCHEMA)
                .unwrap();
            session
                .connection
                .execute(
                    "INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,'1')",
                    params![LOCAL, PROFILE, OTHER, REMOTE],
                )
                .unwrap();
            persist(&paths, &keys, &session.connection).unwrap();
        }
        let mut target = chart.clone();
        target.name = "New fictional name".into();
        let target_payload:CreatePayload=serde_json::from_value(serde_json::json!({"mutationId":MUTATION,"name":target.name,"localDate":"2001-02-03",
            "localTime":"04:05:06","timeUnknown":false,"utcIso":target.utc_iso,"timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]})).unwrap();
        let draft = Draft {
            chart: target.clone(),
            payload: target_payload,
        };
        assert_eq!(
            queue(&paths, &keys, PROFILE, &chart, &payload, &draft),
            Ok(())
        );
        assert_eq!(
            queue(&paths, &keys, PROFILE, &chart, &payload, &draft),
            Ok(())
        );
        assert!(pending(&paths, &keys, OTHER, LOCAL).unwrap().is_none());
        assert_eq!(
            pending(&paths, &keys, PROFILE, LOCAL)
                .unwrap()
                .unwrap()
                .draft
                .chart,
            target
        );
        let ciphertext = fs::read(&paths.sealed).unwrap();
        assert!(!ciphertext
            .windows(target.name.len())
            .any(|bytes| bytes == target.name.as_bytes()));
        let deletion = ArchiveRequestV1 {
            protocol_version: 1,
            operation: "delete".into(),
            chart: None,
            id: Some(LOCAL.into()),
        };
        assert_eq!(handle(&paths, &keys, &deletion, 2).status, "sync_locked");
        assert!(matches!(
            super::super::chart_archive_delete::context(&paths, &keys, PROFILE, &chart),
            Err("sync_conflict")
        ));
        let before = fs::read(&paths.sealed).unwrap();
        fs::create_dir(&paths.staging).unwrap();
        assert_eq!(
            set_precondition(&paths, &keys, PROFILE, LOCAL, MUTATION, &"a".repeat(64)),
            Err("archive_unavailable")
        );
        assert_eq!(fs::read(&paths.sealed).unwrap(), before);
        fs::remove_dir(&paths.staging).unwrap();
        assert!(pending(&paths, &keys, PROFILE, LOCAL)
            .unwrap()
            .unwrap()
            .token
            .is_none());
        #[cfg(feature = "android-write-sync-experimental")]
        {
            use crate::android_token_exchange::{TokenScope, UnverifiedGrant};
            use std::time::{Duration, Instant};
            let server = Server {
                calls: std::cell::RefCell::new(vec![]),
                available: std::cell::Cell::new(false),
                conflict: std::cell::Cell::new(false),
                missing: _missing,
            };
            let now = Instant::now();
            let session = crate::android_connected_session::verify(
                &server,
                UnverifiedGrant::synthetic(
                    TokenScope::ReadAndChartWrite,
                    now + Duration::from_secs(60),
                ),
                || now,
            )
            .ok()
            .unwrap();
            assert_eq!(
                retry_for_session(&paths, &keys, &session, &server, LOCAL, || now),
                Err("sync_unconfirmed")
            );
            assert_eq!(
                keep_conflict_for_session(&paths, &keys, &session, LOCAL, now),
                Err("sync_unconfirmed")
            );
            assert!(
                stored_chart_matches(&open_session(&paths, &keys).unwrap().connection, &chart)
                    .unwrap()
            );
            server.available.set(true);
            fs::create_dir(&paths.staging).unwrap();
            assert_eq!(
                retry_for_session(&paths, &keys, &session, &server, LOCAL, || now),
                Err("sync_unconfirmed")
            );
            fs::remove_dir(&paths.staging).unwrap();
            assert!(
                stored_chart_matches(&open_session(&paths, &keys).unwrap().connection, &chart)
                    .unwrap()
            );
            assert_eq!(
                retry_for_session(&paths, &keys, &session, &server, LOCAL, || now),
                Ok(())
            );
            let calls = server.calls.borrow();
            assert_eq!(calls.len(), 4);
            assert_eq!(calls[1], calls[2]);
            assert_eq!(calls[2], calls[3]);
            assert!(pending(&paths, &keys, PROFILE, LOCAL).unwrap().is_none());
            assert!(stored_chart_matches(
                &open_session(&paths, &keys).unwrap().connection,
                &target
            )
            .unwrap());
            drop(calls);
            let next = "66666666-6666-4666-8666-666666666666";
            let mut base_json = serde_json::to_value(&draft.payload).unwrap();
            base_json["mutationId"] = next.into();
            let next_base: CreatePayload = serde_json::from_value(base_json.clone()).unwrap();
            let mut final_chart = target.clone();
            final_chart.name = "Retained conflict draft".into();
            base_json["name"] = final_chart.name.clone().into();
            let final_draft = Draft {
                chart: final_chart.clone(),
                payload: serde_json::from_value(base_json).unwrap(),
            };
            server.conflict.set(true);
            assert_eq!(
                update_for_session(
                    &paths,
                    &keys,
                    &session,
                    &server,
                    &target,
                    &next_base,
                    &final_draft,
                    || now
                ),
                Err("update_conflict")
            );
            assert!(stored_chart_matches(
                &open_session(&paths, &keys).unwrap().connection,
                &target
            )
            .unwrap());
            assert_eq!(
                keep_conflict_for_session(&paths, &keys, &session, LOCAL, now),
                Ok(())
            );
            assert!(stored_chart_matches(
                &open_session(&paths, &keys).unwrap().connection,
                &final_chart
            )
            .unwrap());
            assert!(pending(&paths, &keys, PROFILE, LOCAL).unwrap().is_none());
            assert!(matches!(
                super::super::chart_archive_delete::context(&paths, &keys, PROFILE, &final_chart),
                Err("not_linked")
            ));
        }
        let temp = fs::canonicalize(std::env::temp_dir()).ok();
        let path = fs::canonicalize(&folder).ok();
        if folder
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("vs-update-sync-"))
            && path.as_ref().and_then(|p| p.parent()) == temp.as_deref()
            && fs::symlink_metadata(&folder).is_ok_and(|m| !m.file_type().is_symlink())
        {
            let _ = fs::remove_dir_all(&folder);
        }
    }
}
