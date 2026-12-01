//! Profile-bound durable deletion for the experimental connected archive.
//! An unconfirmed request is never discarded or assigned a new mutation ID.
use super::*;
use super::chart_archive_sync::{payload_matches,CreatePayload};
use rusqlite::OptionalExtension;
use std::time::Duration;
use zeroize::Zeroizing;

pub(crate) const LIFECYCLE_ENDPOINT:&str="https://api.virgostars.it/chart-sync/v1/chart-lifecycle";
pub(crate) const MAX_LIFECYCLE_RESPONSE:usize=4096;
const TIMEOUT:Duration=Duration::from_secs(10);
pub(super) const DELETE_SCHEMA:&str="CREATE TABLE chart_sync_delete_outbox (
  chart_id TEXT PRIMARY KEY NOT NULL REFERENCES saved_charts(id) ON DELETE RESTRICT,
  profile_ref TEXT NOT NULL, remote_sync_id TEXT NOT NULL, mutation_id TEXT NOT NULL UNIQUE,
  chart_token TEXT NOT NULL, base_account_sync_id TEXT, state TEXT NOT NULL CHECK(state IN ('pending','conflict'))
) STRICT; PRAGMA user_version=3;";

pub(crate) struct LifecycleResponse { pub(crate) status:u16,pub(crate) content_type:String,pub(crate) body:Vec<u8> }
pub(crate) trait LifecycleTransport {
    fn post_lifecycle(&self,endpoint:&str,bearer:&str,body:&str,timeout:Duration,max:usize)->Result<LifecycleResponse,()>;
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Prepared { contract_version:u8,sync_id:String,chart_token:String,#[serde(deserialize_with="required_option")] account_sync_id:Option<String> }
fn required_option<'de,D:serde::Deserializer<'de>>(deserializer:D)->Result<Option<String>,D::Error> {
    <Option<String> as Deserialize>::deserialize(deserializer)
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Applied { contract_version:u8,status:String,sync_id:String,revision:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServerError { error:String }
#[derive(Clone,PartialEq,Eq)]
pub(super) struct Pending { remote:String,mutation:String,token:String,account:Option<String>,state:String }

fn valid_token(value:&str)->bool { value.len()==64 && value.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)) }
fn exact_json(response:&LifecycleResponse)->bool {
    !response.body.is_empty() && response.body.len()<=MAX_LIFECYCLE_RESPONSE &&
    matches!(response.content_type.to_ascii_lowercase().as_str(),"application/json"|"application/json; charset=utf-8")
}
fn valid_revision(value:&str)->bool {
    !value.starts_with('0') && value.bytes().all(|b|b.is_ascii_digit()) && value.parse::<i64>().ok().is_some_and(|n|n>0)
}

pub(super) fn stored_chart_matches(connection:&Connection,chart:&ChartRecordV1)->Result<bool,Failure> {
    connection.query_row("SELECT EXISTS(SELECT 1 FROM saved_charts WHERE id=?1 AND name=?2 AND utc_iso=?3 AND time_zone=?4 AND lat_micro=?5 AND lng_micro=?6 AND place_name=?7)",
        params![chart.id,chart.name,chart.utc_iso,chart.time_zone,chart.lat_micro,chart.lng_micro,chart.place_name],|r|r.get(0)).map_err(|e|classify(&e))
}

/// A pending operation belonging to a different profile is never returned.
pub(super) fn context(paths:&ArchivePaths,keys:&dyn KeyStore,profile:&str,chart:&ChartRecordV1)->Result<(String,Option<Pending>),Failure> {
    if !valid_id(profile) || !valid_record(chart) {return Err("invalid_request");}
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let session=open_session(paths,keys)?;
    if !stored_chart_matches(&session.connection,chart)? {return Err("sync_conflict");}
    let version:i64=session.connection.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if version==SCHEMA_VERSION {return Err("not_linked");}
    let remote:Option<String>=session.connection.query_row("SELECT remote_sync_id FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2",
        params![chart.id,profile],|r|r.get(0)).optional().map_err(|e|classify(&e))?;
    let remote=remote.ok_or("not_linked")?;
    if !valid_id(&remote) {return Err("archive_corrupt");}
    if version>=UPDATE_SCHEMA_VERSION {
        let updating:bool=session.connection.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1)",[&chart.id],|r|r.get(0)).map_err(|e|classify(&e))?;
        if updating {return Err("sync_conflict");}
    }
    let pending=if version>=DELETE_SCHEMA_VERSION {
        session.connection.query_row("SELECT remote_sync_id,mutation_id,chart_token,base_account_sync_id,state FROM chart_sync_delete_outbox WHERE chart_id=?1 AND profile_ref=?2",
            params![chart.id,profile],|r|Ok(Pending{remote:r.get(0)?,mutation:r.get(1)?,token:r.get(2)?,account:r.get(3)?,state:r.get(4)?}))
            .optional().map_err(|e|classify(&e))?
    } else {None};
    if pending.as_ref().is_some_and(|p|p.remote!=remote || !valid_id(&p.mutation) || !valid_token(&p.token)
        || p.account.as_ref().is_some_and(|id|!valid_id(id)) || !["pending","conflict"].contains(&p.state.as_str())) {return Err("archive_corrupt");}
    Ok((remote,pending))
}

fn queue(paths:&ArchivePaths,keys:&dyn KeyStore,profile:&str,chart:&ChartRecordV1,pending:&Pending)->Result<(),Failure> {
    if !valid_id(profile)||!valid_id(&pending.remote)||!valid_id(&pending.mutation)||!valid_token(&pending.token)
        || pending.account.as_ref().is_some_and(|id|!valid_id(id)) || pending.state!="pending" {return Err("invalid_request");}
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let mut session=open_session(paths,keys)?;
    let tx=session.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e|classify(&e))?;
    let version:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if version==SYNC_SCHEMA_VERSION {tx.execute_batch(DELETE_SCHEMA).map_err(|e|classify(&e))?;}
    else if version!=DELETE_SCHEMA_VERSION && version!=UPDATE_SCHEMA_VERSION && version!=OWNED_SCHEMA_VERSION {return Err("sync_conflict");}
    if !stored_chart_matches(&tx,chart)? {return Err("sync_conflict");}
    if version>=UPDATE_SCHEMA_VERSION {
        let updating:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1)",[&chart.id],|r|r.get(0)).map_err(|e|classify(&e))?;
        if updating {return Err("sync_conflict");}
    }
    let linked:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3)",
        params![chart.id,profile,pending.remote],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !linked {return Err("sync_conflict");}
    let used:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE mutation_id=?1 UNION ALL SELECT 1 FROM chart_sync_create_outbox WHERE mutation_id=?1)",
        [&pending.mutation],|r|r.get(0)).map_err(|e|classify(&e))?;
    if used {return Err("sync_conflict");}
    if version>=UPDATE_SCHEMA_VERSION {
        let used:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE mutation_id=?1)",[&pending.mutation],|r|r.get(0)).map_err(|e|classify(&e))?;
        if used {return Err("sync_conflict");}
    }
    tx.execute("INSERT INTO chart_sync_delete_outbox VALUES(?1,?2,?3,?4,?5,?6,'pending')",
        params![chart.id,profile,pending.remote,pending.mutation,pending.token,pending.account]).map_err(|_|"sync_conflict")?;
    tx.commit().map_err(|e|classify(&e))?;
    persist(paths,keys,&session.connection)
}

fn finish(paths:&ArchivePaths,keys:&dyn KeyStore,profile:&str,chart_id:&str,pending:&Pending,conflict:bool)->Result<(),Failure> {
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let mut session=open_session(paths,keys)?;
    let tx=session.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e|classify(&e))?;
    let matched:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_delete_outbox WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3 AND mutation_id=?4 AND chart_token=?5 AND base_account_sync_id IS ?6 AND state='pending')",
        params![chart_id,profile,pending.remote,pending.mutation,pending.token,pending.account],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !matched {return Err("sync_conflict");}
    if conflict {
        tx.execute("UPDATE chart_sync_delete_outbox SET state='conflict' WHERE chart_id=?1",[chart_id]).map_err(|e|classify(&e))?;
    } else {
        tx.execute("DELETE FROM chart_sync_delete_outbox WHERE chart_id=?1",[chart_id]).map_err(|e|classify(&e))?;
        let version:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
        if version==OWNED_SCHEMA_VERSION {tx.execute("DELETE FROM chart_account_ownership WHERE chart_id=?1 AND profile_ref=?2",params![chart_id,profile]).map_err(|e|classify(&e))?;}
        let links=tx.execute("DELETE FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2 AND remote_sync_id=?3",
            params![chart_id,profile,pending.remote]).map_err(|e|classify(&e))?;
        let charts=tx.execute("DELETE FROM saved_charts WHERE id=?1",[chart_id]).map_err(|e|classify(&e))?;
        if links!=1 || charts!=1 {return Err("sync_conflict");}
    }
    tx.commit().map_err(|e|classify(&e))?;
    persist(paths,keys,&session.connection)
}

fn cancel_conflict(paths:&ArchivePaths,keys:&dyn KeyStore,profile:&str,chart_id:&str)->Result<(),Failure> {
    if !valid_id(profile)||!valid_id(chart_id) {return Err("invalid_request");}
    let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
    let mut session=open_session(paths,keys)?;
    let tx=session.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e|classify(&e))?;
    let version:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !(SYNC_SCHEMA_VERSION..=OWNED_SCHEMA_VERSION).contains(&version) {return Err("sync_conflict");}
    let linked:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2)",params![chart_id,profile],|r|r.get(0)).map_err(|e|classify(&e))?;
    if !linked {return Err("sync_conflict");}
    let create:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_create_outbox WHERE chart_id=?1)",[chart_id],|r|r.get(0)).map_err(|e|classify(&e))?;
    let updating=version>=UPDATE_SCHEMA_VERSION && tx.query_row("SELECT EXISTS(SELECT 1 FROM chart_sync_update_outbox WHERE chart_id=?1)",[chart_id],|r|r.get::<_,bool>(0)).map_err(|e|classify(&e))?;
    if create || updating {return Err("sync_conflict");}
    if version>=DELETE_SCHEMA_VERSION {
        let existing:Option<(String,String)>=tx.query_row("SELECT profile_ref,state FROM chart_sync_delete_outbox WHERE chart_id=?1",[chart_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|e|classify(&e))?;
        if let Some((owner,state))=existing {
            if owner!=profile {return Err("sync_conflict");}
            if state!="conflict" {return Err("sync_unconfirmed");}
            let removed=tx.execute("DELETE FROM chart_sync_delete_outbox WHERE chart_id=?1 AND profile_ref=?2 AND state='conflict'",params![chart_id,profile]).map_err(|e|classify(&e))?;
            if removed!=1 {return Err("sync_conflict");}
        }
    }
    // A preflight rejection has no outbox row. A confirmed conflict does; in
    // either case preserve the record as a device-local, unlinked copy.
    if version==OWNED_SCHEMA_VERSION {tx.execute("DELETE FROM chart_account_ownership WHERE chart_id=?1 AND profile_ref=?2",params![chart_id,profile]).map_err(|e|classify(&e))?;}
    let removed=tx.execute("DELETE FROM chart_sync_create_links WHERE chart_id=?1 AND profile_ref=?2",params![chart_id,profile]).map_err(|e|classify(&e))?;
    if removed!=1 {return Err("sync_conflict");}
    tx.commit().map_err(|e|classify(&e))?;
    persist(paths,keys,&session.connection).map_err(|_|"sync_unconfirmed")
}

#[cfg(feature="android-write-sync-experimental")]
pub(crate) fn keep_conflict_for_session(paths:&ArchivePaths,keys:&dyn KeyStore,
    session:&crate::android_connected_session::VerifiedSession,chart_id:&str,now:std::time::Instant)->Result<(),Failure> {
    if !session.scope().can_manage() || session.remaining_seconds(now)==0 {return Err("authorization");}
    cancel_conflict(paths,keys,session.profile_ref(),chart_id)
}

#[cfg(feature="android-write-sync-experimental")]
pub(crate) fn delete_for_session<T:LifecycleTransport+crate::android_connected_session::SessionTransport>(
    paths:&ArchivePaths,keys:&dyn KeyStore,session:&crate::android_connected_session::VerifiedSession,
    transport:&T,chart:&ChartRecordV1,baseline:&CreatePayload,now:impl Fn()->std::time::Instant)->Result<(),Failure> {
    if !session.scope().can_manage() || session.remaining_seconds(now())==0 {return Err("authorization");}
    if !payload_matches(chart,baseline) {return Err("invalid_request");}
    let profile=session.profile_ref();
    crate::android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
    let (remote,existing)=context(paths,keys,profile,chart)?;
    let pending=if let Some(value)=existing {value} else {
        let body=Zeroizing::new(serde_json::to_string(&serde_json::json!({"operation":"prepareDelete","syncId":remote,"chart":baseline})).map_err(|_|"invalid_request")?);
        let response=transport.post_lifecycle(LIFECYCLE_ENDPOINT,session.bearer(),&body,TIMEOUT,MAX_LIFECYCLE_RESPONSE).map_err(|_|"network")?;
        if response.status==409 && exact_json(&response) {return Err("sync_conflict");}
        if response.status==404 && exact_json(&response) && serde_json::from_slice::<ServerError>(&response.body).is_ok_and(|error|error.error=="not_found") {return Err("sync_conflict");}
        if response.status!=200 || !exact_json(&response) {return Err("network");}
        let reply:Prepared=serde_json::from_slice(&response.body).map_err(|_|"network")?;
        if reply.contract_version!=1 || reply.sync_id!=remote || !valid_token(&reply.chart_token)
            || reply.account_sync_id.as_ref().is_some_and(|id|!valid_id(id)) {return Err("network");}
        crate::android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let pending=Pending{remote:remote.clone(),mutation:baseline.mutation_id.clone(),token:reply.chart_token,account:reply.account_sync_id,state:"pending".into()};
        queue(paths,keys,profile,chart,&pending)?; pending
    };
    send_queued(paths,keys,session,transport,&chart.id,&pending,now)
}

#[cfg(feature="android-write-sync-experimental")]
fn send_queued<T:LifecycleTransport+crate::android_connected_session::SessionTransport>(
    paths:&ArchivePaths,keys:&dyn KeyStore,session:&crate::android_connected_session::VerifiedSession,
    transport:&T,chart_id:&str,pending:&Pending,now:impl Fn()->std::time::Instant)->Result<(),Failure> {
    if !session.scope().can_manage() || session.remaining_seconds(now())==0 {return Err("authorization");}
    let profile=session.profile_ref();
    if pending.state=="conflict" {return Err("sync_conflict");}
    let body=Zeroizing::new(serde_json::to_string(&serde_json::json!({"operation":"deleteChecked","syncId":pending.remote,
        "mutationId":pending.mutation,"chartToken":pending.token,"baseAccountSyncId":pending.account})).map_err(|_|"archive_corrupt")?);
    let response=transport.post_lifecycle(LIFECYCLE_ENDPOINT,session.bearer(),&body,TIMEOUT,MAX_LIFECYCLE_RESPONSE).map_err(|_|"sync_unconfirmed")?;
    if !exact_json(&response) {return Err("sync_unconfirmed");}
    if response.status==409 {
        let error:ServerError=serde_json::from_slice(&response.body).map_err(|_|"sync_unconfirmed")?;
        if error.error!="conflict" {return Err("sync_unconfirmed");}
        crate::android_connected_session::revalidate(transport,session,&now).map_err(|_|"sync_unconfirmed")?;
        finish(paths,keys,profile,chart_id,pending,true).map_err(|_|"sync_unconfirmed")?;
        return Err("sync_conflict");
    }
    if response.status!=200 {return Err("sync_unconfirmed");}
    let reply:Applied=serde_json::from_slice(&response.body).map_err(|_|"sync_unconfirmed")?;
    if reply.contract_version!=1 || !["applied","replayed"].contains(&reply.status.as_str()) || reply.sync_id!=pending.remote || !valid_revision(&reply.revision) {return Err("sync_unconfirmed");}
    crate::android_connected_session::revalidate(transport,session,&now).map_err(|_|"sync_unconfirmed")?;
    finish(paths,keys,profile,chart_id,pending,false).map_err(|_|"sync_unconfirmed")
}

/// Retry an already prepared deletion without requiring the WebView to retain
/// or reconstruct its original baseline. The sealed mutation is authoritative.
#[cfg(feature="android-write-sync-experimental")]
pub(crate) fn retry_for_session<T:LifecycleTransport+crate::android_connected_session::SessionTransport>(
    paths:&ArchivePaths,keys:&dyn KeyStore,session:&crate::android_connected_session::VerifiedSession,
    transport:&T,chart_id:&str,now:impl Fn()->std::time::Instant)->Result<(),Failure> {
    if !session.scope().can_manage() || session.remaining_seconds(now())==0 {return Err("authorization");}
    if !valid_id(chart_id) {return Err("invalid_request");}
    let chart={
        let _guard=ARCHIVE_LOCK.lock().unwrap_or_else(|p|p.into_inner());
        let archive=open_session(paths,keys)?;
        archive.connection.query_row("SELECT id,name,utc_iso,time_zone,lat_micro,lng_micro,place_name FROM saved_charts WHERE id=?1",[chart_id],
            |r|Ok(ChartRecordV1{id:r.get(0)?,name:r.get(1)?,utc_iso:r.get(2)?,time_zone:r.get(3)?,lat_micro:r.get(4)?,lng_micro:r.get(5)?,place_name:r.get(6)?}))
            .optional().map_err(|e|classify(&e))?.ok_or("not_pending")?
    };
    crate::android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
    let (_,pending)=context(paths,keys,session.profile_ref(),&chart)?;
    send_queued(paths,keys,session,transport,chart_id,&pending.ok_or("not_pending")?,now)
}

#[cfg(all(test,feature="android-write-sync-experimental"))]
mod tests {
    use super::*;
    use crate::android_connected_session::{self,SessionResponse,SessionTransport};
    use crate::android_token_exchange::{TokenScope,UnverifiedGrant};
    use crate::archive_keys::fake::FakeKeyStore;
    use std::cell::{Cell,RefCell};
    use std::time::{Instant,SystemTime,UNIX_EPOCH};
    const LOCAL:&str="11111111-1111-4111-8111-111111111111";
    const PROFILE:&str="22222222-2222-4222-8222-222222222222";
    const OTHER:&str="33333333-3333-4333-8333-333333333333";
    const REMOTE:&str="44444444-4444-4444-8444-444444444444";
    const MUTATION:&str="55555555-5555-4555-8555-555555555555";
    struct Fixture{folder:PathBuf,paths:ArchivePaths,keys:FakeKeyStore,chart:ChartRecordV1,baseline:CreatePayload}
    impl Fixture {
        fn new()->Self {
            let folder=std::env::temp_dir().join(format!("vs-delete-sync-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
            let paths=ArchivePaths::in_folder(&folder);let keys=FakeKeyStore::empty();
            let chart=ChartRecordV1{id:LOCAL.into(),name:"Fictional".into(),utc_iso:"2001-02-03T04:05:06.000Z".into(),time_zone:"UTC".into(),lat_micro:0,lng_micro:0,place_name:String::new()};
            let baseline=serde_json::from_value(serde_json::json!({"mutationId":MUTATION,"name":"Fictional","localDate":"2001-02-03",
                "localTime":"04:05:06","timeUnknown":false,"utcIso":"2001-02-03T04:05:06.000Z","timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]})).unwrap();
            let save=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(chart.clone()),id:None};
            assert_eq!(handle(&paths,&keys,&save,1).status,"ok");
            {let _guard=ARCHIVE_LOCK.lock().unwrap();let session=open_session(&paths,&keys).unwrap();
             session.connection.execute_batch(super::super::chart_archive_sync::SYNC_SCHEMA).unwrap();
             session.connection.execute("INSERT INTO chart_sync_create_links VALUES(?1,?2,?3,?4,'1')",params![LOCAL,PROFILE,OTHER,REMOTE]).unwrap();
             persist(&paths,&keys,&session.connection).unwrap();}
            Self{folder,paths,keys,chart,baseline}
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp=fs::canonicalize(std::env::temp_dir()).ok();let path=fs::canonicalize(&self.folder).ok();
            let ours=self.folder.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("vs-delete-sync-"));
            if ours && temp.is_some() && path.as_ref().and_then(|p|p.parent())==temp.as_deref()
                && fs::symlink_metadata(&self.folder).is_ok_and(|m|!m.file_type().is_symlink()) {let _=fs::remove_dir_all(&self.folder);}
        }
    }
    struct Server{calls:RefCell<Vec<String>>,mode:Cell<u8>}
    impl SessionTransport for Server {
        fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<SessionResponse,()> {
            Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read chart_sync:charts:manage","profileRef":"{PROFILE}"}}"#).into_bytes()})
        }
    }
    impl LifecycleTransport for Server {
        fn post_lifecycle(&self,endpoint:&str,_:&str,body:&str,_:Duration,_:usize)->Result<LifecycleResponse,()> {
            assert_eq!(endpoint,LIFECYCLE_ENDPOINT);self.calls.borrow_mut().push(body.to_owned());
            let parsed:serde_json::Value=serde_json::from_str(body).unwrap();
            let content_type="application/json".to_owned();
            if parsed["operation"]=="prepareDelete" {
                if self.mode.get()==3 {return Ok(LifecycleResponse{status:409,content_type,body:br#"{"error":"conflict"}"#.to_vec()});}
                if self.mode.get()==5 {return Ok(LifecycleResponse{status:404,content_type,body:br#"{"error":"not_found"}"#.to_vec()});}
                if self.mode.get()==4 {return Ok(LifecycleResponse{status:200,content_type,body:format!(r#"{{"contractVersion":1,"syncId":"{REMOTE}","chartToken":"{}"}}"#,"a".repeat(64)).into_bytes()});}
                return Ok(LifecycleResponse{status:200,content_type,body:format!(r#"{{"contractVersion":1,"syncId":"{REMOTE}","chartToken":"{}","accountSyncId":null}}"#,"a".repeat(64)).into_bytes()});
            }
            assert_eq!(parsed["operation"],"deleteChecked");
            match self.mode.get() {
                0=>Err(()),
                1=>Ok(LifecycleResponse{status:409,content_type,body:br#"{"error":"conflict"}"#.to_vec()}),
                _=>Ok(LifecycleResponse{status:200,content_type,body:format!(r#"{{"contractVersion":1,"status":"replayed","syncId":"{REMOTE}","revision":"2"}}"#).into_bytes()}),
            }
        }
    }
    fn session(server:&Server,now:Instant)->crate::android_connected_session::VerifiedSession {
        android_connected_session::verify(server,UnverifiedGrant::synthetic(TokenScope::ReadAndChartManage,now+Duration::from_secs(60)),||now).ok().unwrap()
    }
    #[test]
    fn lost_response_retries_same_mutation_and_deletes_local_only_after_ack() {
        let f=Fixture::new();let server=Server{calls:RefCell::new(vec![]),mode:Cell::new(0)};let now=Instant::now();let session=session(&server,now);
        assert_eq!(delete_for_session(&f.paths,&f.keys,&session,&server,&f.chart,&f.baseline,||now),Err("sync_unconfirmed"));
        assert!(context(&f.paths,&f.keys,PROFILE,&f.chart).unwrap().1.is_some());
        assert_eq!(cancel_conflict(&f.paths,&f.keys,PROFILE,LOCAL),Err("sync_unconfirmed"));
        server.mode.set(2);
        assert_eq!(retry_for_session(&f.paths,&f.keys,&session,&server,LOCAL,||now),Ok(()));
        let calls=server.calls.borrow();assert_eq!(calls.len(),3);assert_eq!(calls[1],calls[2]);
        let list=ArchiveRequestV1{protocol_version:1,operation:"list".into(),chart:None,id:None};
        assert!(handle(&f.paths,&f.keys,&list,2).charts.unwrap().is_empty());
    }
    #[test]
    fn confirmed_conflict_preserves_local_chart_until_explicit_profile_bound_cancellation() {
        let f=Fixture::new();let server=Server{calls:RefCell::new(vec![]),mode:Cell::new(1)};let now=Instant::now();let session=session(&server,now);
        assert_eq!(delete_for_session(&f.paths,&f.keys,&session,&server,&f.chart,&f.baseline,||now),Err("sync_conflict"));
        assert_eq!(context(&f.paths,&f.keys,PROFILE,&f.chart).unwrap().1.unwrap().state,"conflict");
        assert_eq!(cancel_conflict(&f.paths,&f.keys,OTHER,LOCAL),Err("sync_conflict"));
        assert_eq!(keep_conflict_for_session(&f.paths,&f.keys,&session,LOCAL,now),Ok(()));
        assert!(matches!(context(&f.paths,&f.keys,PROFILE,&f.chart),Err("not_linked")));
        let list=ArchiveRequestV1{protocol_version:1,operation:"list".into(),chart:None,id:None};
        assert_eq!(handle(&f.paths,&f.keys,&list,2).charts.unwrap().len(),1);
    }
    #[test]
    fn stale_or_malformed_preparation_never_queues_or_deletes() {
        for mode in [3,4,5] {
            let f=Fixture::new();let server=Server{calls:RefCell::new(vec![]),mode:Cell::new(mode)};let now=Instant::now();let session=session(&server,now);
            assert!(delete_for_session(&f.paths,&f.keys,&session,&server,&f.chart,&f.baseline,||now).is_err());
            assert_eq!(server.calls.borrow().len(),1);
            assert!(context(&f.paths,&f.keys,PROFILE,&f.chart).unwrap().1.is_none());
        }
    }
    #[test]
    fn failed_local_ack_keeps_exact_pending_operation_on_disk() {
        let f=Fixture::new();
        let pending=Pending{remote:REMOTE.into(),mutation:MUTATION.into(),token:"a".repeat(64),account:None,state:"pending".into()};
        queue(&f.paths,&f.keys,PROFILE,&f.chart,&pending).unwrap();
        let before=fs::read(&f.paths.sealed).unwrap();fs::create_dir(&f.paths.staging).unwrap();
        assert_eq!(finish(&f.paths,&f.keys,PROFILE,LOCAL,&pending,false),Err("archive_unavailable"));
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),before);
        fs::remove_dir(&f.paths.staging).unwrap();
        assert!(context(&f.paths,&f.keys,PROFILE,&f.chart).unwrap().1.is_some());
    }
    #[test]
    fn keep_after_preflight_rejection_detaches_owned_chart_atomically() {
        let f=Fixture::new();let server=Server{calls:RefCell::new(vec![]),mode:Cell::new(3)};let now=Instant::now();let session=session(&server,now);
        {let _guard=ARCHIVE_LOCK.lock().unwrap();let archive=open_session(&f.paths,&f.keys).unwrap();
         archive.connection.execute_batch(DELETE_SCHEMA).unwrap();
         archive.connection.execute_batch(super::super::chart_archive_update::UPDATE_SCHEMA).unwrap();
         archive.connection.execute_batch(OWNED_SCHEMA).unwrap();
         archive.connection.execute("INSERT INTO chart_account_ownership VALUES(?1,?2)",params![LOCAL,PROFILE]).unwrap();
         persist(&f.paths,&f.keys,&archive.connection).unwrap();}
        assert_eq!(delete_for_session(&f.paths,&f.keys,&session,&server,&f.chart,&f.baseline,||now),Err("sync_conflict"));
        assert_eq!(cancel_conflict(&f.paths,&f.keys,OTHER,LOCAL),Err("sync_conflict"));
        let before=fs::read(&f.paths.sealed).unwrap();fs::create_dir(&f.paths.staging).unwrap();
        assert_eq!(keep_conflict_for_session(&f.paths,&f.keys,&session,LOCAL,now),Err("sync_unconfirmed"));
        assert_eq!(fs::read(&f.paths.sealed).unwrap(),before);
        fs::remove_dir(&f.paths.staging).unwrap();
        assert_eq!(keep_conflict_for_session(&f.paths,&f.keys,&session,LOCAL,now),Ok(()));
        assert!(matches!(context(&f.paths,&f.keys,PROFILE,&f.chart),Err("not_linked")));
        let list=ArchiveRequestV1{protocol_version:1,operation:"list".into(),chart:None,id:None};
        let result=handle(&f.paths,&f.keys,&list,2);assert_eq!(result.charts.unwrap().len(),1);
        assert_eq!(server.calls.borrow().len(),1);
    }
    #[test]
    fn keep_refuses_to_detach_a_chart_with_pending_update() {
        let f=Fixture::new();
        {let _guard=ARCHIVE_LOCK.lock().unwrap();let archive=open_session(&f.paths,&f.keys).unwrap();
         archive.connection.execute_batch(DELETE_SCHEMA).unwrap();
         archive.connection.execute_batch(super::super::chart_archive_update::UPDATE_SCHEMA).unwrap();
         archive.connection.execute("INSERT INTO chart_sync_update_outbox VALUES(?1,?2,?3,?4,'{}','{}',NULL,'pending')",params![LOCAL,PROFILE,REMOTE,MUTATION]).unwrap();
         persist(&f.paths,&f.keys,&archive.connection).unwrap();}
        assert_eq!(cancel_conflict(&f.paths,&f.keys,PROFILE,LOCAL),Err("sync_conflict"));
        let _guard=ARCHIVE_LOCK.lock().unwrap();let archive=open_session(&f.paths,&f.keys).unwrap();
        let count:i64=archive.connection.query_row("SELECT COUNT(*) FROM chart_sync_create_links WHERE chart_id=?1",[LOCAL],|r|r.get(0)).unwrap();
        assert_eq!(count,1);
    }
}
