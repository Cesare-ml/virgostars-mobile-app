//! Default-off chart-create outbox stored in the same sealed SQLite archive.
//! No transport, authorization, or IPC is registered here.
use super::*;
use rusqlite::OptionalExtension;

const SYNC_SCHEMA: &str = "CREATE TABLE chart_sync_create_outbox (
    chart_id TEXT PRIMARY KEY NOT NULL REFERENCES saved_charts(id) ON DELETE RESTRICT,
    profile_ref TEXT NOT NULL, mutation_id TEXT NOT NULL UNIQUE, payload_json TEXT NOT NULL
  ) STRICT;
  CREATE TABLE chart_sync_create_links (
    chart_id TEXT PRIMARY KEY NOT NULL REFERENCES saved_charts(id) ON DELETE RESTRICT,
    profile_ref TEXT NOT NULL, mutation_id TEXT NOT NULL UNIQUE,
    remote_sync_id TEXT NOT NULL, revision TEXT NOT NULL, UNIQUE(profile_ref, remote_sync_id)
  ) STRICT;
  PRAGMA user_version=2;";

/// Exact ordered server body. No groups are supported by this candidate.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreatePayload {
    mutation_id: String, name: String, local_date: String, local_time: String,
    time_unknown: bool, utc_iso: String, time_zone: String, lat_micro: i32,
    lng_micro: i32, place_name: String, groups: Vec<String>,
}

fn payload_matches(chart: &ChartRecordV1, payload: &CreatePayload) -> bool {
    let normalized = |s: &str| if s.len() == 24 && s.ends_with(".000Z") { s.to_owned() } else if s.len() == 20 && s.ends_with('Z') {
        format!("{}.000Z", &s[..s.len()-1])
    } else { String::new() };
    valid_record(chart) && valid_id(&payload.mutation_id) && !payload.name.is_empty()
        && payload.name == chart.name && payload.time_zone == chart.time_zone
        && payload.lat_micro == chart.lat_micro && payload.lng_micro == chart.lng_micro
        && payload.place_name == chart.place_name && payload.place_name.chars().count() <= 100
        && payload.groups.is_empty() && !payload.time_unknown
        && payload.local_date.len() == 10 && payload.local_time.len() == 8
        && normalized(&payload.utc_iso) == normalized(&chart.utc_iso)
        && normalized(&chart.utc_iso).ends_with(".000Z")
}

fn queue(paths: &ArchivePaths, keys: &dyn KeyStore, profile: &str,
    chart: &ChartRecordV1, payload: &CreatePayload) -> Result<(), Failure> {
    if !valid_id(profile) || !payload_matches(chart, payload) { return Err("invalid_request"); }
    let body = serde_json::to_string(payload).map_err(|_| "invalid_request")?;
    if body.len() > 4096 { return Err("invalid_request"); }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut session = open_session(paths, keys)?;
    let tx = session.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e| classify(&e))?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(|e| classify(&e))?;
    if version == SCHEMA_VERSION { tx.execute_batch(SYNC_SCHEMA).map_err(|e| classify(&e))?; }
    let current: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM saved_charts WHERE id=?1 AND name=?2 AND utc_iso=?3 AND time_zone=?4 AND lat_micro=?5 AND lng_micro=?6 AND place_name=?7)",
        params![chart.id,chart.name,chart.utc_iso,chart.time_zone,chart.lat_micro,chart.lng_micro,chart.place_name], |r| r.get(0)).map_err(|e| classify(&e))?;
    if !current { return Err("sync_conflict"); }
    let linked: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE chart_id=?1 OR mutation_id=?2)", params![chart.id,payload.mutation_id], |r| r.get(0)).map_err(|e| classify(&e))?;
    if linked { return Err("sync_conflict"); }
    let old: Option<(String,String,String)> = tx.query_row("SELECT profile_ref,mutation_id,payload_json FROM chart_sync_create_outbox WHERE chart_id=?1",
        [&chart.id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|e| classify(&e))?;
    if let Some(old) = old {
        if old != (profile.to_owned(),payload.mutation_id.clone(),body) { return Err("sync_conflict"); }
        return Ok(());
    }
    tx.execute("INSERT INTO chart_sync_create_outbox(chart_id,profile_ref,mutation_id,payload_json) VALUES(?1,?2,?3,?4)",
        params![chart.id,profile,payload.mutation_id,body]).map_err(|_| "sync_conflict")?;
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &session.connection)
}

/// Read only this authenticated profile's persisted payload, for an exact retry.
fn pending(paths: &ArchivePaths, keys: &dyn KeyStore, profile: &str, chart_id: &str) -> Result<Option<CreatePayload>, Failure> {
    if !valid_id(profile) || !valid_id(chart_id) { return Err("invalid_request"); }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let session = open_session(paths, keys)?;
    let version: i64 = session.connection.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| classify(&e))?;
    if version == SCHEMA_VERSION { return Ok(None); }
    let body: Option<String> = session.connection.query_row("SELECT payload_json FROM chart_sync_create_outbox WHERE chart_id=?1 AND profile_ref=?2",
        params![chart_id,profile], |r| r.get(0)).optional().map_err(|e| classify(&e))?;
    body.map(|s| serde_json::from_str(&s).map_err(|_| "archive_corrupt")).transpose()
}

/// Only a separately authenticated and validated server response may call this.
/// Remove the pending operation and create the durable account link together.
fn acknowledge(paths: &ArchivePaths, keys: &dyn KeyStore, profile: &str, chart_id: &str,
    mutation_id: &str, remote_id: &str, revision: &str) -> Result<(), Failure> {
    if !valid_id(profile) || !valid_id(chart_id) || !valid_id(mutation_id) || !valid_id(remote_id)
        || revision.starts_with('0') || !revision.bytes().all(|b| b.is_ascii_digit())
        || revision.parse::<i64>().ok().is_none_or(|n| n <= 0) {
        return Err("invalid_request");
    }
    let _guard = ARCHIVE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut session = open_session(paths, keys)?;
    let tx = session.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e| classify(&e))?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| classify(&e))?;
    if version != SYNC_SCHEMA_VERSION { return Err("sync_conflict"); }
    let matches: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE chart_id=?1 AND profile_ref=?2 AND mutation_id=?3)",
        params![chart_id,profile,mutation_id], |r| r.get(0)).map_err(|e| classify(&e))?;
    if !matches {
        let replay: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND mutation_id=?3 AND remote_sync_id=?4 AND revision=?5)",
            params![chart_id,profile,mutation_id,remote_id,revision], |r| r.get(0)).map_err(|e| classify(&e))?;
        return if replay { Ok(()) } else { Err("sync_conflict") };
    }
    tx.execute("INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,?5)",params![chart_id,profile,mutation_id,remote_id,revision]).map_err(|_| "sync_conflict")?;
    tx.execute("DELETE FROM chart_sync_create_outbox WHERE chart_id=?1 AND profile_ref=?2 AND mutation_id=?3",params![chart_id,profile,mutation_id]).map_err(|e| classify(&e))?;
    tx.commit().map_err(|e| classify(&e))?;
    persist(paths, keys, &session.connection)
}

// A future caller must obtain this session through server verification; the
// current Android verifier deliberately rejects the write scope.
#[cfg(feature = "android-write-sync-experimental")]
fn write_profile(session: &crate::android_connected_session::VerifiedSession, now: std::time::Instant) -> Result<&str, Failure> {
    if session.scope() != crate::android_token_exchange::TokenScope::ReadAndChartWrite || session.remaining_seconds(now) == 0 {
        return Err("authorization");
    }
    Ok(session.profile_ref())
}

/// These entry points never accept an account identity from the WebView.
#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn enqueue_for_session(paths: &ArchivePaths, keys: &dyn KeyStore,
    session: &crate::android_connected_session::VerifiedSession, now: std::time::Instant,
    chart: &ChartRecordV1, payload: &CreatePayload) -> Result<(), Failure> {
    queue(paths,keys,write_profile(session,now)?,chart,payload)
}

#[cfg(feature = "android-write-sync-experimental")]
pub(crate) fn pending_for_session(paths: &ArchivePaths, keys: &dyn KeyStore,
    session: &crate::android_connected_session::VerifiedSession, now: std::time::Instant,
    chart_id: &str) -> Result<Option<CreatePayload>, Failure> {
    pending(paths,keys,write_profile(session,now)?,chart_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive_keys::fake::FakeKeyStore;
    use std::time::{SystemTime, UNIX_EPOCH};
    const CHART: &str = "11111111-1111-4111-8111-111111111111";
    const PROFILE: &str = "22222222-2222-4222-8222-222222222222";
    const OTHER: &str = "33333333-3333-4333-8333-333333333333";
    const MUTATION: &str = "44444444-4444-4444-8444-444444444444";
    const REMOTE: &str = "55555555-5555-4555-8555-555555555555";
    struct Fixture { folder:PathBuf, paths:ArchivePaths, keys:FakeKeyStore, chart:ChartRecordV1, payload:CreatePayload }
    impl Fixture {
        fn new() -> Self {
            let folder=std::env::temp_dir().join(format!("vs-sync-outbox-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
            let paths=ArchivePaths::in_folder(&folder);
            let keys=FakeKeyStore::empty();
            let chart=ChartRecordV1{id:CHART.into(),name:"Fictional sync subject".into(),utc_iso:"2001-02-03T04:05:06.000Z".into(),
                time_zone:"UTC".into(),lat_micro:0,lng_micro:0,place_name:"Fictional place".into()};
            let payload=CreatePayload{mutation_id:MUTATION.into(),name:chart.name.clone(),local_date:"2001-02-03".into(),local_time:"04:05:06".into(),
                time_unknown:false,utc_iso:chart.utc_iso.clone(),time_zone:chart.time_zone.clone(),lat_micro:0,lng_micro:0,place_name:chart.place_name.clone(),groups:vec![]};
            let req=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(chart.clone()),id:None};
            assert_eq!(handle(&paths,&keys,&req,123).status,"ok");
            Self{folder,paths,keys,chart,payload}
        }
        fn queue(&self) -> Result<(),Failure> { queue(&self.paths,&self.keys,PROFILE,&self.chart,&self.payload) }
        fn ack(&self,profile:&str,remote:&str) -> Result<(),Failure> { acknowledge(&self.paths,&self.keys,profile,CHART,MUTATION,remote,"1") }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp=fs::canonicalize(std::env::temp_dir()).ok();
            let folder=fs::canonicalize(&self.folder).ok();
            let named=self.folder.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("vs-sync-outbox-"));
            if named && temp.is_some() && folder.as_ref().and_then(|p|p.parent())==temp.as_deref()
                && fs::symlink_metadata(&self.folder).is_ok_and(|m|!m.file_type().is_symlink()) { let _=fs::remove_dir_all(&self.folder); }
        }
    }
    #[test]
    fn pending_create_is_encrypted_durable_profile_bound_and_locks_edits() {
        let f=Fixture::new();
        assert_eq!(f.queue(),Ok(()));
        let ciphertext=fs::read(&f.paths.sealed).unwrap();
        assert!(!ciphertext.windows(f.chart.name.len()).any(|b|b==f.chart.name.as_bytes()));
        assert!(pending(&f.paths,&f.keys,PROFILE,CHART).unwrap().is_some_and(|p|p==f.payload));
        assert!(pending(&f.paths,&f.keys,OTHER,CHART).unwrap().is_none());
        assert_eq!(f.queue(),Ok(()));
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),ciphertext);
        assert_eq!(queue(&f.paths,&f.keys,OTHER,&f.chart,&f.payload),Err("sync_conflict"));
        let save=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(f.chart.clone()),id:None};
        let delete=ArchiveRequestV1{protocol_version:1,operation:"delete".into(),chart:None,id:Some(CHART.into())};
        assert_eq!(handle(&f.paths,&f.keys,&save,200).status,"sync_locked");
        assert_eq!(handle(&f.paths,&f.keys,&delete,200).status,"sync_locked");
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),ciphertext);
    }
    #[test]
    fn acknowledgement_is_atomic_owner_and_mutation_bound_and_replay_safe() {
        let f=Fixture::new(); f.queue().unwrap();
        assert_eq!(f.ack(OTHER,REMOTE),Err("sync_conflict"));
        assert!(pending(&f.paths,&f.keys,PROFILE,CHART).unwrap().is_some());
        let before=fs::read(&f.paths.sealed).unwrap();
        fs::create_dir(&f.paths.staging).unwrap();
        assert_eq!(f.ack(PROFILE,REMOTE),Err("archive_unavailable"));
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),before);
        fs::remove_dir(&f.paths.staging).unwrap();
        assert!(pending(&f.paths,&f.keys,PROFILE,CHART).unwrap().is_some());
        assert_eq!(f.ack(PROFILE,REMOTE),Ok(()));
        assert!(pending(&f.paths,&f.keys,PROFILE,CHART).unwrap().is_none());
        let after=fs::read(&f.paths.sealed).unwrap();
        assert_eq!(f.ack(PROFILE,REMOTE),Ok(()));
        assert_eq!(f.ack(PROFILE,OTHER),Err("sync_conflict"));
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),after);
        let mut second=f.chart.clone(); second.id=OTHER.into();
        let second_save=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(second.clone()),id:None};
        assert_eq!(handle(&f.paths,&f.keys,&second_save,200).status,"ok");
        assert_eq!(queue(&f.paths,&f.keys,PROFILE,&second,&f.payload),Err("sync_conflict"));
        let delete=ArchiveRequestV1{protocol_version:1,operation:"delete".into(),chart:None,id:Some(CHART.into())};
        assert_eq!(handle(&f.paths,&f.keys,&delete,200).status,"sync_locked");
    }
    #[test]
    fn rejects_stale_or_lossy_payloads_and_failed_disk_write_preserves_v1() {
        let f=Fixture::new();
        let before=fs::read(&f.paths.sealed).unwrap();
        let mut stale=f.chart.clone(); stale.name="Changed".into();
        let mut stale_payload=f.payload.clone(); stale_payload.name=stale.name.clone();
        assert_eq!(queue(&f.paths,&f.keys,PROFILE,&stale,&stale_payload),Err("sync_conflict"));
        let mut lossy=f.payload.clone(); lossy.utc_iso="2001-02-03T04:05:06.123Z".into();
        assert_eq!(queue(&f.paths,&f.keys,PROFILE,&f.chart,&lossy),Err("invalid_request"));
        fs::create_dir(&f.paths.staging).unwrap();
        assert_eq!(f.queue(),Err("archive_unavailable"));
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),before);
        fs::remove_dir(&f.paths.staging).unwrap();
        assert!(pending(&f.paths,&f.keys,PROFILE,CHART).unwrap().is_none());
        assert_eq!(f.queue(),Ok(()));
    }
}
