//! Native-only refresh adapter for the isolated rotation candidate. No IPC or
//! automatic login is enabled. Uses the existing fixed endpoint and transport.
use crate::android_connected_session::{self, SessionTransport, VerifiedSession};
use crate::android_refresh_cycle::{
    Credential, RefreshTransport, RevokeTransport, TransportFailure,
};
use crate::android_token_exchange::{self, TokenTransport, TOKEN_ENDPOINT};
use std::time::{Duration, Instant};
use url::form_urlencoded;
use zeroize::{Zeroize, Zeroizing};

const MAX_RESPONSE: usize = 8192;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    token_type: String,
    access_token: String,
    expires_in: u64,
    scope: String,
    refresh_token: String,
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}

pub(crate) struct NetworkRefresh<'a, T, F> {
    pub(crate) transport: &'a T,
    pub(crate) now: F,
}

pub(crate) struct NetworkRevoke<'a, T> {
    pub(crate) transport: &'a T,
}

impl<T: TokenTransport> RevokeTransport for NetworkRevoke<'_, T> {
    fn revoke(&self, token: &str) -> Result<(), ()> {
        if !android_token_exchange::valid_secret(token) {
            return Err(());
        }
        let mut fields = form_urlencoded::Serializer::new(String::new());
        fields
            .append_pair("grant_type", "revoke")
            .append_pair("client_id", "virgostars-android")
            .append_pair("refresh_token", token);
        let body = Zeroizing::new(fields.finish());
        let response = self
            .transport
            .post_form(TOKEN_ENDPOINT, &body, TIMEOUT, MAX_RESPONSE)?;
        let bytes = Zeroizing::new(response.body);
        if response.status != 200 || bytes.is_empty() || bytes.len() > MAX_RESPONSE {
            return Err(());
        }
        let content_type = response.content_type.to_ascii_lowercase();
        if content_type != "application/json" && content_type != "application/json; charset=utf-8" {
            return Err(());
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Reply {
            status: String,
        }
        let reply: Reply = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if reply.status != "revoked" {
            return Err(());
        }
        Ok(())
    }
}
impl<T: TokenTransport + SessionTransport, F: Fn() -> Instant> RefreshTransport
    for NetworkRefresh<'_, T, F>
{
    fn refresh_and_verify(
        &self,
        token: &str,
    ) -> Result<(VerifiedSession, Credential), TransportFailure> {
        if !android_token_exchange::valid_secret(token) {
            return Err(TransportFailure::Invalid);
        }
        let mut fields = form_urlencoded::Serializer::new(String::new());
        fields
            .append_pair("grant_type", "refresh_token")
            .append_pair("client_id", "virgostars-android")
            .append_pair("refresh_token", token);
        let body = Zeroizing::new(fields.finish());
        let requested_at = (self.now)();
        let response = self
            .transport
            .post_form(TOKEN_ENDPOINT, &body, TIMEOUT, MAX_RESPONSE)
            .map_err(|_| TransportFailure::Uncertain)?;
        let bytes = Zeroizing::new(response.body);
        match response.status {
            200 => (),
            400 | 401 | 403 => return Err(TransportFailure::Invalid),
            _ => return Err(TransportFailure::Uncertain),
        }
        if bytes.is_empty() || bytes.len() > MAX_RESPONSE {
            return Err(TransportFailure::Uncertain);
        }
        let content_type = response.content_type.to_ascii_lowercase();
        if content_type != "application/json" && content_type != "application/json; charset=utf-8" {
            return Err(TransportFailure::Uncertain);
        }
        let mut payload: Payload =
            serde_json::from_slice(&bytes).map_err(|_| TransportFailure::Uncertain)?;
        if payload.token_type != "Bearer"
            || !android_token_exchange::valid_secret(&payload.refresh_token)
            || payload.refresh_token == token
        {
            return Err(TransportFailure::Uncertain);
        }
        let replacement = Zeroizing::new(std::mem::take(&mut payload.refresh_token));
        let bearer = std::mem::take(&mut payload.access_token);
        let grant = android_token_exchange::UnverifiedGrant::from_refresh(
            bearer,
            payload.expires_in,
            &payload.scope,
            requested_at,
        )
        .map_err(|_| TransportFailure::Uncertain)?;
        let session = android_connected_session::verify(self.transport, grant, &self.now)
            .map_err(|_| TransportFailure::Uncertain)?;
        let credential = Credential::ready(session.profile_ref(), replacement.to_string())
            .map_err(|_| TransportFailure::Uncertain)?;
        Ok((session, credential))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_connected_session::SessionResponse;
    use crate::android_token_exchange::TokenResponse;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    const PROFILE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    #[test]
    fn revoke_accepts_only_the_strict_idempotent_server_acknowledgement() {
        struct Revoker {
            status: u16,
            body: &'static str,
        }
        impl TokenTransport for Revoker {
            fn post_form(
                &self,
                endpoint: &str,
                body: &str,
                _: Duration,
                _: usize,
            ) -> Result<TokenResponse, ()> {
                assert_eq!(endpoint, TOKEN_ENDPOINT);
                let fields: HashMap<_, _> = form_urlencoded::parse(body.as_bytes())
                    .into_owned()
                    .collect();
                assert_eq!(fields.len(), 3);
                assert_eq!(fields["grant_type"], "revoke");
                assert_eq!(fields["client_id"], "virgostars-android");
                assert_eq!(fields["refresh_token"], "a".repeat(43));
                Ok(TokenResponse {
                    status: self.status,
                    content_type: "application/json".into(),
                    body: self.body.as_bytes().to_vec(),
                })
            }
        }
        for (status, body, ok) in [
            (200, r#"{"status":"revoked"}"#, true),
            (200, r#"{"status":"revoked","extra":1}"#, false),
            (200, r#"{"status":"pending"}"#, false),
            (503, r#"{"status":"revoked"}"#, false),
        ] {
            let client = Revoker { status, body };
            assert_eq!(
                NetworkRevoke { transport: &client }
                    .revoke(&"a".repeat(43))
                    .is_ok(),
                ok
            );
        }
    }
    struct Fake {
        status: u16,
        body: String,
        session_status: u16,
        calls: Cell<usize>,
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
            assert_eq!(fields.len(), 3);
            assert_eq!(fields["grant_type"], "refresh_token");
            assert_eq!(fields["client_id"], "virgostars-android");
            assert_eq!(fields["refresh_token"], "a".repeat(43));
            Ok(TokenResponse {
                status: self.status,
                content_type: "application/json".into(),
                body: self.body.as_bytes().to_vec(),
            })
        }
    }
    impl SessionTransport for Fake {
        fn get_session(
            &self,
            _: &str,
            _: &str,
            _: Duration,
            _: usize,
        ) -> Result<SessionResponse, ()> {
            Ok(SessionResponse{status:self.session_status,content_type:"application/json".into(),body:format!(
                r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"{PROFILE}"}}"#).into_bytes()})
        }
    }
    fn fake() -> Fake {
        let bearer = format!("{}.{}.{}", "a".repeat(45), "b".repeat(45), "c".repeat(45));
        Fake {
            status: 200,
            session_status: 200,
            calls: Cell::new(0),
            body: format!(
                r#"{{"token_type":"Bearer","access_token":"{bearer}","expires_in":300,"scope":"chart_sync:read","refresh_token":"{}"}}"#,
                "b".repeat(43)
            ),
        }
    }
    #[test]
    fn only_returns_a_replacement_after_server_session_verification() {
        let now = Instant::now();
        let fake = fake();
        let adapter = NetworkRefresh {
            transport: &fake,
            now: || now,
        };
        let (session, credential) = adapter.refresh_and_verify(&"a".repeat(43)).ok().unwrap();
        assert_eq!(session.profile_ref(), PROFILE);
        assert_eq!(credential.profile(), PROFILE);
        assert_eq!(credential.token(), "b".repeat(43));
        assert_eq!(fake.calls.get(), 1);
    }
    #[test]
    fn uncertain_or_invalid_responses_never_return_a_grant() {
        let now = Instant::now();
        let token = "a".repeat(43);
        for (status, session_status, body, invalid) in [
            (400, 200, String::new(), true),
            (503, 200, String::new(), false),
            (200, 200, "{}".to_owned(), false),
            (200, 503, fake().body, false),
        ] {
            let fake = Fake {
                status,
                session_status,
                body,
                calls: Cell::new(0),
            };
            let adapter = NetworkRefresh {
                transport: &fake,
                now: || now,
            };
            let result = adapter.refresh_and_verify(&token);
            assert!(result.is_err());
            assert!(matches!(result, Err(TransportFailure::Invalid)) == invalid);
        }
    }
    #[test]
    fn rejects_wider_scope_same_token_extra_fields_and_invalid_lifetime() {
        let now = Instant::now();
        let original: serde_json::Value = serde_json::from_str(&fake().body).unwrap();
        for (key, value) in [
            (
                "scope",
                serde_json::json!("chart_sync:read chart_sync:charts:write"),
            ),
            ("refresh_token", serde_json::json!("a".repeat(43))),
            ("expires_in", serde_json::json!(0)),
            ("expires_in", serde_json::json!(901)),
            ("extra", serde_json::json!(true)),
        ] {
            let mut altered = original.clone();
            altered[key] = value;
            let mut transport = fake();
            transport.body = serde_json::to_string(&altered).unwrap();
            let adapter = NetworkRefresh {
                transport: &transport,
                now: || now,
            };
            assert!(matches!(
                adapter.refresh_and_verify(&"a".repeat(43)),
                Err(TransportFailure::Uncertain)
            ));
        }
    }
    #[test]
    fn rotation_protocol_stores_only_a_verified_replacement_and_never_replays_uncertain_post() {
        use crate::android_refresh_cycle::{refresh_once, CredentialStore, RefreshError};
        struct Store(RefCell<Zeroizing<Vec<u8>>>);
        impl CredentialStore for Store {
            fn load(&self) -> Result<Option<Credential>, ()> {
                Credential::decode(&self.0.borrow()).map(Some)
            }
            fn store(&self, value: &Credential) -> Result<(), ()> {
                *self.0.borrow_mut() = value.encode();
                Ok(())
            }
        }
        let now = Instant::now();
        let initial = Credential::ready(PROFILE, "a".repeat(43)).unwrap();
        let saved = Store(RefCell::new(initial.encode()));
        let good = fake();
        let adapter = NetworkRefresh {
            transport: &good,
            now: || now,
        };
        assert_eq!(
            refresh_once(&saved, &adapter, || now)
                .unwrap()
                .profile_ref(),
            PROFILE
        );
        assert_eq!(saved.load().unwrap().unwrap().token(), "b".repeat(43));
        let saved = Store(RefCell::new(initial.encode()));
        let mut failed = fake();
        failed.session_status = 503;
        let adapter = NetworkRefresh {
            transport: &failed,
            now: || now,
        };
        assert!(matches!(
            refresh_once(&saved, &adapter, || now),
            Err(RefreshError::Uncertain)
        ));
        assert!(matches!(
            refresh_once(&saved, &adapter, || now),
            Err(RefreshError::Uncertain)
        ));
        assert_eq!(failed.calls.get(), 1);
    }
}
