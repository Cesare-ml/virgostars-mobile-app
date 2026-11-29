//! Encrypted, single-profile refresh credential store candidate. The caller
//! supplies a dedicated OS-wrapped key and serializes login/refresh/logout.
//! No IPC, automatic provisioning or production activation is registered.
use crate::android_refresh_cycle::{Credential, CredentialStore};
use crate::archive_keys::{new_key, KeyStore};
use crate::archive_vault;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_SEALED: u64 = 512;
static PROVISION_LOCK: Mutex<()> = Mutex::new(());
pub(crate) struct EncryptedRefreshStore<'a> { directory:PathBuf, keys:&'a dyn KeyStore }
impl<'a> EncryptedRefreshStore<'a> {
    pub(crate) fn new(directory:&Path, keys:&'a dyn KeyStore)->Self { Self{directory:directory.to_owned(),keys} }
    fn path(&self)->PathBuf { self.directory.join("refresh-credential.v1") }
    /// Only a dedicated, empty directory can receive a new key. Never replace
    /// a lost key while ciphertext or an interrupted write is present.
    pub(crate) fn provision_key(&self)->Result<(),()> {
        let _guard=PROVISION_LOCK.lock().map_err(|_|())?;
        if self.keys.load().map_err(|_|())?.is_some() { return Ok(()); }
        match fs::read_dir(&self.directory) {
            Ok(mut entries)=>if entries.next().is_some(){return Err(());},
            Err(error) if error.kind()==std::io::ErrorKind::NotFound=>(),
            Err(_)=>return Err(()),
        }
        let fresh=new_key().map_err(|_|())?;
        self.keys.store(&fresh).map_err(|_|())?;
        let loaded=self.keys.load().map_err(|_|())?.ok_or(())?;
        if *fresh != *loaded { return Err(()); }
        Ok(())
    }
}
impl CredentialStore for EncryptedRefreshStore<'_> {
    fn can_store(&self)->Result<(),()> { self.keys.load().map_err(|_|())?.ok_or(())?; Ok(()) }
    fn delete(&self)->Result<(),()> {
        // Authenticate first: never erase an unreadable credential implicitly.
        if self.load()?.is_some() { fs::remove_file(self.path()).map_err(|_|())?; }
        Ok(())
    }
    fn load(&self)->Result<Option<Credential>,()> {
        let path=self.path();
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
            Err(_)=>return Err(()),
            Ok(meta) if !meta.is_file() || meta.len()>MAX_SEALED=>return Err(()),
            Ok(_)=>(),
        }
        let key=self.keys.load().map_err(|_|())?.ok_or(())?;
        let mut data=Vec::new();
        File::open(path).map_err(|_|())?.take(MAX_SEALED+1).read_to_end(&mut data).map_err(|_|())?;
        if data.len() as u64>MAX_SEALED {return Err(());}
        let plain=archive_vault::open(&key,&data).map_err(|_|())?;
        Credential::decode(&plain).map(Some)
    }
    fn store(&self,value:&Credential)->Result<(),()> {
        // Never replace an existing file that cannot be authenticated and decoded.
        let _prior=self.load()?;
        let key=self.keys.load().map_err(|_|())?.ok_or(())?;
        let plain=value.encode();
        let sealed=archive_vault::seal(&key,&plain).map_err(|_|())?;
        if sealed.len() as u64>MAX_SEALED {return Err(());}
        fs::create_dir_all(&self.directory).map_err(|_|())?;
        let mut nonce=[0u8;16];getrandom::fill(&mut nonce).map_err(|_|())?;
        let mut name=String::from("refresh-staging-");
        for byte in nonce { use std::fmt::Write as _;let _=write!(name,"{byte:02x}"); }
        let staging=self.directory.join(name);
        let mut file=OpenOptions::new().write(true).create_new(true).open(&staging).map_err(|_|())?;
        let result=(|| {
            file.write_all(&sealed).map_err(|_|())?;file.sync_all().map_err(|_|())?;drop(file);
            let mut readback=Vec::new();
            File::open(&staging).map_err(|_|())?.take(MAX_SEALED+1).read_to_end(&mut readback).map_err(|_|())?;
            if readback.len() as u64>MAX_SEALED {return Err(());}
            let opened=archive_vault::open(&key,&readback).map_err(|_|())?;
            if opened.as_slice()!=plain.as_slice() {return Err(());}
            fs::rename(&staging,self.path()).map_err(|_|())
        })();
        if result.is_err() {let _=fs::remove_file(&staging);}
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive_keys::{fake::FakeKeyStore,new_key};
    use std::sync::atomic::{AtomicU64,Ordering};
    use std::time::{SystemTime,UNIX_EPOCH};
    const PROFILE:&str="aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    struct Fixture(PathBuf);
    impl Fixture {
        fn new()->Self {
            static NEXT:AtomicU64=AtomicU64::new(0);
            let id=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path=std::env::temp_dir().join(format!("vs-refresh-{}-{id}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Ok(entries)=fs::read_dir(&self.0) {for entry in entries.flatten() {if entry.file_type().is_ok_and(|kind|kind.is_file()) {let _=fs::remove_file(entry.path());}}}
            let _=fs::remove_dir(&self.0);
        }
    }
    #[test]
    fn provisioning_refuses_to_replace_a_lost_key_or_interrupted_write() {
        let fixture=Fixture::new();let keys=FakeKeyStore::empty();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys);
        store.provision_key().unwrap();
        let saved=keys.load().unwrap().unwrap();
        store.store(&Credential::ready(PROFILE,"a".repeat(43)).unwrap()).unwrap();
        let ciphertext=fs::read(store.path()).unwrap();
        keys.key.borrow_mut().take();
        assert!(store.provision_key().is_err());
        assert!(keys.load().unwrap().is_none());
        assert_eq!(fs::read(store.path()).unwrap(),ciphertext);
        *keys.key.borrow_mut()=Some(*saved);
        assert!(store.load().unwrap().is_some());
        let other=Fixture::new();let other_keys=FakeKeyStore::empty();
        let other_store=EncryptedRefreshStore::new(&other.0,&other_keys);
        fs::write(other.0.join("refresh-staging-interrupted"),b"partial").unwrap();
        assert!(other_store.provision_key().is_err());
        assert!(other_keys.load().unwrap().is_none());
    }
    #[test]
    fn credential_is_encrypted_and_a_missing_key_never_replaces_it() {
        let fixture=Fixture::new();let keys=FakeKeyStore::empty();keys.store(&new_key().unwrap()).unwrap();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys);
        let token="a".repeat(43);let credential=Credential::ready(PROFILE,token.clone()).unwrap();
        store.store(&credential).unwrap();
        let before=fs::read(store.path()).unwrap();
        assert!(!before.windows(token.len()).any(|w|w==token.as_bytes()));
        assert!(!before.windows(PROFILE.len()).any(|w|w==PROFILE.as_bytes()));
        assert_eq!(store.load().unwrap().unwrap().token(),token);
        let saved=keys.key.borrow_mut().take().unwrap();
        assert!(store.load().is_err());assert!(store.store(&credential).is_err());
        assert_eq!(fs::read(store.path()).unwrap(),before);
        *keys.key.borrow_mut()=Some(saved);
        assert_eq!(store.load().unwrap().unwrap().profile(),PROFILE);
    }
    #[test]
    fn corrupt_existing_credential_is_not_overwritten() {
        let fixture=Fixture::new();let keys=FakeKeyStore::empty();keys.store(&new_key().unwrap()).unwrap();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys);
        let credential=Credential::ready(PROFILE,"a".repeat(43)).unwrap();
        store.store(&credential).unwrap();
        let mut bad=fs::read(store.path()).unwrap();let end=bad.len()-1;bad[end]^=1;
        fs::write(store.path(),&bad).unwrap();
        assert!(store.load().is_err());assert!(store.store(&credential).is_err());
        assert_eq!(fs::read(store.path()).unwrap(),bad);
    }
    #[test]
    fn uncertain_rotation_remains_in_flight_after_reopening_the_encrypted_file() {
        use crate::android_connected_session::VerifiedSession;
        use crate::android_refresh_cycle::{refresh_once,RefreshError,RefreshTransport,TransportFailure};
        use std::cell::Cell;
        use std::time::Instant;
        struct Lost { calls:Cell<usize> }
        impl RefreshTransport for Lost {
            fn refresh_and_verify(&self,_:&str)->Result<(VerifiedSession,Credential),TransportFailure> {
                self.calls.set(self.calls.get()+1);Err(TransportFailure::Uncertain)
            }
        }
        let fixture=Fixture::new();let keys=FakeKeyStore::empty();keys.store(&new_key().unwrap()).unwrap();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys);
        store.store(&Credential::ready(PROFILE,"a".repeat(43)).unwrap()).unwrap();
        let remote=Lost{calls:Cell::new(0)};let now=Instant::now();
        assert!(matches!(refresh_once(&store,&remote,||now),Err(RefreshError::Uncertain)));
        let reopened=EncryptedRefreshStore::new(&fixture.0,&keys);
        assert!(reopened.load().unwrap().unwrap().in_flight());
        assert!(matches!(refresh_once(&reopened,&remote,||now),Err(RefreshError::Uncertain)));
        assert_eq!(remote.calls.get(),1);
    }
    #[test]
    fn disconnect_persists_intent_and_retries_after_a_lost_reply() {
        use crate::android_refresh_cycle::{disconnect,refresh_once,RefreshError,RefreshTransport,RevokeTransport,TransportFailure};
        use crate::android_connected_session::VerifiedSession;
        use std::cell::Cell;
        use std::time::Instant;
        struct Server { fail:Cell<bool>, calls:Cell<usize> }
        impl RevokeTransport for Server {
            fn revoke(&self,token:&str)->Result<(),()> {
                assert_eq!(token,"a".repeat(43));self.calls.set(self.calls.get()+1);
                if self.fail.get() {Err(())} else {Ok(())}
            }
        }
        impl RefreshTransport for Server {
            fn refresh_and_verify(&self,_:&str)->Result<(VerifiedSession,Credential),TransportFailure> {panic!("revocation must block refresh")}
        }
        let fixture=Fixture::new();let keys=FakeKeyStore::empty();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys);
        store.provision_key().unwrap();
        store.store(&Credential::ready(PROFILE,"a".repeat(43)).unwrap()).unwrap();
        let server=Server{fail:Cell::new(true),calls:Cell::new(0)};
        assert!(matches!(disconnect(&store,&server),Err(RefreshError::Uncertain)));
        let reopened=EncryptedRefreshStore::new(&fixture.0,&keys);
        assert!(reopened.load().unwrap().unwrap().revoke_pending());
        assert!(matches!(refresh_once(&reopened,&server,Instant::now),Err(RefreshError::Uncertain)));
        server.fail.set(false);
        disconnect(&reopened,&server).unwrap();
        assert!(reopened.load().unwrap().is_none());
        assert_eq!(server.calls.get(),2);
        disconnect(&reopened,&server).unwrap();
        assert_eq!(server.calls.get(),2);
    }
    #[test]
    fn persistent_login_rotation_and_disconnect_use_one_encrypted_store() {
        use crate::android_refresh_cycle::{connect_once,disconnect,refresh_once};
        use crate::android_refresh_transport::{NetworkRefresh,NetworkRevoke};
        use crate::android_token_exchange::{TokenResponse,TokenTransport};
        use crate::android_connected_session::{SessionResponse,SessionTransport};
        use crate::android_login_attempt::AndroidLoginAttempt;
        use std::cell::Cell;
        use std::collections::HashMap;
        use std::time::{Duration,Instant};
        use url::form_urlencoded;
        struct Server { calls:Cell<usize> }
        impl TokenTransport for Server {
            fn post_form(&self,_:&str,body:&str,_:Duration,_:usize)->Result<TokenResponse,()> {
                self.calls.set(self.calls.get()+1);
                let fields:HashMap<_,_>=form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                assert_eq!(fields["client_id"],"virgostars-android");
                let kind=&fields["grant_type"];
                let response=if kind=="revoke" {
                    assert_eq!(fields["refresh_token"],"b".repeat(43));
                    r#"{"status":"revoked"}"#.to_owned()
                } else {
                    let token=if kind=="authorization_code" {
                        assert_eq!(fields["persistent"],"true");"a"
                    } else {
                        assert_eq!(kind,"refresh_token");assert_eq!(fields["refresh_token"],"a".repeat(43));"b"
                    };
                    let bearer=format!("{}.{}.{}","a".repeat(45),"b".repeat(45),"c".repeat(45));
                    format!(r#"{{"token_type":"Bearer","access_token":"{bearer}","expires_in":300,"scope":"chart_sync:read","refresh_token":"{}"}}"#,token.repeat(43))
                };
                Ok(TokenResponse{status:200,content_type:"application/json".into(),body:response.into_bytes()})
            }
        }
        impl SessionTransport for Server {
            fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<SessionResponse,()> {
                Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                    r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"{PROFILE}"}}"#).into_bytes()})
            }
        }
        let now=Instant::now();let server=Server{calls:Cell::new(0)};
        let mut attempt=AndroidLoginAttempt::new("https://example.test/consent","https://example.test/callback",now).unwrap();
        let url=attempt.take_browser_url(now).unwrap();
        let params:HashMap<_,_>=form_urlencoded::parse(url.split_once('#').unwrap().1.as_bytes()).into_owned().collect();
        let callback=format!("https://example.test/callback?code={}&state={}","c".repeat(43),params["state"]);
        let decision=attempt.accept(&callback,now).unwrap_or_else(|_| panic!("callback rejected"));
        let fixture=Fixture::new();let keys=FakeKeyStore::empty();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys);store.provision_key().unwrap();
        assert_eq!(connect_once(&store,&server,decision,||now).unwrap().profile_ref(),PROFILE);
        assert_eq!(store.load().unwrap().unwrap().token(),"a".repeat(43));
        let reopened=EncryptedRefreshStore::new(&fixture.0,&keys);
        let refresh=NetworkRefresh{transport:&server,now:||now};
        assert_eq!(refresh_once(&reopened,&refresh,||now).unwrap().profile_ref(),PROFILE);
        assert_eq!(reopened.load().unwrap().unwrap().token(),"b".repeat(43));
        disconnect(&reopened,&NetworkRevoke{transport:&server}).unwrap();
        assert!(reopened.load().unwrap().is_none());assert_eq!(server.calls.get(),3);
    }
}
