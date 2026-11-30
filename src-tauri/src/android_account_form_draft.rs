//! Profile-bound encrypted form draft. This isolated component is not yet
//! exposed to the WebView or used to activate automatic account imports.
use crate::android_connected_session::{profile_id,VerifiedSession};
use crate::archive_keys::{new_key,Key,KeyStore};
use crate::archive_vault;
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::fs::{self,File,OpenOptions};
use std::io::{Read,Write};
use std::path::{Path,PathBuf};
use std::sync::Mutex;
use std::time::Instant;
use zeroize::Zeroizing;

const MAX_FILE:u64=32*1024;
const MAX_REVISION:u64=9_007_199_254_740_991;
static LOCK:Mutex<()>=Mutex::new(());

#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Place {
    id:i64,name:String,latitude:f64,longitude:f64,country:String,country_name:String,
    region:String,zone:String,population:u64,
}
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct FormDraft {
    source_chart_id:String,name:String,utc:String,time_zone:String,occurrence:String,
    latitude:String,longitude:String,place_query:String,place:Option<Place>,
}
#[derive(Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Envelope {version:u8,profile_ref:String,revision:u64,draft:Option<FormDraft>}
#[derive(Debug,Serialize,PartialEq)]
#[serde(rename_all="camelCase")]
pub(crate) struct DraftState {revision:u64,draft:Option<FormDraft>}
#[derive(Debug,PartialEq,Eq)]
pub(crate) enum DraftError {Authorization,Locked,Corrupt,Unavailable,Conflict,Invalid}

pub(crate) struct DraftStore {directory:PathBuf}
fn text(value:&str,max:usize)->bool {
    value.chars().count()<=max && !value.chars().any(|c|c.is_control() || matches!(c,'\u{200B}'..='\u{200F}'|'\u{202A}'..='\u{202E}'|'\u{2066}'..='\u{2069}'|'\u{FEFF}'))
}
fn valid(d:&FormDraft)->bool {
    profile_id(&d.source_chart_id) && text(&d.name,80) && text(&d.utc,64) && text(&d.time_zone,120)
        && matches!(d.occurrence.as_str(),""|"earlier"|"later") && text(&d.latitude,64) && text(&d.longitude,64)
        && text(&d.place_query,160) && d.place.as_ref().is_none_or(|p|
            p.id>=0 && p.latitude.is_finite() && p.latitude.abs()<=90.0 && p.longitude.is_finite() && p.longitude.abs()<=180.0
            && p.population<=MAX_REVISION && text(&p.name,160) && text(&p.country,16) && text(&p.country_name,160)
            && text(&p.region,160) && text(&p.zone,120))
}
fn key(keys:&dyn KeyStore)->Result<Key,DraftError> {keys.load().map_err(|_|DraftError::Locked)?.ok_or(DraftError::Locked)}
fn require(session:&VerifiedSession,now:Instant)->Result<(),DraftError> {
    if session.remaining_seconds(now)==0 {Err(DraftError::Authorization)} else {Ok(())}
}
impl DraftStore {
    pub(crate) fn in_native_directory(directory:&Path)->Self {Self{directory:directory.to_owned()}}
    fn path(&self,profile:&str)->PathBuf {
        let mut name=String::from("form-draft-");
        for byte in Sha256::digest(profile.as_bytes()) {use std::fmt::Write as _;let _=write!(name,"{byte:02x}");}
        name.push_str(".vsdraft");self.directory.join(name)
    }
    /// Never replace a missing key when any old encrypted draft may exist.
    pub(crate) fn provision_key(&self,keys:&dyn KeyStore)->Result<(),DraftError> {
        let _guard=LOCK.lock().map_err(|_|DraftError::Unavailable)?;
        if keys.load().map_err(|_|DraftError::Locked)?.is_some() {return Ok(());}
        match fs::read_dir(&self.directory) {
            Ok(mut entries)=>{if entries.next().is_some() {return Err(DraftError::Locked);}},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},Err(_)=>return Err(DraftError::Unavailable),
        }
        let fresh=new_key().map_err(|_|DraftError::Locked)?;keys.store(&fresh).map_err(|_|DraftError::Locked)?;
        if *fresh!=*key(keys)? {return Err(DraftError::Locked);} Ok(())
    }
    fn read_locked(&self,profile:&str,keys:&dyn KeyStore)->Result<DraftState,DraftError> {
        let path=self.path(profile);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(DraftState{revision:0,draft:None}),
            Err(_)=>return Err(DraftError::Unavailable),
            Ok(m) if !m.file_type().is_file() || m.len()>MAX_FILE=>return Err(DraftError::Corrupt),
            Ok(_)=>{},
        }
        let mut sealed=Vec::new();File::open(path).map_err(|_|DraftError::Unavailable)?.take(MAX_FILE+1).read_to_end(&mut sealed).map_err(|_|DraftError::Unavailable)?;
        if sealed.len() as u64>MAX_FILE {return Err(DraftError::Corrupt);}
        let plain=archive_vault::open(&key(keys)?,&sealed).map_err(|_|DraftError::Locked)?;
        let data:Envelope=serde_json::from_slice(&plain).map_err(|_|DraftError::Corrupt)?;
        if data.version!=1 || data.profile_ref!=profile || data.revision==0 || data.revision>MAX_REVISION || data.draft.as_ref().is_some_and(|d|!valid(d)) {return Err(DraftError::Corrupt);}
        Ok(DraftState{revision:data.revision,draft:data.draft})
    }
    pub(crate) fn read(&self,session:&VerifiedSession,keys:&dyn KeyStore,now:Instant)->Result<DraftState,DraftError> {
        require(session,now)?;let _guard=LOCK.lock().map_err(|_|DraftError::Unavailable)?;
        self.read_locked(session.profile_ref(),keys)
    }
    /// `None` writes a revisioned tombstone; a stale form cannot resurrect it.
    pub(crate) fn commit(&self,session:&VerifiedSession,keys:&dyn KeyStore,expected:u64,draft:Option<FormDraft>,now:impl Fn()->Instant)->Result<DraftState,DraftError> {
        require(session,now())?;
        if expected>=MAX_REVISION || draft.as_ref().is_some_and(|d|!valid(d)) {return Err(DraftError::Invalid);}
        let _guard=LOCK.lock().map_err(|_|DraftError::Unavailable)?;
        if self.read_locked(session.profile_ref(),keys)?.revision!=expected {return Err(DraftError::Conflict);}
        let revision=expected+1;
        let plain=Zeroizing::new(serde_json::to_vec(&Envelope{version:1,profile_ref:session.profile_ref().into(),revision,draft:draft.clone()}).map_err(|_|DraftError::Invalid)?);
        let sealed=archive_vault::seal(&key(keys)?,&plain).map_err(|_|DraftError::Locked)?;
        if sealed.len() as u64>MAX_FILE {return Err(DraftError::Invalid);}
        fs::create_dir_all(&self.directory).map_err(|_|DraftError::Unavailable)?;
        let mut random=[0u8;16];getrandom::fill(&mut random).map_err(|_|DraftError::Unavailable)?;
        let mut name=String::from("form-draft-staging-");for byte in random {use std::fmt::Write as _;let _=write!(name,"{byte:02x}");}
        let staging=self.directory.join(name);
        let result=(|| {
            let mut file=OpenOptions::new().write(true).create_new(true).open(&staging).map_err(|_|DraftError::Unavailable)?;
            file.write_all(&sealed).map_err(|_|DraftError::Unavailable)?;file.sync_all().map_err(|_|DraftError::Unavailable)?;drop(file);
            let mut saved=Vec::new();File::open(&staging).map_err(|_|DraftError::Unavailable)?.take(MAX_FILE+1).read_to_end(&mut saved).map_err(|_|DraftError::Unavailable)?;
            let reopened=archive_vault::open(&key(keys)?,&saved).map_err(|_|DraftError::Locked)?;
            if reopened.as_slice()!=plain.as_slice() {return Err(DraftError::Corrupt);}
            require(session,now())?;fs::rename(&staging,self.path(session.profile_ref())).map_err(|_|DraftError::Unavailable)?;
            Ok(DraftState{revision,draft})
        })();
        if result.is_err() {let _=fs::remove_file(staging);} result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_connected_session::{self,SessionResponse,SessionTransport};
    use crate::android_token_exchange::{TokenScope,UnverifiedGrant};
    use crate::archive_keys::fake::FakeKeyStore;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU64,Ordering};
    use std::time::{Duration,SystemTime,UNIX_EPOCH};
    const A:&str="aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const B:&str="bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    const SOURCE:&str="11111111-1111-4111-8111-111111111111";
    struct Server(&'static str);
    impl SessionTransport for Server {
        fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<SessionResponse,()> {
            Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"{}"}}"#,self.0).into_bytes()})
        }
    }
    fn session(profile:&'static str,now:Instant)->VerifiedSession {
        android_connected_session::verify(&Server(profile),UnverifiedGrant::synthetic(TokenScope::Read,now+Duration::from_secs(60)),||now).ok().unwrap()
    }
    fn form(name:&str)->FormDraft {
        FormDraft{source_chart_id:SOURCE.into(),name:name.into(),utc:"2001-02-".into(),time_zone:"Europe/Rome".into(),
            occurrence:String::new(),latitude:"44.".into(),longitude:String::new(),place_query:"Luogo fittizio".into(),place:None}
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new()->Self {
            static NEXT:AtomicU64=AtomicU64::new(0);
            let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path=std::env::temp_dir().join(format!("vs-account-form-{}-{stamp}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp=fs::canonicalize(std::env::temp_dir()).ok();let path=fs::canonicalize(&self.0).ok();
            let named=self.0.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.starts_with("vs-account-form-"));
            let safe=path.as_ref().and_then(|p|p.parent())==temp.as_deref() && temp.is_some();
            if named && safe && fs::symlink_metadata(&self.0).is_ok_and(|m|!m.file_type().is_symlink()) {let _=fs::remove_dir_all(&self.0);}
        }
    }
    #[test]
    fn drafts_are_encrypted_profile_bound_and_revisioned() {
        let fixture=Fixture::new();let store=DraftStore::in_native_directory(&fixture.0);let keys=FakeKeyStore::empty();store.provision_key(&keys).unwrap();
        let now=Instant::now();let a=session(A,now);let b=session(B,now);let private=form("Nome fittizio riservato");
        assert_eq!(store.read(&a,&keys,now).unwrap(),DraftState{revision:0,draft:None});
        assert_eq!(store.commit(&a,&keys,0,Some(private.clone()),||now).unwrap(),DraftState{revision:1,draft:Some(private.clone())});
        assert_eq!(store.read(&b,&keys,now).unwrap(),DraftState{revision:0,draft:None});
        assert!(matches!(store.commit(&a,&keys,0,Some(form("Vecchia")),||now),Err(DraftError::Conflict)));
        assert_eq!(store.commit(&b,&keys,0,Some(form("Secondo")),||now).unwrap().revision,1);
        let cipher=fs::read(store.path(A)).unwrap();assert!(!cipher.windows(private.name.len()).any(|part|part==private.name.as_bytes()));
        assert_eq!(store.commit(&a,&keys,1,None,||now).unwrap(),DraftState{revision:2,draft:None});
        assert!(matches!(store.commit(&a,&keys,1,Some(private),||now),Err(DraftError::Conflict)));
        assert_eq!(store.read(&b,&keys,now).unwrap().draft.unwrap().name,"Secondo");
    }
    #[test]
    fn expiry_tampering_and_missing_keys_never_replace_a_draft() {
        let fixture=Fixture::new();let store=DraftStore::in_native_directory(&fixture.0);let keys=FakeKeyStore::empty();store.provision_key(&keys).unwrap();
        let now=Instant::now();let a=session(A,now);let saved=form("Prima");store.commit(&a,&keys,0,Some(saved.clone()),||now).unwrap();
        let checks=Cell::new(0);let clock=|| {checks.set(checks.get()+1);if checks.get()>1 {now+Duration::from_secs(61)} else {now}};
        assert!(matches!(store.commit(&a,&keys,1,Some(form("Dopo")),clock),Err(DraftError::Authorization)));
        assert_eq!(store.read(&a,&keys,now).unwrap().draft,Some(saved));
        let missing=FakeKeyStore::empty();assert_eq!(store.provision_key(&missing),Err(DraftError::Locked));
        let mut bytes=fs::read(store.path(A)).unwrap();let last=bytes.len()-1;bytes[last]^=1;fs::write(store.path(A),bytes).unwrap();
        assert_eq!(store.read(&a,&keys,now),Err(DraftError::Locked));
        assert_eq!(store.commit(&a,&keys,1,None,||now),Err(DraftError::Locked));
    }
    #[test]
    fn invalid_or_unbounded_form_data_is_rejected_before_writing() {
        let fixture=Fixture::new();let store=DraftStore::in_native_directory(&fixture.0);let keys=FakeKeyStore::empty();store.provision_key(&keys).unwrap();
        let now=Instant::now();let a=session(A,now);let mut invalid=form("ok");invalid.place_query="x".repeat(161);
        assert_eq!(store.commit(&a,&keys,0,Some(invalid),||now),Err(DraftError::Invalid));
        assert_eq!(store.read(&a,&keys,now).unwrap(),DraftState{revision:0,draft:None});
        assert_eq!(store.read(&a,&keys,now+Duration::from_secs(61)),Err(DraftError::Authorization));
    }
    #[test]
    fn copying_a_ciphertext_between_profiles_is_rejected() {
        let fixture=Fixture::new();let store=DraftStore::in_native_directory(&fixture.0);let keys=FakeKeyStore::empty();store.provision_key(&keys).unwrap();
        let now=Instant::now();let a=session(A,now);let b=session(B,now);
        store.commit(&a,&keys,0,Some(form("Privato")),||now).unwrap();
        fs::copy(store.path(A),store.path(B)).unwrap();
        assert_eq!(store.read(&b,&keys,now),Err(DraftError::Corrupt));
        assert_eq!(store.commit(&b,&keys,0,None,||now),Err(DraftError::Corrupt));
        assert_eq!(store.read(&a,&keys,now).unwrap().draft.unwrap().name,"Privato");
    }
}
