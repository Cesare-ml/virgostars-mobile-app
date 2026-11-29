//! Encrypted, single-profile refresh credential store candidate. The caller
//! supplies a dedicated OS-wrapped key and serializes login/refresh/logout.
//! No IPC, automatic provisioning or production activation is registered.
use crate::android_refresh_cycle::{Credential, CredentialStore};
use crate::archive_keys::KeyStore;
use crate::archive_vault;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_SEALED: u64 = 512;
pub(crate) struct EncryptedRefreshStore<'a> { directory:PathBuf, keys:&'a dyn KeyStore }
impl<'a> EncryptedRefreshStore<'a> {
    pub(crate) fn new(directory:&Path, keys:&'a dyn KeyStore)->Self { Self{directory:directory.to_owned(),keys} }
    fn path(&self)->PathBuf { self.directory.join("refresh-credential.v1") }
}
impl CredentialStore for EncryptedRefreshStore<'_> {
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
}
