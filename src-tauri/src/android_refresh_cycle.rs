//! Android refresh-rotation candidate, adapted from VirgoStars Desktop
//! `refresh_cycle.rs` and `refresh_credential_store.rs` (CPAL-1.0).
//! No IPC, real transport or platform credential store is registered here.
use crate::android_connected_session::{profile_id, VerifiedSession};
use crate::android_connected_session::{self, SessionTransport};
use crate::android_login_attempt::LoginDecision;
use crate::android_token_exchange::{self, TokenTransport};
use crate::android_refresh_transport::NetworkRevoke;
use std::sync::Mutex;
use std::time::Instant;
use zeroize::Zeroizing;

static REFRESH_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CredentialState { Ready, InFlight, RevokePending }

pub(crate) struct Credential {
    profile: String,
    token: Zeroizing<String>,
    state: CredentialState,
}
impl Credential {
    pub(crate) fn ready(profile: &str, token: String) -> Result<Self, ()> {
        let token = Zeroizing::new(token);
        if !profile_id(profile) || token.len()!=43 ||
            !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') { return Err(()); }
        Ok(Self { profile:profile.to_owned(), token, state:CredentialState::Ready })
    }
    pub(crate) fn profile(&self) -> &str { &self.profile }
    pub(crate) fn token(&self) -> &str { &self.token }
    pub(crate) fn in_flight(&self) -> bool { self.state == CredentialState::InFlight }
    pub(crate) fn revoke_pending(&self) -> bool { self.state == CredentialState::RevokePending }
    pub(crate) fn mark_revoke_pending(&mut self) { self.state = CredentialState::RevokePending; }
    /// Before profile verification, retain the token solely for revocation.
    fn unverified_for_revocation(token:String)->Result<Self,()> {
        let mut credential=Self::ready("00000000-0000-0000-0000-000000000000",token)?;
        credential.mark_revoke_pending();
        Ok(credential)
    }
    pub(crate) fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut data=Zeroizing::new(Vec::with_capacity(81));
        data.push(1);
        data.push(match self.state { CredentialState::Ready=>1, CredentialState::InFlight=>2, CredentialState::RevokePending=>3 });
        data.extend_from_slice(self.profile.as_bytes());
        data.extend_from_slice(self.token.as_bytes());
        data
    }
    pub(crate) fn decode(data: &[u8]) -> Result<Self, ()> {
        if data.len()!=81 || data[0]!=1 { return Err(()); }
        let state=match data[1] { 1=>CredentialState::Ready, 2=>CredentialState::InFlight, 3=>CredentialState::RevokePending, _=>return Err(()) };
        let profile=std::str::from_utf8(&data[2..38]).map_err(|_| ())?;
        let token=std::str::from_utf8(&data[38..]).map_err(|_| ())?.to_owned();
        let mut credential=Self::ready(profile,token)?;
        credential.state=state;
        Ok(credential)
    }
}

/// Implementations must persist atomically and protect bytes with an OS-backed key.
pub(crate) trait CredentialStore {
    fn load(&self) -> Result<Option<Credential>, ()>;
    fn store(&self, value: &Credential) -> Result<(), ()>;
    fn can_store(&self) -> Result<(), ()> { Ok(()) }
    fn delete(&self) -> Result<(), ()> { Err(()) }
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RefreshError { NoCredential, Offline, Uncertain, Invalid, Storage }
pub(crate) enum TransportFailure { Invalid, Uncertain }
pub(crate) trait RefreshTransport {
    fn reachable(&self) -> bool { true }
    /// The returned session must already be revalidated against the server.
    fn refresh_and_verify(&self, token:&str) -> Result<(VerifiedSession, Credential), TransportFailure>;
}
pub(crate) trait RevokeTransport {
    /// This endpoint must be idempotent even if an earlier reply was lost.
    fn revoke(&self, token:&str) -> Result<(), ()>;
}

/// Persist the revocation intent before I/O. A lost response leaves a marker
/// that blocks refresh and can be retried against the idempotent endpoint.
pub(crate) fn disconnect<S:CredentialStore,T:RevokeTransport>(store:&S,transport:&T)->Result<(),RefreshError> {
    let _guard=REFRESH_LOCK.lock().map_err(|_|RefreshError::Storage)?;
    let Some(mut credential)=store.load().map_err(|_|RefreshError::Storage)? else { return Ok(()); };
    if !credential.revoke_pending() {
        credential.mark_revoke_pending();
        store.store(&credential).map_err(|_|RefreshError::Storage)?;
    }
    transport.revoke(credential.token()).map_err(|_|RefreshError::Uncertain)?;
    store.delete().map_err(|_|RefreshError::Storage)
}

/// First persistent exchange. The existing credential is never silently
/// replaced. A newly received secret is initially usable only for revocation;
/// it becomes a refresh credential after server verification. The caller must serialize account
/// selection and logout around this operation.
pub(crate) fn connect_once<S:CredentialStore,T:TokenTransport+SessionTransport>(
    store:&S, transport:&T, decision:LoginDecision, now:impl Fn()->Instant,
) -> Result<VerifiedSession,RefreshError> {
    let _guard=REFRESH_LOCK.lock().map_err(|_|RefreshError::Storage)?;
    if store.load().map_err(|_|RefreshError::Storage)?.is_some() { return Err(RefreshError::Storage); }
    store.can_store().map_err(|_|RefreshError::Storage)?;
    let (grant,token)=android_token_exchange::exchange_persistent(transport,decision,now())
        .map_err(|_|RefreshError::Uncertain)?;
    let provisional=Credential::unverified_for_revocation(token.to_string()).map_err(|_|RefreshError::Uncertain)?;
    if store.store(&provisional).is_err() {
        // The token is known but local storage failed. Best-effort revocation
        // reduces exposure; a lost response still leaves an uncertain grant.
        let _=NetworkRevoke{transport}.revoke(&token);
        return Err(RefreshError::Storage);
    }
    let session=android_connected_session::verify(transport,grant,&now).map_err(|_|RefreshError::Uncertain)?;
    if session.remaining_seconds(now())==0 { return Err(RefreshError::Uncertain); }
    let credential=Credential::ready(session.profile_ref(),token.to_string()).map_err(|_|RefreshError::Uncertain)?;
    store.store(&credential).map_err(|_|RefreshError::Storage)?;
    Ok(session)
}

/// Mark the old credential before network I/O. An interrupted request or an
/// unpersisted replacement must never cause the old one-use token to be replayed.
pub(crate) fn refresh_once<S:CredentialStore, T:RefreshTransport>(store:&S, transport:&T, now:impl Fn()->Instant)
    -> Result<VerifiedSession,RefreshError> {
    let _guard=REFRESH_LOCK.lock().map_err(|_|RefreshError::Storage)?;
    let mut old=store.load().map_err(|_|RefreshError::Storage)?.ok_or(RefreshError::NoCredential)?;
    if old.in_flight() || old.revoke_pending() { return Err(RefreshError::Uncertain); }
    if !transport.reachable() { return Err(RefreshError::Offline); }
    old.state=CredentialState::InFlight;
    store.store(&old).map_err(|_|RefreshError::Storage)?;
    let (session,replacement)=transport.refresh_and_verify(old.token()).map_err(|error| match error {
        TransportFailure::Invalid=>RefreshError::Invalid, TransportFailure::Uncertain=>RefreshError::Uncertain,
    })?;
    if replacement.state!=CredentialState::Ready || replacement.token()==old.token() ||
        replacement.profile()!=old.profile() || session.profile_ref()!=old.profile() || session.remaining_seconds(now())==0 {
        return Err(RefreshError::Uncertain);
    }
    store.store(&replacement).map_err(|_|RefreshError::Storage)?;
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_connected_session::{self,SessionResponse,SessionTransport};
    use crate::android_token_exchange::{TokenScope,UnverifiedGrant};
    use std::cell::{Cell,RefCell};
    use std::time::Duration;
    const A:&str="aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const B:&str="bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    struct Memory { value:RefCell<Option<Zeroizing<Vec<u8>>>>, writes:Cell<usize>, fail_on:usize }
    impl CredentialStore for Memory {
        fn load(&self)->Result<Option<Credential>,()> { self.value.borrow().as_ref().map(|v|Credential::decode(v)).transpose() }
        fn store(&self,value:&Credential)->Result<(),()> {
            let n=self.writes.get()+1;self.writes.set(n);
            if n==self.fail_on {return Err(());}
            *self.value.borrow_mut()=Some(value.encode());Ok(())
        }
    }
    struct SessionFake(&'static str);
    impl SessionTransport for SessionFake {
        fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<SessionResponse,()> {
            Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"{}"}}"#,self.0).into_bytes()})
        }
    }
    struct Fake { calls:Cell<usize>, now:Instant, profile:&'static str, lost:bool }
    impl RefreshTransport for Fake {
        fn refresh_and_verify(&self,_:&str)->Result<(VerifiedSession,Credential),TransportFailure> {
            self.calls.set(self.calls.get()+1);
            if self.lost {return Err(TransportFailure::Uncertain);}
            let grant=UnverifiedGrant::synthetic(TokenScope::Read,self.now+Duration::from_secs(60));
            let session=android_connected_session::verify(&SessionFake(self.profile),grant,||self.now).map_err(|_|TransportFailure::Invalid)?;
            Ok((session,Credential::ready(self.profile,"b".repeat(43)).unwrap()))
        }
    }
    fn store(fail_on:usize)->Memory { Memory {value:RefCell::new(Some(Credential::ready(A,"a".repeat(43)).unwrap().encode())),writes:Cell::new(0),fail_on} }
    #[test]
    fn lost_response_or_failed_replacement_never_replays_the_old_token() {
        let now=Instant::now();
        for (lost,fail_on) in [(true,0),(false,2)] {
            let saved=store(fail_on);let remote=Fake{calls:Cell::new(0),now,profile:A,lost};
            assert!(refresh_once(&saved,&remote,||now).is_err());
            assert!(matches!(refresh_once(&saved,&remote,||now),Err(RefreshError::Uncertain)));
            assert_eq!(remote.calls.get(),1);
        }
    }
    #[test]
    fn only_a_new_verified_grant_for_the_same_profile_is_persisted() {
        let now=Instant::now();let saved=store(0);
        let wrong=Fake{calls:Cell::new(0),now,profile:B,lost:false};
        assert!(matches!(refresh_once(&saved,&wrong,||now),Err(RefreshError::Uncertain)));
        assert!(saved.load().unwrap().unwrap().in_flight());
        let saved=store(0);let good=Fake{calls:Cell::new(0),now,profile:A,lost:false};
        assert_eq!(refresh_once(&saved,&good,||now).unwrap().profile_ref(),A);
        let persisted=saved.load().unwrap().unwrap();
        assert_eq!(persisted.token(),"b".repeat(43));assert!(!persisted.in_flight());
    }
    #[test]
    fn refuses_invalid_serialization_and_never_sends_before_durable_marker() {
        let now=Instant::now();let saved=store(1);let remote=Fake{calls:Cell::new(0),now,profile:A,lost:false};
        assert!(matches!(refresh_once(&saved,&remote,||now),Err(RefreshError::Storage)));
        assert_eq!(remote.calls.get(),0);
        assert!(Credential::decode(&[1;81]).is_err());
        assert!(Credential::ready(A,"bad".into()).is_err());
        let mut value=Credential::ready(A,"a".repeat(43)).unwrap();value.mark_revoke_pending();
        assert!(Credential::decode(&value.encode()).unwrap().revoke_pending());
    }
    #[test]
    fn known_offline_keeps_the_credential_ready_without_dispatch() {
        struct Offline;
        impl RefreshTransport for Offline {
            fn reachable(&self)->bool {false}
            fn refresh_and_verify(&self,_:&str)->Result<(VerifiedSession,Credential),TransportFailure> {panic!("must not dispatch")}
        }
        let now=Instant::now();let saved=store(0);
        assert!(matches!(refresh_once(&saved,&Offline,||now),Err(RefreshError::Offline)));
        assert_eq!(saved.writes.get(),0);
        assert!(!saved.load().unwrap().unwrap().in_flight());
    }
}
