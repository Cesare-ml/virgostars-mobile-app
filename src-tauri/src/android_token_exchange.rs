//! Isolated token exchange contract. The optional native HTTP transport is not
//! invoked by the app; there is no Tauri command or session persistence. Do not use a grant until the
//! native client verifies the server-side session and its account binding.
use crate::android_login_attempt::LoginDecision;
use std::time::{Duration, Instant};
use url::form_urlencoded;
use zeroize::{Zeroize, Zeroizing};

pub(crate) const TOKEN_ENDPOINT: &str = "https://api.virgostars.it/chart-sync/v1/token";
const MAX_RESPONSE: usize = 8192;
const MAX_FORM: usize = 2048;
const TIMEOUT: Duration = Duration::from_secs(10);

/// Implementations must enforce TLS hostname/certificate validation, no HTTP
/// redirects, the given timeout and response limit, and must not log secrets.
/// This trait does not itself provide those protections.
pub(crate) trait TokenTransport {
    fn post_form(
        &self,
        endpoint: &str,
        body: &str,
        timeout: Duration,
        max_bytes: usize,
    ) -> Result<TokenResponse, ()>;
}
pub(crate) struct TokenResponse {
    pub(crate) status: u16,
    pub(crate) content_type: String,
    pub(crate) body: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenScope {
    Read,
    ReadAndChartWrite,
    ReadAndChartManage,
    ReadWriteAndManage,
}
impl TokenScope {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Read => "chart_sync:read",
            Self::ReadAndChartWrite => "chart_sync:read chart_sync:charts:write",
            Self::ReadAndChartManage => "chart_sync:read chart_sync:charts:manage",
            Self::ReadWriteAndManage => "chart_sync:read chart_sync:charts:write chart_sync:charts:manage",
        }
    }
    pub(crate) fn can_write(self)->bool { matches!(self,Self::ReadAndChartWrite|Self::ReadWriteAndManage) }
    pub(crate) fn can_manage(self)->bool { matches!(self,Self::ReadAndChartManage|Self::ReadWriteAndManage) }
}

/// This is an unverified grant, not proof of a connected account. It has no
/// serialization, debug, or clone implementation and may be used only by Rust.
pub(crate) struct UnverifiedGrant {
    bearer: Zeroizing<String>,
    scope: TokenScope,
    expires: Instant,
}
impl UnverifiedGrant {
    /// Build a native-only grant from a strictly checked refresh response.
    pub(crate) fn from_refresh(bearer:String, expires_in:u64, scope:&str, now:Instant) -> Result<Self, ()> {
        let bearer=Zeroizing::new(bearer);
        if !plausible_bearer(&bearer) || expires_in==0 || expires_in>900 {return Err(());}
        let scope=allowed_scope(scope,true).ok_or(())?;
        let expires=now.checked_add(Duration::from_secs(expires_in)).ok_or(())?;
        Ok(Self{bearer,scope,expires})
    }
    pub(crate) fn bearer(&self) -> &str {
        &self.bearer
    }
    pub(crate) fn scope(&self) -> TokenScope {
        self.scope
    }
    pub(crate) fn remaining_seconds(&self, now: Instant) -> u64 {
        self.expires.saturating_duration_since(now).as_secs()
    }
    pub(crate) fn into_parts(self) -> (Zeroizing<String>, TokenScope, Instant) {
        (self.bearer, self.scope, self.expires)
    }
    #[cfg(test)]
    pub(crate) fn synthetic(scope: TokenScope, expires: Instant) -> Self {
        Self {
            bearer: Zeroizing::new("synthetic.bearer.token".to_owned()),
            scope,
            expires,
        }
    }
}

fn allowed_scope(scope:&str,persistent:bool)->Option<TokenScope> {
    match scope {
        "chart_sync:read" => Some(TokenScope::Read),
        "chart_sync:read chart_sync:charts:write" if persistent && cfg!(feature="android-write-sync-experimental") => Some(TokenScope::ReadAndChartWrite),
        "chart_sync:read chart_sync:charts:manage" if persistent && cfg!(feature="android-write-sync-experimental") => Some(TokenScope::ReadAndChartManage),
        "chart_sync:read chart_sync:charts:write chart_sync:charts:manage" if persistent && cfg!(feature="android-write-sync-experimental") => Some(TokenScope::ReadWriteAndManage),
        _ => None,
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    token_type: String,
    access_token: String,
    expires_in: u64,
    scope: String,
    #[serde(default, deserialize_with = "present_secret")]
    refresh_token: Option<String>,
}
fn present_secret<'de,D:serde::Deserializer<'de>>(deserializer:D)->Result<Option<String>,D::Error> {
    <String as serde::Deserialize>::deserialize(deserializer).map(Some)
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.access_token.zeroize();
        if let Some(token) = self.refresh_token.as_mut() { token.zeroize(); }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExchangeError {
    Denied,
    Invalid,
    Network,
    Rejected,
}

pub(crate) fn valid_secret(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
pub(crate) fn plausible_bearer(value: &str) -> bool {
    (100..=4096).contains(&value.len())
        && value.split('.').count() == 3
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
}

/// Consumes the approved code exactly once. Never retries an uncertain POST.
pub(crate) fn exchange<T: TokenTransport>(
    transport: &T,
    decision: LoginDecision,
    now: Instant,
) -> Result<UnverifiedGrant, ExchangeError> {
    let (grant, _) = exchange_inner(transport, decision, now, false)?;
    Ok(grant)
}

/// The credential is unverified until the grant's session is checked and
/// bound to a profile by the caller. It never crosses the WebView boundary.
pub(crate) fn exchange_persistent<T: TokenTransport>(
    transport: &T,
    decision: LoginDecision,
    now: Instant,
) -> Result<(UnverifiedGrant, Zeroizing<String>), ExchangeError> {
    let (grant, token) = exchange_inner(transport, decision, now, true)?;
    Ok((grant, token.ok_or(ExchangeError::Invalid)?))
}

fn exchange_inner<T: TokenTransport>(
    transport: &T,
    decision: LoginDecision,
    now: Instant,
    persistent: bool,
) -> Result<(UnverifiedGrant, Option<Zeroizing<String>>), ExchangeError> {
    let LoginDecision::Approved(approved) = decision else {
        return Err(ExchangeError::Denied);
    };
    let (code, verifier, redirect) = approved.into_parts();
    if !valid_secret(&code) || !valid_secret(&verifier) {
        return Err(ExchangeError::Invalid);
    }
    let mut fields = form_urlencoded::Serializer::new(String::new());
    fields
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", "virgostars-android")
        .append_pair("redirect_uri", &redirect)
        .append_pair("code", &code)
        .append_pair("code_verifier", &verifier);
    if persistent { fields.append_pair("persistent", "true"); }
    let body = Zeroizing::new(fields.finish());
    if body.len() > MAX_FORM {
        return Err(ExchangeError::Invalid);
    }
    let response = transport
        .post_form(TOKEN_ENDPOINT, &body, TIMEOUT, MAX_RESPONSE)
        .map_err(|_| ExchangeError::Network)?;
    let bytes = Zeroizing::new(response.body);
    if response.status != 200 {
        return Err(ExchangeError::Rejected);
    }
    if bytes.is_empty() || bytes.len() > MAX_RESPONSE {
        return Err(ExchangeError::Invalid);
    }
    let content_type = response.content_type.to_ascii_lowercase();
    if content_type != "application/json" && content_type != "application/json; charset=utf-8" {
        return Err(ExchangeError::Invalid);
    }
    let mut payload: Payload =
        serde_json::from_slice(&bytes).map_err(|_| ExchangeError::Invalid)?;
    let refresh = payload.refresh_token.take().map(Zeroizing::new);
    if persistent != refresh.is_some() || refresh.as_ref().is_some_and(|token| !valid_secret(token)) {
        return Err(ExchangeError::Invalid);
    }
    let bearer = Zeroizing::new(std::mem::take(&mut payload.access_token));
    if payload.token_type != "Bearer"
        || !plausible_bearer(&bearer)
        || payload.expires_in == 0
        || payload.expires_in > 900
    {
        return Err(ExchangeError::Invalid);
    }
    let scope = allowed_scope(&payload.scope,persistent).ok_or(ExchangeError::Invalid)?;
    let expires = now
        .checked_add(Duration::from_secs(payload.expires_in))
        .ok_or(ExchangeError::Invalid)?;
    Ok((UnverifiedGrant {
        bearer,
        scope,
        expires,
    }, refresh))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_login_attempt::AndroidLoginAttempt;
    use std::cell::Cell;
    use std::collections::HashMap;
    struct Fake {
        calls: Cell<usize>,
        status: u16,
        content_type: &'static str,
        response: Vec<u8>,
        fail: bool,
        session_status: u16,
    }
    impl crate::android_connected_session::SessionTransport for Fake {
        fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<crate::android_connected_session::SessionResponse,()> {
            Ok(crate::android_connected_session::SessionResponse { status:self.session_status,
                content_type:"application/json".into(), body:br#"{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"}"#.to_vec() })
        }
    }
    impl TokenTransport for Fake {
        fn post_form(
            &self,
            endpoint: &str,
            body: &str,
            timeout: Duration,
            max: usize,
        ) -> Result<TokenResponse, ()> {
            self.calls.set(self.calls.get() + 1);
            assert_eq!(endpoint, TOKEN_ENDPOINT);
            assert_eq!(timeout, TIMEOUT);
            assert_eq!(max, MAX_RESPONSE);
            let fields: HashMap<_, _> = form_urlencoded::parse(body.as_bytes())
                .into_owned()
                .collect();
            if fields.get("grant_type").map(String::as_str)==Some("revoke") {
                assert_eq!(fields.len(),3);assert_eq!(fields["client_id"],"virgostars-android");
                assert_eq!(fields["refresh_token"],"r".repeat(43));
                return Ok(TokenResponse{status:200,content_type:"application/json".into(),body:br#"{"status":"revoked"}"#.to_vec()});
            }
            assert_eq!(fields.len(), if fields.contains_key("persistent") { 6 } else { 5 });
            if let Some(persistent) = fields.get("persistent") { assert_eq!(persistent, "true"); }
            assert_eq!(fields["grant_type"], "authorization_code");
            assert_eq!(fields["client_id"], "virgostars-android");
            assert_eq!(fields["redirect_uri"], "https://example.test/callback");
            assert_eq!(fields["code"], "c".repeat(43));
            assert!(valid_secret(&fields["code_verifier"]));
            if self.fail {
                return Err(());
            }
            Ok(TokenResponse {
                status: self.status,
                content_type: self.content_type.into(),
                body: self.response.clone(),
            })
        }
    }
    fn approved() -> LoginDecision {
        let now = Instant::now();
        let mut attempt = AndroidLoginAttempt::new(
            "https://example.test/consent",
            "https://example.test/callback",
            now,
        )
        .unwrap();
        let url = attempt.take_browser_url(now).unwrap();
        let fields: HashMap<_, _> =
            form_urlencoded::parse(url.split_once('#').unwrap().1.as_bytes())
                .into_owned()
                .collect();
        let callback = format!(
            "https://example.test/callback?code={}&state={}",
            "c".repeat(43),
            fields["state"]
        );
        attempt
            .accept(&callback, now)
            .unwrap_or_else(|_| panic!("valid callback rejected"))
    }
    fn body(scope: &str) -> Vec<u8> {
        let jwt = format!("{}.{}.{}", "A".repeat(40), "B".repeat(40), "C".repeat(40));
        format!(
            r#"{{"token_type":"Bearer","access_token":"{jwt}","expires_in":900,"scope":"{scope}"}}"#
        )
        .into_bytes()
    }
    fn fake(scope: &str) -> Fake {
        Fake {
            calls: Cell::new(0),
            status: 200,
            content_type: "application/json",
            response: body(scope),
            fail: false,
            session_status: 200,
        }
    }

    #[test]
    fn exact_android_form_returns_only_an_unverified_native_grant() {
        let now = Instant::now();
        let client = fake("chart_sync:read");
        let grant = exchange(&client, approved(), now)
            .unwrap_or_else(|_| panic!("valid exchange rejected"));
        assert!(grant.scope() == TokenScope::Read);
        assert_eq!(grant.remaining_seconds(now), 900);
        assert!(plausible_bearer(grant.bearer()));
        assert_eq!(client.calls.get(), 1);
    }
    #[test]
    fn persistent_exchange_requires_exactly_one_valid_refresh_credential() {
        let now=Instant::now();
        let mut client=fake("chart_sync:read");
        assert!(matches!(exchange_persistent(&client,approved(),now),Err(ExchangeError::Invalid)));
        let base=String::from_utf8(body("chart_sync:read")).unwrap();
        let with_token=base.replacen('}', &format!(",\"refresh_token\":\"{}\"}}", "r".repeat(43)),1);
        client.response=with_token.clone().into_bytes();
        let (_,token)=exchange_persistent(&client,approved(),now).unwrap_or_else(|_| panic!("persistent grant rejected"));
        assert_eq!(token.as_str(),"r".repeat(43));
        assert!(matches!(exchange(&client,approved(),now),Err(ExchangeError::Invalid)));
        client.response=with_token.replace(&"r".repeat(43),"bad").into_bytes();
        assert!(matches!(exchange_persistent(&client,approved(),now),Err(ExchangeError::Invalid)));
        client.response=with_token.replace("chart_sync:read","chart_sync:read chart_sync:charts:write").into_bytes();
        let write=exchange_persistent(&client,approved(),now);
        assert_eq!(write.is_ok(),cfg!(feature="android-write-sync-experimental"));
    }
    #[test]
    fn refreshed_create_scope_is_accepted_only_by_the_explicit_feature() {
        let now=Instant::now(); let bearer=format!("{}.{}.{}","A".repeat(40),"B".repeat(40),"C".repeat(40));
        let scope="chart_sync:read chart_sync:charts:write";
        assert_eq!(UnverifiedGrant::from_refresh(bearer.clone(),300,scope,now).is_ok(),cfg!(feature="android-write-sync-experimental"));
        assert_eq!(UnverifiedGrant::from_refresh(bearer.clone(),300,"chart_sync:read chart_sync:charts:manage",now).is_ok(),cfg!(feature="android-write-sync-experimental"));
        assert_eq!(UnverifiedGrant::from_refresh(bearer.clone(),300,"chart_sync:read chart_sync:charts:write chart_sync:charts:manage",now).is_ok(),cfg!(feature="android-write-sync-experimental"));
        assert!(UnverifiedGrant::from_refresh(bearer,300,"chart_sync:read chart_sync:notes",now).is_err());
        assert!(allowed_scope(scope,false).is_none());
    }
    #[test]
    fn management_and_creation_permissions_remain_independent() {
        assert!(TokenScope::ReadAndChartWrite.can_write());
        assert!(!TokenScope::ReadAndChartWrite.can_manage());
        assert!(!TokenScope::ReadAndChartManage.can_write());
        assert!(TokenScope::ReadAndChartManage.can_manage());
        assert!(TokenScope::ReadWriteAndManage.can_write() && TokenScope::ReadWriteAndManage.can_manage());
        for value in ["chart_sync:read chart_sync:charts:manage", "chart_sync:read chart_sync:charts:write chart_sync:charts:manage"] {
            assert!(allowed_scope(value,false).is_none());
            assert_eq!(allowed_scope(value,true).is_some(),cfg!(feature="android-write-sync-experimental"));
        }
        assert!(allowed_scope("chart_sync:read chart_sync:charts:manage chart_sync:charts:write",true).is_none());
    }
    #[test]
    fn first_persistent_login_saves_only_a_verified_profile_and_never_overwrites() {
        use crate::android_refresh_cycle::{connect_once,disconnect,Credential,CredentialStore,RefreshError,RevokeTransport};
        use std::cell::RefCell;
        struct Store(RefCell<Option<Zeroizing<Vec<u8>>>>);
        impl CredentialStore for Store {
            fn load(&self)->Result<Option<Credential>,()> { self.0.borrow().as_ref().map(|v|Credential::decode(v)).transpose() }
            fn store(&self,value:&Credential)->Result<(),()> { *self.0.borrow_mut()=Some(value.encode()); Ok(()) }
            fn delete(&self)->Result<(),()> { *self.0.borrow_mut()=None; Ok(()) }
        }
        struct Revoke;
        impl RevokeTransport for Revoke {fn revoke(&self,token:&str)->Result<(),()> {assert_eq!(token,"r".repeat(43));Ok(())}}
        let now=Instant::now();
        let mut client=fake("chart_sync:read");
        let base=String::from_utf8(body("chart_sync:read")).unwrap();
        client.response=base.replacen('}', &format!(",\"refresh_token\":\"{}\"}}", "r".repeat(43)),1).into_bytes();
        let store=Store(RefCell::new(None));
        client.session_status=401;
        assert!(matches!(connect_once(&store,&client,approved(),||now),Err(RefreshError::Uncertain)));
        let pending=store.load().unwrap().unwrap();
        assert!(pending.revoke_pending());assert_eq!(pending.token(),"r".repeat(43));
        disconnect(&store,&Revoke).unwrap();
        assert!(store.load().unwrap().is_none());
        client.session_status=200;
        let verified=connect_once(&store,&client,approved(),||now).unwrap();
        assert_eq!(verified.profile_ref(),"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
        assert_eq!(store.load().unwrap().unwrap().token(),"r".repeat(43));
        let calls=client.calls.get();
        assert!(matches!(connect_once(&store,&client,approved(),||now),Err(RefreshError::Storage)));
        assert_eq!(client.calls.get(),calls);
    }
    #[test]
    fn first_login_attempts_revocation_if_its_provisional_write_fails() {
        use crate::android_refresh_cycle::{connect_once,Credential,CredentialStore,RefreshError};
        struct Unwritable;
        impl CredentialStore for Unwritable {
            fn load(&self)->Result<Option<Credential>,()> {Ok(None)}
            fn store(&self,_:&Credential)->Result<(),()> {Err(())}
        }
        let mut client=fake("chart_sync:read");let base=String::from_utf8(body("chart_sync:read")).unwrap();
        client.response=base.replacen('}',&format!(",\"refresh_token\":\"{}\"}}","r".repeat(43)),1).into_bytes();
        let now=Instant::now();
        assert!(matches!(connect_once(&Unwritable,&client,approved(),||now),Err(RefreshError::Storage)));
        assert_eq!(client.calls.get(),2);
    }
    #[test]
    fn failed_verified_credential_write_keeps_recoverable_revocation_marker() {
        use crate::android_refresh_cycle::{connect_once,Credential,CredentialStore,RefreshError};
        use std::cell::RefCell;
        struct Store {value:RefCell<Option<Zeroizing<Vec<u8>>>>,writes:Cell<usize>}
        impl CredentialStore for Store {
            fn load(&self)->Result<Option<Credential>,()> {self.value.borrow().as_ref().map(|v|Credential::decode(v)).transpose()}
            fn store(&self,value:&Credential)->Result<(),()> {
                let n=self.writes.get()+1;self.writes.set(n);
                if n==2 {return Err(());}
                *self.value.borrow_mut()=Some(value.encode());Ok(())
            }
        }
        let mut client=fake("chart_sync:read");let base=String::from_utf8(body("chart_sync:read")).unwrap();
        client.response=base.replacen('}',&format!(",\"refresh_token\":\"{}\"}}","r".repeat(43)),1).into_bytes();
        let store=Store{value:RefCell::new(None),writes:Cell::new(0)};let now=Instant::now();
        assert!(matches!(connect_once(&store,&client,approved(),||now),Err(RefreshError::Storage)));
        let retained=store.load().unwrap().unwrap();
        assert!(retained.revoke_pending());assert_eq!(retained.token(),"r".repeat(43));
    }
    #[test]
    fn denial_never_dispatches() {
        let client = fake("chart_sync:read");
        assert!(matches!(
            exchange(&client, LoginDecision::Denied, Instant::now()),
            Err(ExchangeError::Denied)
        ));
        assert_eq!(client.calls.get(), 0);
    }
    #[test]
    fn transport_failure_is_not_retried_and_bad_responses_fail_closed() {
        let now = Instant::now();
        let mut client = fake("chart_sync:read");
        client.fail = true;
        assert!(matches!(
            exchange(&client, approved(), now),
            Err(ExchangeError::Network)
        ));
        assert_eq!(client.calls.get(), 1);
        client.fail = false;
        client.status = 302;
        assert!(matches!(
            exchange(&client, approved(), now),
            Err(ExchangeError::Rejected)
        ));
        client.status = 200;
        client.content_type = "text/html";
        assert!(matches!(
            exchange(&client, approved(), now),
            Err(ExchangeError::Invalid)
        ));
        client.content_type = "application/json";
        for scope in [
            "chart_sync:read chart_sync:charts:write",
            "chart_sync:read chart_sync:notes",
            "chart_sync:read chart_sync:groups:write",
            "admin",
        ] {
            client.response = body(scope);
            assert!(matches!(
                exchange(&client, approved(), now),
                Err(ExchangeError::Invalid)
            ));
        }
        client.response=br#"{"token_type":"Bearer","token_type":"Bearer","access_token":"x","expires_in":900,"scope":"chart_sync:read"}"#.to_vec();
        assert!(matches!(
            exchange(&client, approved(), now),
            Err(ExchangeError::Invalid)
        ));
        client.response = body("chart_sync:read");
        let valid = String::from_utf8(client.response.clone()).unwrap();
        for invalid in [
            valid.replace("\"expires_in\":900", "\"expires_in\":0"),
            valid.replace("\"expires_in\":900", "\"expires_in\":901"),
            valid.replace("\"token_type\":\"Bearer\"", "\"token_type\":\"Other\""),
            valid.replace("\"scope\":", "\"unexpected\":1,\"scope\":"),
        ] {
            client.response = invalid.into_bytes();
            assert!(matches!(
                exchange(&client, approved(), now),
                Err(ExchangeError::Invalid)
            ));
        }
        client.response = vec![b'x'; MAX_RESPONSE + 1];
        assert!(matches!(
            exchange(&client, approved(), now),
            Err(ExchangeError::Invalid)
        ));
    }
}
