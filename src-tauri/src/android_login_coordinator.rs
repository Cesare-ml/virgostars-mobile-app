//! Experimental native coordinator. The browser and callback are injected by
//! trusted platform code; no Tauri commands, intent receiver or UI are wired.
//! All methods that perform I/O must run on a dedicated native worker.
use crate::android_chart_snapshot::{self, ChartSummary, SnapshotError, SnapshotTransport};
use crate::android_connected_session::{self, SessionError, SessionTransport, VerifiedSession};
use crate::android_login_attempt::{AndroidLoginAttempt, LoginDecision};
use crate::android_refresh_cycle::{
    self, CredentialStore, RefreshError, RefreshTransport, RevokeTransport,
};
use crate::android_snapshot_cache::{CacheError, SnapshotCache};
use crate::android_token_exchange::{self, TokenScope, TokenTransport};
use crate::archive_keys::KeyStore;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Implementations must open the system browser directly, not a WebView, and
/// must not log or send the URL to JavaScript. The URL contains OAuth state.
pub(crate) trait SystemBrowser {
    fn open(&self, url: &str) -> Result<(), ()>;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LoginStatus {
    Idle,
    Pending,
    Connected,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PersistentStatus {
    Idle,
    Pending,
    Connected,
    ResumeAvailable,
    RecoveryRequired,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CoordinatorError {
    Busy,
    InvalidCallback,
    Denied,
    Authorization,
    Network,
    Cache,
    Unavailable,
}

enum State {
    Idle,
    Pending(AndroidLoginAttempt),
    Connected(Arc<VerifiedSession>),
    DisconnectPending,
}

/// One native owner per app process. Account changes are serialized against
/// commits. The supplied addresses are trusted native configuration;
/// an Android-verified App Link must be configured independently before use.
pub(crate) struct LoginCoordinator {
    state: Mutex<State>,
    #[cfg(feature = "android-write-sync-experimental")]
    inbound_cursor: Mutex<Option<(String,String)>>,
    #[cfg(feature = "android-write-sync-experimental")]
    import_cursor: Mutex<Option<(String,String)>>,
    #[cfg(feature = "android-write-sync-experimental")]
    outbox_cursor: Mutex<Option<(String,String)>>,
    consent: String,
    redirect: String,
    persistent: bool,
}
impl LoginCoordinator {
    /// Archive access is serialized with sign-out/account replacement. The
    /// WebView never chooses a profile; an expired or absent session sees only
    /// the device-local records.
    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn archive_for_current_profile(&self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,
        request:&crate::chart_archive::ArchiveRequestV1,now_ms:i64,now:Instant)->Result<crate::chart_archive::ArchiveResponseV1,()> {
        let state=self.state.lock().map_err(|_|())?;
        let profile=match &*state {State::Connected(session) if session.remaining_seconds(now)>0=>Some(session.profile_ref()),_=>None};
        Ok(crate::chart_archive::handle_scoped(paths,keys,request,now_ms,profile))
    }
    pub(crate) fn new(consent: &str, redirect: &str) -> Self {
        Self {
            state: Mutex::new(State::Idle),
            #[cfg(feature = "android-write-sync-experimental")]
            inbound_cursor: Mutex::new(None),
            #[cfg(feature = "android-write-sync-experimental")]
            import_cursor: Mutex::new(None),
            #[cfg(feature = "android-write-sync-experimental")]
            outbox_cursor: Mutex::new(None),
            consent: consent.to_owned(),
            redirect: redirect.to_owned(),
            persistent: false,
        }
    }
    /// Isolated native candidate; all lifecycle calls must use the same store.
    pub(crate) fn new_persistent(consent: &str, redirect: &str) -> Self {
        Self {
            state: Mutex::new(State::Idle),
            #[cfg(feature = "android-write-sync-experimental")]
            inbound_cursor: Mutex::new(None),
            #[cfg(feature = "android-write-sync-experimental")]
            import_cursor: Mutex::new(None),
            #[cfg(feature = "android-write-sync-experimental")]
            outbox_cursor: Mutex::new(None),
            consent: consent.to_owned(),
            redirect: redirect.to_owned(),
            persistent: true,
        }
    }
    pub(crate) fn status(&self, now: Instant) -> Result<LoginStatus, CoordinatorError> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        if matches!(&*state, State::Pending(attempt) if attempt.is_expired(now))
            || matches!(&*state, State::Connected(session) if session.remaining_seconds(now)==0)
        {
            *state = State::Idle;
        }
        Ok(match &*state {
            State::Idle => LoginStatus::Idle,
            State::Pending(_) => LoginStatus::Pending,
            State::Connected(_) => LoginStatus::Connected,
            State::DisconnectPending => LoginStatus::Idle,
        })
    }
    /// Report durable credential state without sending a refresh request.
    pub(crate) fn persistent_status<S: CredentialStore>(
        &self,
        store: &S,
        now: Instant,
    ) -> Result<PersistentStatus, CoordinatorError> {
        if !self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        if matches!(&*state,State::Pending(attempt) if attempt.is_expired(now))
            || matches!(&*state,State::Connected(session) if session.remaining_seconds(now)==0)
        {
            *state = State::Idle;
        }
        match &*state {
            State::Pending(_) => Ok(PersistentStatus::Pending),
            State::Connected(_) => Ok(PersistentStatus::Connected),
            State::DisconnectPending => Ok(PersistentStatus::RecoveryRequired),
            State::Idle => match store.load().map_err(|_| CoordinatorError::Cache)? {
                None => Ok(PersistentStatus::Idle),
                Some(value) if value.in_flight() || value.revoke_pending() => {
                    Ok(PersistentStatus::RecoveryRequired)
                }
                Some(_) => Ok(PersistentStatus::ResumeAvailable),
            },
        }
    }
    pub(crate) fn begin<B: SystemBrowser>(
        &self,
        browser: &B,
        now: Instant,
    ) -> Result<(), CoordinatorError> {
        self.begin_after(browser, now, || Ok(()))
    }
    pub(crate) fn begin_after<B: SystemBrowser>(
        &self,
        browser: &B,
        now: Instant,
        prepare: impl FnOnce() -> Result<(), CoordinatorError>,
    ) -> Result<(), CoordinatorError> {
        if self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        if !matches!(*state, State::Idle) {
            return Err(CoordinatorError::Busy);
        }
        prepare()?;
        self.begin_locked(&mut state, browser, now)
    }
    fn begin_locked<B: SystemBrowser>(
        &self,
        state: &mut State,
        browser: &B,
        now: Instant,
    ) -> Result<(), CoordinatorError> {
        if !matches!(*state, State::Idle) {
            return Err(CoordinatorError::Busy);
        }
        #[cfg(feature = "android-write-sync-experimental")]
        let attempt = if self.persistent { AndroidLoginAttempt::new_with_create(&self.consent,&self.redirect,now) }
            else { AndroidLoginAttempt::new(&self.consent,&self.redirect,now) };
        #[cfg(not(feature = "android-write-sync-experimental"))]
        let attempt = AndroidLoginAttempt::new(&self.consent,&self.redirect,now);
        let mut attempt = attempt.map_err(|_| CoordinatorError::Unavailable)?;
        let url = attempt
            .take_browser_url(now)
            .map_err(|_| CoordinatorError::Unavailable)?;
        browser
            .open(&url)
            .map_err(|_| CoordinatorError::Unavailable)?;
        *state = State::Pending(attempt);
        Ok(())
    }
    pub(crate) fn begin_persistent<B: SystemBrowser, S: CredentialStore>(
        &self,
        browser: &B,
        store: &S,
        now: Instant,
    ) -> Result<(), CoordinatorError> {
        self.begin_persistent_after(browser, store, now, || Ok(()))
    }
    pub(crate) fn begin_persistent_after<B: SystemBrowser, S: CredentialStore>(
        &self,
        browser: &B,
        store: &S,
        now: Instant,
        prepare: impl FnOnce() -> Result<(), CoordinatorError>,
    ) -> Result<(), CoordinatorError> {
        if !self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        if !matches!(*state, State::Idle) {
            return Err(CoordinatorError::Busy);
        }
        if store.load().map_err(|_| CoordinatorError::Cache)?.is_some() {
            return Err(CoordinatorError::Busy);
        }
        prepare()?;
        store.can_store().map_err(|_| CoordinatorError::Cache)?;
        self.begin_locked(&mut state, browser, now)
    }
    /// Only native Android code may supply the verified App Link callback.
    /// A malformed or unrelated callback leaves the pending attempt available.
    pub(crate) fn accept<T: TokenTransport + SessionTransport>(
        &self,
        callback: &str,
        transport: &T,
        now: impl Fn() -> Instant,
    ) -> Result<(), CoordinatorError> {
        if self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        let State::Pending(attempt) = &mut *state else {
            return Err(CoordinatorError::InvalidCallback);
        };
        if attempt.is_expired(now()) {
            *state = State::Idle;
            return Err(CoordinatorError::Authorization);
        }
        let decision = attempt
            .accept(callback, now())
            .map_err(|_| CoordinatorError::InvalidCallback)?;
        *state = State::Idle; // one-use: a failed or denied exchange cannot be replayed
        if matches!(decision, LoginDecision::Denied) {
            return Err(CoordinatorError::Denied);
        }
        let grant = android_token_exchange::exchange(transport, decision, now())
            .map_err(|_| CoordinatorError::Authorization)?;
        // The account screen is read-only and must not accept wider grants.
        if grant.scope() != TokenScope::Read {
            return Err(CoordinatorError::Authorization);
        }
        let verified = android_connected_session::verify(transport, grant, &now).map_err(
            |error| match error {
                SessionError::Network => CoordinatorError::Network,
                _ => CoordinatorError::Authorization,
            },
        )?;
        *state = State::Connected(Arc::new(verified));
        Ok(())
    }
    pub(crate) fn accept_persistent<S: CredentialStore, T: TokenTransport + SessionTransport>(
        &self,
        callback: &str,
        store: &S,
        transport: &T,
        now: impl Fn() -> Instant,
    ) -> Result<(), CoordinatorError> {
        if !self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        let State::Pending(attempt) = &mut *state else {
            return Err(CoordinatorError::InvalidCallback);
        };
        if attempt.is_expired(now()) {
            *state = State::Idle;
            return Err(CoordinatorError::Authorization);
        }
        let decision = attempt
            .accept(callback, now())
            .map_err(|_| CoordinatorError::InvalidCallback)?;
        *state = State::Idle;
        if matches!(decision, LoginDecision::Denied) {
            return Err(CoordinatorError::Denied);
        }
        let session = android_refresh_cycle::connect_once(store, transport, decision, &now)
            .map_err(map_refresh)?;
        *state = State::Connected(Arc::new(session));
        Ok(())
    }
    pub(crate) fn resume_persistent<S: CredentialStore, T: RefreshTransport>(
        &self,
        store: &S,
        transport: &T,
        now: impl Fn() -> Instant,
    ) -> Result<(), CoordinatorError> {
        if !self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        if !matches!(*state, State::Idle) {
            return Err(CoordinatorError::Busy);
        }
        let session =
            android_refresh_cycle::refresh_once(store, transport, now).map_err(map_refresh)?;
        *state = State::Connected(Arc::new(session));
        Ok(())
    }
    /// Clear the live session before the idempotent server revocation. The
    /// stored revocation marker blocks refresh until a retry succeeds.
    pub(crate) fn disconnect_persistent<S: CredentialStore, T: RevokeTransport>(
        &self,
        store: &S,
        transport: &T,
    ) -> Result<(), CoordinatorError> {
        if !self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        *state = State::DisconnectPending;
        android_refresh_cycle::disconnect(store, transport).map_err(map_refresh)?;
        *state = State::Idle;
        Ok(())
    }
    /// Drops local credentials and cancels the attempt. This is not server-side
    /// revocation and cached data are not made available offline by this method.
    pub(crate) fn clear_local_session(&self) -> Result<(), CoordinatorError> {
        if self.persistent {
            return Err(CoordinatorError::Unavailable);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| CoordinatorError::Unavailable)?;
        *state = State::Idle;
        Ok(())
    }
    /// Read a complete snapshot and persist it for the verified profile. Session
    /// and cache errors do not expose response bodies or personally identifying data.
    pub(crate) fn synchronize<T: SnapshotTransport + SessionTransport>(
        &self,
        transport: &T,
        cache: &SnapshotCache,
        keys: &dyn KeyStore,
        now: impl Fn() -> Instant,
    ) -> Result<Vec<ChartSummary>, CoordinatorError> {
        let session = {
            let state = self
                .state
                .lock()
                .map_err(|_| CoordinatorError::Unavailable)?;
            let State::Connected(session) = &*state else {
                return Err(CoordinatorError::Authorization);
            };
            Arc::clone(session)
        };
        let result = (|| {
            let (baseline, _) = cache.prepare(&session, keys, now()).map_err(map_cache)?;
            let snapshot =
                android_chart_snapshot::fetch(transport, &session, &now).map_err(|e| match e {
                    SnapshotError::Expired | SnapshotError::Rejected => {
                        CoordinatorError::Authorization
                    }
                    SnapshotError::Network => CoordinatorError::Network,
                    SnapshotError::Invalid => CoordinatorError::Unavailable,
                })?;
            {
                let state = self
                    .state
                    .lock()
                    .map_err(|_| CoordinatorError::Unavailable)?;
                if !matches!(&*state, State::Connected(active) if Arc::ptr_eq(active, &session)) {
                    return Err(CoordinatorError::Authorization);
                }
            }
            android_connected_session::revalidate(transport, &session, &now).map_err(
                |e| match e {
                    SessionError::Expired | SessionError::Rejected | SessionError::Invalid => {
                        CoordinatorError::Authorization
                    }
                    SessionError::Network => CoordinatorError::Network,
                },
            )?;
            let state = self
                .state
                .lock()
                .map_err(|_| CoordinatorError::Unavailable)?;
            if !matches!(&*state, State::Connected(active) if Arc::ptr_eq(active, &session)) {
                return Err(CoordinatorError::Authorization);
            }
            let summaries = snapshot
                .summaries()
                .map_err(|_| CoordinatorError::Unavailable)?;
            cache.provision_key(keys).map_err(map_cache)?;
            cache
                .commit(&session, keys, baseline, snapshot, &now)
                .map_err(map_cache)?;
            Ok(summaries)
        })();
        if result.as_ref().err() == Some(&CoordinatorError::Authorization) {
            let mut state = self
                .state
                .lock()
                .map_err(|_| CoordinatorError::Unavailable)?;
            if matches!(&*state, State::Connected(active) if Arc::ptr_eq(active, &session)) {
                *state = State::Idle;
            }
        }
        result
    }

    /// Serialize sending with logout/account switching. An existing pending
    /// operation always wins over a fresh WebView-provided mutation ID.
    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn can_create_chart(&self,now:Instant) -> bool {
        self.state.lock().ok().is_some_and(|state| matches!(&*state,State::Connected(session)
            if session.scope().can_write() && session.remaining_seconds(now)>0))
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn can_manage_chart(&self,now:Instant) -> bool {
        self.state.lock().ok().is_some_and(|state| matches!(&*state,State::Connected(session)
            if session.scope().can_manage() && session.remaining_seconds(now)>0))
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn create_chart<T: crate::chart_archive::chart_archive_sync::CreateTransport + SessionTransport>(
        &self, paths:&crate::chart_archive::ArchivePaths, keys:&dyn KeyStore, transport:&T,
        chart:&crate::chart_archive::ChartRecordV1, payload:&crate::chart_archive::chart_archive_sync::CreatePayload,
        now:impl Fn()->Instant,
    ) -> Result<(), &'static str> {
        use crate::chart_archive::chart_archive_sync::{enqueue_for_session,pending_for_session,send_pending};
        let state=self.state.lock().map_err(|_| "unavailable")?;
        let State::Connected(session)=&*state else { return Err("authorization"); };
        let pending=pending_for_session(paths,keys,session,now(),&chart.id)?;
        let chosen=pending.as_ref().unwrap_or(payload);
        enqueue_for_session(paths,keys,session,now(),chart,chosen)?;
        send_pending(paths,keys,session,transport,&chart.id,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn delete_chart<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,transport:&T,
        chart:&crate::chart_archive::ChartRecordV1,baseline:&crate::chart_archive::chart_archive_sync::CreatePayload,
        now:impl Fn()->Instant,
    )->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        crate::chart_archive::chart_archive_delete::delete_for_session(paths,keys,session,transport,chart,baseline,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn keep_delete_conflict(&self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,
        chart_id:&str,now:Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        crate::chart_archive::chart_archive_delete::keep_conflict_for_session(paths,keys,session,chart_id,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn update_chart<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,transport:&T,
        original:&crate::chart_archive::ChartRecordV1,baseline:&crate::chart_archive::chart_archive_sync::CreatePayload,
        draft:&crate::chart_archive::chart_archive_update::Draft,now:impl Fn()->Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        crate::chart_archive::chart_archive_update::update_for_session(paths,keys,session,transport,original,baseline,draft,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn retry_update<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,transport:&T,id:&str,now:impl Fn()->Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        crate::chart_archive::chart_archive_update::retry_for_session(paths,keys,session,transport,id,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn keep_update_conflict(&self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,id:&str,now:Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        crate::chart_archive::chart_archive_update::keep_conflict_for_session(paths,keys,session,id,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn reconcile_outbox<T:crate::chart_archive::chart_archive_sync::CreateTransport+crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,keys:&dyn KeyStore,transport:&T,now:impl Fn()->Instant)
        ->Result<crate::chart_archive::chart_archive_reconcile::Report,&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        let mut cursor=self.outbox_cursor.lock().map_err(|_|"unavailable")?;
        let after=cursor.as_ref().and_then(|(profile,id)|if profile==session.profile_ref(){Some(id.as_str())}else{None});
        let pass=crate::chart_archive::chart_archive_reconcile::run_after(paths,keys,session,transport,after,now)?;
        *cursor=pass.next.map(|id|(session.profile_ref().to_owned(),id));
        Ok(pass.report)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn read_form_draft(&self,store:&crate::android_account_form_draft::DraftStore,keys:&dyn KeyStore,now:Instant)
        ->Result<(crate::android_account_form_draft::DraftState,String),crate::android_account_form_draft::DraftError> {
        use crate::android_account_form_draft::DraftError;
        let state=self.state.lock().map_err(|_|DraftError::Unavailable)?;
        let State::Connected(session)=&*state else{return Err(DraftError::Authorization);};
        Ok((store.read(session,keys,now)?,draft_session_binding(session)))
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn commit_form_draft(&self,store:&crate::android_account_form_draft::DraftStore,keys:&dyn KeyStore,
        binding:&str,expected:u64,draft:Option<crate::android_account_form_draft::FormDraft>,now:impl Fn()->Instant)
        ->Result<(crate::android_account_form_draft::DraftState,String),crate::android_account_form_draft::DraftError> {
        use crate::android_account_form_draft::DraftError;
        let state=self.state.lock().map_err(|_|DraftError::Unavailable)?;
        let State::Connected(session)=&*state else{return Err(DraftError::Authorization);};
        if session.remaining_seconds(now())==0 || binding!=draft_session_binding(session) {return Err(DraftError::Authorization);}
        store.provision_key(keys)?;
        Ok((store.commit(session,keys,expected,draft,now)?,binding.to_owned()))
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn import_cached_snapshot<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,archive_keys:&dyn KeyStore,cache:&SnapshotCache,cache_keys:&dyn KeyStore,
        transport:&T,binding:&str,now:impl Fn()->Instant)->Result<crate::chart_archive::chart_archive_inbound::ImportReport,&'static str> {
        // Keep account changes serialized through snapshot read and archive commit.
        // The caller schedules only bounded foreground passes.
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        if binding!=draft_session_binding(session) {return Err("authorization");}
        android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let (_,snapshot)=cache.prepare(session,cache_keys,now()).map_err(|_|"unavailable")?;
        let snapshot=snapshot.ok_or("unavailable")?;
        let mut cursor=self.import_cursor.lock().map_err(|_|"unavailable")?;
        let after=cursor.as_ref().and_then(|(profile,id)|if profile==session.profile_ref(){Some(id.as_str())}else{None});
        let pass=crate::chart_archive::chart_archive_inbound::import_pass(paths,archive_keys,session,&snapshot,transport,after,now)?;
        *cursor=pass.next.map(|id|(session.profile_ref().to_owned(),id));
        Ok(pass.report)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn reconcile_cached_snapshot<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,archive_keys:&dyn KeyStore,cache:&SnapshotCache,cache_keys:&dyn KeyStore,
        transport:&T,protected:Option<&str>,now:impl Fn()->Instant)->Result<crate::chart_archive::chart_archive_inbound::InboundReport,&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let (_,snapshot)=cache.prepare(session,cache_keys,now()).map_err(|_|"unavailable")?;
        let snapshot=snapshot.ok_or("unavailable")?;
        let mut cursor=self.inbound_cursor.lock().map_err(|_|"unavailable")?;
        let after=cursor.as_ref().and_then(|(profile,id)|if profile==session.profile_ref(){Some(id.as_str())}else{None});
        let pass=crate::chart_archive::chart_archive_inbound::run_protected(paths,archive_keys,session,&snapshot,transport,after,protected,now)?;
        *cursor=pass.next.map(|id|(session.profile_ref().to_owned(),id));
        Ok(pass.report)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn keep_missing<T:SessionTransport>(&self,paths:&crate::chart_archive::ArchivePaths,archive_keys:&dyn KeyStore,
        cache:&SnapshotCache,cache_keys:&dyn KeyStore,transport:&T,id:&str,remote_id:&str,now:impl Fn()->Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let (_,snapshot)=cache.prepare(session,cache_keys,now()).map_err(|_|"unavailable")?;
        crate::chart_archive::chart_archive_inbound::keep_missing(paths,archive_keys,session,&snapshot.ok_or("unavailable")?,transport,id,remote_id,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn conflict_view<T:SessionTransport>(&self,paths:&crate::chart_archive::ArchivePaths,archive_keys:&dyn KeyStore,
        cache:&SnapshotCache,cache_keys:&dyn KeyStore,transport:&T,id:&str,now:impl Fn()->Instant)
        ->Result<crate::chart_archive::chart_archive_inbound::ConflictView,&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let (_,snapshot)=cache.prepare(session,cache_keys,now()).map_err(|_|"unavailable")?;
        crate::chart_archive::chart_archive_inbound::conflict_view(paths,archive_keys,session,&snapshot.ok_or("unavailable")?,id,now())
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn accept_remote<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,archive_keys:&dyn KeyStore,cache:&SnapshotCache,cache_keys:&dyn KeyStore,
        transport:&T,id:&str,reviewed:&str,now:impl Fn()->Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let (_,snapshot)=cache.prepare(session,cache_keys,now()).map_err(|_|"unavailable")?;
        crate::chart_archive::chart_archive_inbound::resolve_with_remote(paths,archive_keys,session,&snapshot.ok_or("unavailable")?,transport,id,reviewed,now)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    pub(crate) fn merge_conflict<T:crate::chart_archive::chart_archive_delete::LifecycleTransport+SessionTransport>(
        &self,paths:&crate::chart_archive::ArchivePaths,archive_keys:&dyn KeyStore,cache:&SnapshotCache,cache_keys:&dyn KeyStore,
        transport:&T,id:&str,reviewed:&str,target:&crate::chart_archive::ChartRecordV1,
        payload:&crate::chart_archive::chart_archive_sync::CreatePayload,now:impl Fn()->Instant)->Result<(),&'static str> {
        let state=self.state.lock().map_err(|_|"unavailable")?;
        let State::Connected(session)=&*state else{return Err("authorization");};
        android_connected_session::revalidate(transport,session,&now).map_err(|_|"authorization")?;
        let (_,snapshot)=cache.prepare(session,cache_keys,now()).map_err(|_|"unavailable")?;
        crate::chart_archive::chart_archive_inbound::resolve_with_merge(paths,archive_keys,session,&snapshot.ok_or("unavailable")?,transport,id,reviewed,target,payload,now)
    }
}
/// A session-scoped, non-authorizing fingerprint. It binds delayed draft IPC
/// to the exact native grant and profile without sending either to the UI.
#[cfg(feature = "android-write-sync-experimental")]
fn draft_session_binding(session:&VerifiedSession)->String {
    use sha2::{Digest,Sha256};
    let mut hash=Sha256::new();hash.update(b"virgostars-form-draft-session-v1\0");
    hash.update(session.profile_ref().as_bytes());hash.update(session.bearer().as_bytes());
    let mut value=String::with_capacity(64);
    for byte in hash.finalize() {use std::fmt::Write as _;let _=write!(value,"{byte:02x}");}
    value
}
fn map_refresh(error: RefreshError) -> CoordinatorError {
    match error {
        RefreshError::NoCredential | RefreshError::Invalid => CoordinatorError::Authorization,
        RefreshError::Offline | RefreshError::Uncertain => CoordinatorError::Network,
        RefreshError::Storage => CoordinatorError::Cache,
    }
}
fn map_cache(error: CacheError) -> CoordinatorError {
    match error {
        CacheError::Expired => CoordinatorError::Authorization,
        _ => CoordinatorError::Cache,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android_chart_snapshot::SnapshotResponse;
    use crate::android_connected_session::SessionResponse;
    use crate::android_token_exchange::TokenResponse;
    use crate::archive_keys::{fake::FakeKeyStore, new_key};
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use sha2::{Digest, Sha256};
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use url::{form_urlencoded, Url};
    use zeroize::Zeroizing;

    const CONSENT: &str = "https://example.test/collega-dispositivo";
    const REDIRECT: &str = "https://example.test/virgostars/oauth/callback";
    const PROFILE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    struct Browser {
        url: RefCell<Option<Zeroizing<String>>>,
        fail: bool,
    }
    impl SystemBrowser for Browser {
        fn open(&self, url: &str) -> Result<(), ()> {
            if self.fail {
                return Err(());
            }
            *self.url.borrow_mut() = Some(Zeroizing::new(url.to_owned()));
            Ok(())
        }
    }
    impl Browser {
        fn new() -> Self {
            Self {
                url: RefCell::new(None),
                fail: false,
            }
        }
        fn fields(&self) -> std::collections::HashMap<String, String> {
            let saved = self.url.borrow();
            let parsed = Url::parse(saved.as_ref().unwrap()).unwrap();
            form_urlencoded::parse(parsed.fragment().unwrap().as_bytes())
                .into_owned()
                .collect()
        }
    }
    struct Transport {
        challenge: String,
        profile: &'static str,
        snapshot_sequence: Cell<u64>,
        snapshot_status: Cell<u16>,
        recheck_status: Cell<u16>,
        write_scope: bool,
        session_calls: Cell<usize>,
        reject_recheck: bool,
        profile_changed: bool,
    }
    impl TokenTransport for Transport {
        fn post_form(
            &self,
            _: &str,
            body: &str,
            _: Duration,
            _: usize,
        ) -> Result<TokenResponse, ()> {
            let fields: std::collections::HashMap<_, _> = form_urlencoded::parse(body.as_bytes())
                .into_owned()
                .collect();
            assert_eq!(fields["client_id"], "virgostars-android");
            assert_eq!(fields["redirect_uri"], REDIRECT);
            assert_eq!(fields["code"], "c".repeat(43));
            assert_eq!(
                URL_SAFE_NO_PAD.encode(Sha256::digest(fields["code_verifier"].as_bytes())),
                self.challenge
            );
            let bearer = format!("{}.{}.{}", "a".repeat(45), "b".repeat(45), "c".repeat(45));
            let scope = if self.write_scope {
                "chart_sync:read chart_sync:charts:write"
            } else {
                "chart_sync:read"
            };
            let refresh = if fields.get("persistent").map(String::as_str) == Some("true") {
                format!(r#", "refresh_token":"{}""#, "r".repeat(43))
            } else {
                String::new()
            };
            Ok(TokenResponse{status:200,content_type:"application/json".into(),body:format!(
                r#"{{"access_token":"{bearer}","token_type":"Bearer","expires_in":300,"scope":"{scope}"{refresh}}}"#).into_bytes()})
        }
    }
    impl SessionTransport for Transport {
        fn get_session(
            &self,
            _: &str,
            _: &str,
            _: Duration,
            _: usize,
        ) -> Result<SessionResponse, ()> {
            let n = self.session_calls.get() + 1;
            self.session_calls.set(n);
            if n > 1 && self.reject_recheck {
                return Ok(SessionResponse {
                    status: 401,
                    content_type: String::new(),
                    body: vec![],
                });
            }
            if n > 1 && self.recheck_status.get() != 200 {
                return Ok(SessionResponse {
                    status: self.recheck_status.get(),
                    content_type: String::new(),
                    body: vec![],
                });
            }
            let profile = if n > 1 && self.profile_changed {
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
            } else {
                self.profile
            };
            let scope=if self.write_scope {"chart_sync:read chart_sync:charts:write"} else {"chart_sync:read"};
            Ok(SessionResponse {status:200,content_type:"application/json".into(),body:format!(
                r#"{{"contractVersion":1,"status":"active","scope":"{scope}","profileRef":"{profile}"}}"#).into_bytes()})
        }
    }
    impl SnapshotTransport for Transport {
        fn get_snapshot(
            &self,
            _: &str,
            _: &str,
            _: Duration,
            _: usize,
        ) -> Result<SnapshotResponse, ()> {
            Ok(SnapshotResponse {status:self.snapshot_status.get(),content_type:"application/json".into(),body:format!(
                r#"{{"contractVersion":1,"cursor":{{"epoch":"{}","changeSeq":"{}"}},"charts":[]}}"#,self.profile,self.snapshot_sequence.get()).into_bytes()})
        }
    }
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "vs-login-test-{}-{n}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            if let Ok(entries) = fs::read_dir(&self.0) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|t| t.is_file()) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
    fn keys() -> FakeKeyStore {
        let keys = FakeKeyStore::empty();
        keys.store(&new_key().unwrap()).unwrap();
        keys
    }
    fn start_login(coordinator: &LoginCoordinator, now: Instant) -> (Browser, Transport, String) {
        let browser = Browser::new();
        coordinator.begin(&browser, now).unwrap();
        let fields = browser.fields();
        assert_eq!(fields["client_id"], "virgostars-android");
        assert!(!fields.contains_key("request_charts_write"));
        let callback = format!(
            "{REDIRECT}?code={}&state={}",
            "c".repeat(43),
            fields["state"]
        );
        let transport = Transport {
            challenge: fields["code_challenge"].clone(),
            profile: PROFILE,
            snapshot_sequence: Cell::new(42),
            snapshot_status: Cell::new(200),
            recheck_status: Cell::new(200),
            write_scope: false,
            session_calls: Cell::new(0),
            reject_recheck: false,
            profile_changed: false,
        };
        (browser, transport, callback)
    }

    #[cfg(feature = "android-write-sync-experimental")]
    #[test]
    fn form_drafts_follow_only_the_current_verified_session() {
        use crate::android_account_form_draft::{DraftError,DraftStore,FormDraft};
        use crate::android_token_exchange::UnverifiedGrant;
        const OTHER:&str="bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let fixture=Fixture::new();let store=DraftStore::in_native_directory(&fixture.0);let keys=FakeKeyStore::empty();
        let now=Instant::now();let coordinator=LoginCoordinator::new_persistent(CONSENT,REDIRECT);
        assert!(matches!(coordinator.read_form_draft(&store,&keys,now),Err(DraftError::Authorization)));
        let mut server=Transport{challenge:String::new(),profile:PROFILE,snapshot_sequence:Cell::new(1),snapshot_status:Cell::new(200),
            recheck_status:Cell::new(200),write_scope:false,session_calls:Cell::new(0),reject_recheck:false,profile_changed:false};
        let grant=||UnverifiedGrant::synthetic(TokenScope::Read,now+Duration::from_secs(60));
        let first=android_connected_session::verify(&server,grant(),||now).ok().unwrap();
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(first));
        let draft:FormDraft=serde_json::from_value(serde_json::json!({"sourceChartId":"11111111-1111-4111-8111-111111111111",
            "name":"Synthetic","utc":"2001-02-","timeZone":"UTC","occurrence":"","latitude":"0","longitude":"0","placeQuery":"","place":null})).unwrap();
        let (_,binding)=coordinator.read_form_draft(&store,&keys,now).unwrap();
        coordinator.commit_form_draft(&store,&keys,&binding,0,Some(draft.clone()),||now).unwrap();
        server.profile=OTHER;let other=android_connected_session::verify(&server,grant(),||now).ok().unwrap();
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(other));
        assert!(matches!(coordinator.commit_form_draft(&store,&keys,&binding,0,Some(draft),||now),Err(DraftError::Authorization)));
        assert_eq!(serde_json::to_value(coordinator.read_form_draft(&store,&keys,now).unwrap().0).unwrap()["revision"],0);
        server.profile=PROFILE;let restored=android_connected_session::verify(&server,grant(),||now).ok().unwrap();
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(restored));
        let saved=serde_json::to_value(coordinator.read_form_draft(&store,&keys,now).unwrap().0).unwrap();assert_eq!(saved["draft"]["name"],"Synthetic");
        assert!(matches!(coordinator.read_form_draft(&store,&keys,now+Duration::from_secs(61)),Err(DraftError::Authorization)));
        *coordinator.state.lock().unwrap()=State::DisconnectPending;
        assert!(matches!(coordinator.read_form_draft(&store,&keys,now),Err(DraftError::Authorization)));
    }

    #[cfg(feature = "android-write-sync-experimental")]
    #[test]
    fn import_cursor_is_bound_to_the_verified_profile_and_resumes_safely() {
        use crate::android_chart_snapshot::VerifiedSnapshot;
        use crate::android_token_exchange::UnverifiedGrant;
        use crate::chart_archive::ArchivePaths;
        use crate::chart_archive::chart_archive_delete::{LifecycleResponse,LifecycleTransport};
        struct Server {profile:Cell<&'static str>}
        impl SessionTransport for Server {
            fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<SessionResponse,()> {
                Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                    r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read chart_sync:charts:write","profileRef":"{}"}}"#,self.profile.get()).into_bytes()})
            }
        }
        impl LifecycleTransport for Server {
            fn post_lifecycle(&self,_:&str,_:&str,body:&str,_:Duration,_:usize)->Result<LifecycleResponse,()> {
                let request:serde_json::Value=serde_json::from_str(body).unwrap();let id=request["syncId"].as_str().unwrap();
                Ok(LifecycleResponse{status:200,content_type:"application/json".into(),body:format!(
                    r#"{{"contractVersion":1,"syncId":"{id}","chartToken":"{}"}}"#,"a".repeat(64)).into_bytes()})
            }
        }
        fn snapshot(profile:&str,ids:&[&str])->VerifiedSnapshot {
            let charts:Vec<_>=ids.iter().map(|id|serde_json::json!({"contractVersion":1,"syncId":id,"name":"Synthetic","kind":"unclassified",
                "birth":{"localDate":"2001-02-03","localTime":"04:05:06","timeUnknown":false,"timeZoneIana":"UTC","resolvedInstantUtc":null,"utcOffsetSeconds":null},
                "place":{"mode":"manual","label":"","cityRef":null,"latitudeMicrodegrees":0,"longitudeMicrodegrees":0},"sex":null,"groups":[],"notes":null,"isAccountChart":false,
                "revision":1,"updatedAt":"2026-11-20T12:00:00.000Z"})).collect();
            let body=serde_json::json!({"contractVersion":1,"cursor":{"epoch":profile,"changeSeq":"5"},"charts":charts});
            VerifiedSnapshot::from_cached(profile,Zeroizing::new(serde_json::to_vec(&body).unwrap())).ok().unwrap()
        }
        const OTHER:&str="bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let ids=["11111111-1111-4111-8111-111111111111","22222222-2222-4222-8222-222222222222",
            "33333333-3333-4333-8333-333333333333","44444444-4444-4444-8444-444444444444"];
        let fixture=Fixture::new();let paths=ArchivePaths::in_folder(&fixture.0);let archive_keys=FakeKeyStore::empty();
        let cache=SnapshotCache::in_native_directory(&fixture.0);let cache_keys=FakeKeyStore::empty();cache.provision_key(&cache_keys).unwrap();
        let now=Instant::now();let server=Server{profile:Cell::new(PROFILE)};
        let grant=||UnverifiedGrant::synthetic(TokenScope::ReadAndChartWrite,now+Duration::from_secs(60));
        let first=android_connected_session::verify(&server,grant(),||now).ok().unwrap();
        let (baseline,_)=cache.prepare(&first,&cache_keys,now).unwrap();cache.commit(&first,&cache_keys,baseline,snapshot(PROFILE,&ids),||now).unwrap();
        let coordinator=LoginCoordinator::new_persistent(CONSENT,REDIRECT);
        let first_binding=draft_session_binding(&first);
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(first));
        let first_report=coordinator.import_cached_snapshot(&paths,&archive_keys,&cache,&cache_keys,&server,&first_binding,||now).unwrap();
        let first_json=serde_json::to_value(first_report).unwrap();assert_eq!(first_json["imported"].as_array().unwrap().len(),3);assert_eq!(first_json["more"],true);
        server.profile.set(OTHER);
        let second=android_connected_session::verify(&server,grant(),||now).ok().unwrap();
        let (baseline,_)=cache.prepare(&second,&cache_keys,now).unwrap();cache.commit(&second,&cache_keys,baseline,snapshot(OTHER,&ids[..1]),||now).unwrap();
        let second_binding=draft_session_binding(&second);
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(second));
        assert!(matches!(coordinator.import_cached_snapshot(&paths,&archive_keys,&cache,&cache_keys,&server,&first_binding,||now),Err("authorization")));
        let other_report=coordinator.import_cached_snapshot(&paths,&archive_keys,&cache,&cache_keys,&server,&second_binding,||now).unwrap();
        assert_eq!(serde_json::to_value(other_report).unwrap()["imported"].as_array().unwrap().len(),1);
        server.profile.set(PROFILE);
        let restored=android_connected_session::verify(&server,grant(),||now).ok().unwrap();
        let restored_binding=draft_session_binding(&restored);
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(restored));
        let last=coordinator.import_cached_snapshot(&paths,&archive_keys,&cache,&cache_keys,&server,&restored_binding,||now).unwrap();
        assert_eq!(serde_json::to_value(last).unwrap()["imported"].as_array().unwrap().len(),1);
    }

    #[cfg(feature = "android-write-sync-experimental")]
    #[test]
    fn archive_profile_comes_from_live_native_session_and_expires() {
        use crate::chart_archive::{self,ArchivePaths,ArchiveRequestV1,ChartRecordV1};
        use crate::android_token_exchange::UnverifiedGrant;
        let fixture=Fixture::new();let paths=ArchivePaths::in_folder(&fixture.0);let keys=FakeKeyStore::empty();
        let id="11111111-1111-4111-8111-111111111111";
        let chart=ChartRecordV1{id:id.into(),name:"Synthetic".into(),utc_iso:"2001-02-03T04:05:06.000Z".into(),time_zone:"UTC".into(),lat_micro:0,lng_micro:0,place_name:String::new()};
        let save=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(chart),id:None};
        assert_eq!(chart_archive::handle(&paths,&keys,&save,1).status,"ok");chart_archive::test_mark_owned(&paths,&keys,id,PROFILE);
        let list=ArchiveRequestV1{protocol_version:1,operation:"list".into(),chart:None,id:None};
        let now=Instant::now();let coordinator=LoginCoordinator::new_persistent(CONSENT,REDIRECT);
        assert!(coordinator.archive_for_current_profile(&paths,&keys,&list,1,now).unwrap().charts.unwrap().is_empty());
        let mut server=Transport{challenge:String::new(),profile:PROFILE,snapshot_sequence:Cell::new(1),snapshot_status:Cell::new(200),
            recheck_status:Cell::new(200),write_scope:false,session_calls:Cell::new(0),reject_recheck:false,profile_changed:false};
        let session=android_connected_session::verify(&server,UnverifiedGrant::synthetic(TokenScope::Read,now+Duration::from_secs(60)),||now).ok().unwrap();
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(session));
        assert_eq!(coordinator.archive_for_current_profile(&paths,&keys,&list,1,now).unwrap().charts.unwrap().len(),1);
        assert!(coordinator.archive_for_current_profile(&paths,&keys,&list,1,now+Duration::from_secs(61)).unwrap().charts.unwrap().is_empty());
        server.profile="bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        let other=android_connected_session::verify(&server,UnverifiedGrant::synthetic(TokenScope::Read,now+Duration::from_secs(60)),||now).ok().unwrap();
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(other));
        assert!(coordinator.archive_for_current_profile(&paths,&keys,&list,1,now).unwrap().charts.unwrap().is_empty());
        assert_eq!(coordinator.archive_for_current_profile(&paths,&keys,&save,1,now).unwrap().status,"not_found");
        *coordinator.state.lock().unwrap()=State::DisconnectPending;
        assert!(coordinator.archive_for_current_profile(&paths,&keys,&list,1,now).unwrap().charts.unwrap().is_empty());
        *coordinator.state.lock().unwrap()=State::Idle;
        assert!(coordinator.archive_for_current_profile(&paths,&keys,&list,1,now).unwrap().charts.unwrap().is_empty());
    }

    #[cfg(feature = "android-write-sync-experimental")]
    #[test]
    fn coordinator_retries_original_persisted_creation_after_lost_response() {
        use crate::android_token_exchange::UnverifiedGrant;
        use crate::chart_archive::{self,ArchivePaths,ArchiveRequestV1,ChartRecordV1};
        use crate::chart_archive::chart_archive_sync::{CreatePayload,CreateResponse,CreateTransport};
        struct Server { bodies:RefCell<Vec<String>> }
        impl SessionTransport for Server {
            fn get_session(&self,_:&str,_:&str,_:Duration,_:usize)->Result<SessionResponse,()> {
                Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                    r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read chart_sync:charts:write","profileRef":"{PROFILE}"}}"#).into_bytes()})
            }
        }
        impl CreateTransport for Server {
            fn post_create(&self,_:&str,_:&str,body:&str,_:Duration,_:usize)->Result<CreateResponse,()> {
                let mut sent=self.bodies.borrow_mut(); sent.push(body.to_owned());
                if sent.len()==1 { return Err(()); }
                Ok(CreateResponse{status:200,content_type:"application/json".into(),
                    body:br#"{"contractVersion":1,"status":"replayed","syncId":"bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb","revision":"1"}"#.to_vec()})
            }
        }
        let fixture=Fixture::new(); let paths=ArchivePaths::in_folder(&fixture.0); let keys=FakeKeyStore::empty();
        let chart=ChartRecordV1{id:"11111111-1111-4111-8111-111111111111".into(),name:"Fictional".into(),utc_iso:"2001-02-03T04:05:06.000Z".into(),
            time_zone:"UTC".into(),lat_micro:0,lng_micro:0,place_name:String::new()};
        let save=ArchiveRequestV1{protocol_version:1,operation:"save".into(),chart:Some(chart.clone()),id:None};
        assert_eq!(chart_archive::handle(&paths,&keys,&save,123).status,"ok");
        let payload=|mutation:&str| -> CreatePayload { serde_json::from_value(serde_json::json!({"mutationId":mutation,"name":"Fictional",
            "localDate":"2001-02-03","localTime":"04:05:06","timeUnknown":false,"utcIso":"2001-02-03T04:05:06.000Z",
            "timeZone":"UTC","latMicro":0,"lngMicro":0,"placeName":"","groups":[]})).unwrap() };
        let server=Server{bodies:RefCell::new(vec![])}; let now=Instant::now();
        let session=android_connected_session::verify(&server,UnverifiedGrant::synthetic(TokenScope::ReadAndChartWrite,now+Duration::from_secs(60)),||now).ok().unwrap();
        let coordinator=LoginCoordinator::new_persistent(CONSENT,REDIRECT);
        *coordinator.state.lock().unwrap()=State::Connected(Arc::new(session));
        assert!(coordinator.can_create_chart(now));
        assert_eq!(coordinator.create_chart(&paths,&keys,&server,&chart,&payload("22222222-2222-4222-8222-222222222222"),||now),Err("sync_unconfirmed"));
        assert_eq!(coordinator.create_chart(&paths,&keys,&server,&chart,&payload("33333333-3333-4333-8333-333333333333"),||now),Ok(()));
        let sent=server.bodies.borrow(); assert_eq!(sent.len(),2); assert_eq!(sent[0],sent[1]);
        assert!(sent[1].contains("22222222-2222-4222-8222-222222222222"));
        assert_eq!(chart_archive::handle(&paths,&keys,&save,124).status,"sync_locked");
    }

    #[cfg(feature = "android-write-sync-experimental")]
    #[test]
    fn persistent_login_requests_create_and_verifies_the_approved_write_scope() {
        use crate::android_refresh_store::EncryptedRefreshStore;
        let now=Instant::now(); let fixture=Fixture::new(); let keys=FakeKeyStore::empty();
        let store=EncryptedRefreshStore::new(&fixture.0,&keys); store.provision_key().unwrap();
        let coordinator=LoginCoordinator::new_persistent(CONSENT,REDIRECT); let browser=Browser::new();
        coordinator.begin_persistent(&browser,&store,now).unwrap();
        let fields=browser.fields(); assert_eq!(fields.get("request_charts_write").map(String::as_str),Some("true"));
        let callback=format!("{REDIRECT}?code={}&state={}","c".repeat(43),fields["state"]);
        let server=Transport{challenge:fields["code_challenge"].clone(),profile:PROFILE,snapshot_sequence:Cell::new(1),
            snapshot_status:Cell::new(200),recheck_status:Cell::new(200),write_scope:true,session_calls:Cell::new(0),reject_recheck:false,profile_changed:false};
        coordinator.accept_persistent(&callback,&store,&server,||now).unwrap();
        assert!(coordinator.can_create_chart(now));
        assert!(!coordinator.can_create_chart(now+Duration::from_secs(300)));
    }

    #[test]
    fn busy_begin_never_discards_a_pending_callback() {
        let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
        let browser = Browser::new();
        let now = Instant::now();
        let calls = Cell::new(0);
        coordinator
            .begin_after(&browser, now, || {
                calls.set(calls.get() + 1);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            coordinator.begin_after(&browser, now, || {
                calls.set(calls.get() + 1);
                Ok(())
            }),
            Err(CoordinatorError::Busy)
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(coordinator.status(now).unwrap(), LoginStatus::Pending);
    }
    #[test]
    fn persistent_coordinator_serializes_login_resume_and_revocation() {
        use crate::android_refresh_cycle::{
            Credential, CredentialStore, RefreshTransport, RevokeTransport, TransportFailure,
        };
        use crate::android_refresh_store::EncryptedRefreshStore;
        use crate::android_token_exchange::{TokenScope, UnverifiedGrant};
        struct Remote {
            now: Instant,
            fail: Cell<bool>,
            revoked: Cell<usize>,
        }
        impl RefreshTransport for Remote {
            fn refresh_and_verify(
                &self,
                token: &str,
            ) -> Result<(VerifiedSession, Credential), TransportFailure> {
                assert_eq!(token, "r".repeat(43));
                struct Session;
                impl SessionTransport for Session {
                    fn get_session(
                        &self,
                        _: &str,
                        _: &str,
                        _: Duration,
                        _: usize,
                    ) -> Result<SessionResponse, ()> {
                        Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                            r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"{PROFILE}"}}"#).into_bytes()})
                    }
                }
                let grant = UnverifiedGrant::synthetic(
                    TokenScope::Read,
                    self.now + Duration::from_secs(300),
                );
                let session = android_connected_session::verify(&Session, grant, || self.now)
                    .map_err(|_| TransportFailure::Invalid)?;
                Ok((session, Credential::ready(PROFILE, "s".repeat(43)).unwrap()))
            }
        }
        impl RevokeTransport for Remote {
            fn revoke(&self, token: &str) -> Result<(), ()> {
                assert_eq!(token, "s".repeat(43));
                self.revoked.set(self.revoked.get() + 1);
                if self.fail.get() {
                    Err(())
                } else {
                    Ok(())
                }
            }
        }
        let now = Instant::now();
        let fixture = Fixture::new();
        let key = FakeKeyStore::empty();
        let store = EncryptedRefreshStore::new(&fixture.0, &key);
        store.provision_key().unwrap();
        let coordinator = LoginCoordinator::new_persistent(CONSENT, REDIRECT);
        let browser = Browser::new();
        let prepared = Cell::new(0);
        coordinator
            .begin_persistent_after(&browser, &store, now, || {
                prepared.set(prepared.get() + 1);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            coordinator.begin_persistent_after(&browser, &store, now, || {
                prepared.set(prepared.get() + 1);
                Ok(())
            }),
            Err(CoordinatorError::Busy)
        );
        assert_eq!(prepared.get(), 1);
        let fields = browser.fields();
        let callback = format!(
            "{REDIRECT}?code={}&state={}",
            "c".repeat(43),
            fields["state"]
        );
        let server = Transport {
            challenge: fields["code_challenge"].clone(),
            profile: PROFILE,
            snapshot_sequence: Cell::new(1),
            snapshot_status: Cell::new(200),
            recheck_status: Cell::new(200),
            write_scope: false,
            session_calls: Cell::new(0),
            reject_recheck: false,
            profile_changed: false,
        };
        coordinator
            .accept_persistent(&callback, &store, &server, || now)
            .unwrap();
        assert_eq!(
            coordinator.persistent_status(&store, now).unwrap(),
            PersistentStatus::Connected
        );
        assert_eq!(coordinator.status(now).unwrap(), LoginStatus::Connected);
        assert_eq!(
            coordinator.clear_local_session(),
            Err(CoordinatorError::Unavailable)
        );
        assert_eq!(store.load().unwrap().unwrap().token(), "r".repeat(43));
        assert_eq!(
            coordinator
                .persistent_status(&store, now + Duration::from_secs(301))
                .unwrap(),
            PersistentStatus::ResumeAvailable
        );
        drop(coordinator);
        let coordinator = LoginCoordinator::new_persistent(CONSENT, REDIRECT);
        assert_eq!(
            coordinator.persistent_status(&store, now).unwrap(),
            PersistentStatus::ResumeAvailable
        );
        let remote = Remote {
            now,
            fail: Cell::new(true),
            revoked: Cell::new(0),
        };
        coordinator
            .resume_persistent(&store, &remote, || now)
            .unwrap();
        assert_eq!(store.load().unwrap().unwrap().token(), "s".repeat(43));
        assert_eq!(
            coordinator.disconnect_persistent(&store, &remote),
            Err(CoordinatorError::Network)
        );
        assert_eq!(coordinator.status(now).unwrap(), LoginStatus::Idle);
        assert!(store.load().unwrap().unwrap().revoke_pending());
        assert_eq!(
            coordinator.persistent_status(&store, now).unwrap(),
            PersistentStatus::RecoveryRequired
        );
        assert_eq!(
            coordinator.begin_persistent(&Browser::new(), &store, now),
            Err(CoordinatorError::Busy)
        );
        assert_eq!(
            coordinator.resume_persistent(&store, &remote, || now),
            Err(CoordinatorError::Busy)
        );
        remote.fail.set(false);
        coordinator.disconnect_persistent(&store, &remote).unwrap();
        assert!(store.load().unwrap().is_none());
        assert_eq!(
            coordinator.persistent_status(&store, now).unwrap(),
            PersistentStatus::Idle
        );
        assert_eq!(remote.revoked.get(), 2);
    }
    #[test]
    fn interrupted_refresh_requires_revocation_after_process_restart() {
        use crate::android_refresh_cycle::{
            Credential, CredentialStore, RefreshTransport, TransportFailure,
        };
        use crate::android_refresh_store::EncryptedRefreshStore;
        struct Never;
        impl RefreshTransport for Never {
            fn refresh_and_verify(
                &self,
                _: &str,
            ) -> Result<(VerifiedSession, Credential), TransportFailure> {
                panic!("an interrupted token must never be replayed")
            }
        }
        let fixture = Fixture::new();
        let key = FakeKeyStore::empty();
        let store = EncryptedRefreshStore::new(&fixture.0, &key);
        store.provision_key().unwrap();
        let mut bytes = Credential::ready(PROFILE, "r".repeat(43)).unwrap().encode();
        bytes[1] = 2;
        store.store(&Credential::decode(&bytes).unwrap()).unwrap();
        let coordinator = LoginCoordinator::new_persistent(CONSENT, REDIRECT);
        let now = Instant::now();
        assert_eq!(
            coordinator.persistent_status(&store, now).unwrap(),
            PersistentStatus::RecoveryRequired
        );
        assert_eq!(
            coordinator.resume_persistent(&store, &Never, || now),
            Err(CoordinatorError::Network)
        );
        assert!(store.load().unwrap().unwrap().in_flight());
    }
    #[test]
    fn disconnect_waits_for_inflight_resume_and_cannot_restore_the_session() {
        use crate::android_refresh_cycle::{
            Credential, CredentialStore, RefreshTransport, RevokeTransport, TransportFailure,
        };
        use crate::android_token_exchange::{TokenScope, UnverifiedGrant};
        use std::sync::mpsc;
        use std::thread;
        struct Store(Mutex<Option<Zeroizing<Vec<u8>>>>);
        impl CredentialStore for Store {
            fn load(&self) -> Result<Option<Credential>, ()> {
                self.0
                    .lock()
                    .map_err(|_| ())?
                    .as_ref()
                    .map(|v| Credential::decode(v))
                    .transpose()
            }
            fn store(&self, value: &Credential) -> Result<(), ()> {
                *self.0.lock().map_err(|_| ())? = Some(value.encode());
                Ok(())
            }
            fn delete(&self) -> Result<(), ()> {
                *self.0.lock().map_err(|_| ())? = None;
                Ok(())
            }
        }
        struct Remote {
            started: mpsc::Sender<()>,
            release: Mutex<mpsc::Receiver<()>>,
            now: Instant,
        }
        impl RefreshTransport for Remote {
            fn refresh_and_verify(
                &self,
                _: &str,
            ) -> Result<(VerifiedSession, Credential), TransportFailure> {
                self.started.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
                struct Session;
                impl SessionTransport for Session {
                    fn get_session(
                        &self,
                        _: &str,
                        _: &str,
                        _: Duration,
                        _: usize,
                    ) -> Result<SessionResponse, ()> {
                        Ok(SessionResponse{status:200,content_type:"application/json".into(),body:format!(
                            r#"{{"contractVersion":1,"status":"active","scope":"chart_sync:read","profileRef":"{PROFILE}"}}"#).into_bytes()})
                    }
                }
                let grant = UnverifiedGrant::synthetic(
                    TokenScope::Read,
                    self.now + Duration::from_secs(300),
                );
                let session = android_connected_session::verify(&Session, grant, || self.now)
                    .map_err(|_| TransportFailure::Invalid)?;
                Ok((session, Credential::ready(PROFILE, "s".repeat(43)).unwrap()))
            }
        }
        impl RevokeTransport for Remote {
            fn revoke(&self, token: &str) -> Result<(), ()> {
                assert_eq!(token, "s".repeat(43));
                Ok(())
            }
        }
        let now = Instant::now();
        let store = Arc::new(Store(Mutex::new(Some(
            Credential::ready(PROFILE, "r".repeat(43)).unwrap().encode(),
        ))));
        let coordinator = Arc::new(LoginCoordinator::new_persistent(CONSENT, REDIRECT));
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let remote = Arc::new(Remote {
            started: started_tx,
            release: Mutex::new(release_rx),
            now,
        });
        let (c, s, r) = (coordinator.clone(), store.clone(), remote.clone());
        let resume = thread::spawn(move || c.resume_persistent(&*s, &*r, || now));
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let (c, s, r) = (coordinator.clone(), store.clone(), remote.clone());
        let (logout_started_tx, logout_started_rx) = mpsc::channel();
        let (logout_done_tx, logout_done_rx) = mpsc::channel();
        let logout = thread::spawn(move || {
            logout_started_tx.send(()).unwrap();
            let result = c.disconnect_persistent(&*s, &*r);
            logout_done_tx.send(()).unwrap();
            result
        });
        logout_started_rx
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        assert!(matches!(
            logout_done_rx.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        release_tx.send(()).unwrap();
        resume.join().unwrap().unwrap();
        logout.join().unwrap().unwrap();
        assert_eq!(coordinator.status(now).unwrap(), LoginStatus::Idle);
        assert!(store.load().unwrap().is_none());
    }
    #[test]
    fn failed_logout_marker_blocks_restart_in_the_current_process() {
        use crate::android_refresh_cycle::{Credential, CredentialStore, RevokeTransport};
        struct Store {
            value: RefCell<Option<Zeroizing<Vec<u8>>>>,
            fail: Cell<bool>,
        }
        impl CredentialStore for Store {
            fn load(&self) -> Result<Option<Credential>, ()> {
                self.value
                    .borrow()
                    .as_ref()
                    .map(|v| Credential::decode(v))
                    .transpose()
            }
            fn store(&self, value: &Credential) -> Result<(), ()> {
                if self.fail.get() {
                    return Err(());
                }
                *self.value.borrow_mut() = Some(value.encode());
                Ok(())
            }
            fn delete(&self) -> Result<(), ()> {
                *self.value.borrow_mut() = None;
                Ok(())
            }
        }
        struct Revoke(Cell<usize>);
        impl RevokeTransport for Revoke {
            fn revoke(&self, _: &str) -> Result<(), ()> {
                self.0.set(self.0.get() + 1);
                Ok(())
            }
        }
        let store = Store {
            value: RefCell::new(Some(
                Credential::ready(PROFILE, "r".repeat(43)).unwrap().encode(),
            )),
            fail: Cell::new(true),
        };
        let coordinator = LoginCoordinator::new_persistent(CONSENT, REDIRECT);
        let remote = Revoke(Cell::new(0));
        assert_eq!(
            coordinator.disconnect_persistent(&store, &remote),
            Err(CoordinatorError::Cache)
        );
        assert_eq!(
            coordinator.begin_persistent(&Browser::new(), &store, Instant::now()),
            Err(CoordinatorError::Busy)
        );
        assert_eq!(remote.0.get(), 0);
        store.fail.set(false);
        coordinator.disconnect_persistent(&store, &remote).unwrap();
        assert!(store.load().unwrap().is_none());
        assert_eq!(remote.0.get(), 1);
    }
    #[test]
    fn read_only_login_rejects_a_broader_grant() {
        let now = Instant::now();
        let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
        let (_, mut transport, callback) = start_login(&coordinator, now);
        transport.write_scope = true;
        assert_eq!(
            coordinator.accept(&callback, &transport, || now),
            Err(CoordinatorError::Authorization)
        );
        assert_eq!(transport.session_calls.get(), 0);
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Idle));
    }

    #[test]
    fn switching_accounts_keeps_both_cached_snapshots_bound_to_their_profiles() {
        let now = Instant::now();
        let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
        let fixture = Fixture::new();
        let cache = SnapshotCache::in_native_directory(&fixture.0);
        let keys = keys();
        let (_, transport_a, callback_a) = start_login(&coordinator, now);
        coordinator
            .accept(&callback_a, &transport_a, || now)
            .unwrap();
        coordinator
            .synchronize(&transport_a, &cache, &keys, || now)
            .unwrap();
        coordinator.clear_local_session().unwrap();
        let (_, mut transport_b, callback_b) = start_login(&coordinator, now);
        transport_b.profile = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        coordinator
            .accept(&callback_b, &transport_b, || now)
            .unwrap();
        let state = coordinator.state.lock().unwrap();
        let State::Connected(session) = &*state else {
            panic!("missing second session");
        };
        assert!(cache.prepare(session, &keys, now).unwrap().1.is_none());
        drop(state);
        coordinator
            .synchronize(&transport_b, &cache, &keys, || now)
            .unwrap();
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 2);
        let state = coordinator.state.lock().unwrap();
        let State::Connected(session) = &*state else {
            panic!("missing second session");
        };
        assert_eq!(
            cache
                .prepare(session, &keys, now)
                .unwrap()
                .1
                .unwrap()
                .profile_ref(),
            transport_b.profile
        );
    }

    #[test]
    fn signout_during_download_prevents_commit_and_does_not_block_on_network() {
        use std::sync::mpsc;
        use std::thread;
        struct Blocking {
            inner: Transport,
            ready: mpsc::Sender<()>,
            release: mpsc::Receiver<()>,
        }
        impl SessionTransport for Blocking {
            fn get_session(
                &self,
                endpoint: &str,
                bearer: &str,
                timeout: Duration,
                max: usize,
            ) -> Result<SessionResponse, ()> {
                self.inner.get_session(endpoint, bearer, timeout, max)
            }
        }
        impl SnapshotTransport for Blocking {
            fn get_snapshot(
                &self,
                endpoint: &str,
                bearer: &str,
                timeout: Duration,
                max: usize,
            ) -> Result<SnapshotResponse, ()> {
                self.ready.send(()).map_err(|_| ())?;
                self.release
                    .recv_timeout(Duration::from_secs(3))
                    .map_err(|_| ())?;
                self.inner.get_snapshot(endpoint, bearer, timeout, max)
            }
        }
        let now = Instant::now();
        let coordinator = Arc::new(LoginCoordinator::new(CONSENT, REDIRECT));
        let (_, transport, callback) = start_login(&coordinator, now);
        coordinator.accept(&callback, &transport, || now).unwrap();
        let fixture = Fixture::new();
        let folder = fixture.0.clone();
        let keys = keys();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let worker = Arc::clone(&coordinator);
        let task = thread::spawn(move || {
            worker.synchronize(
                &Blocking {
                    inner: transport,
                    ready: ready_tx,
                    release: release_rx,
                },
                &SnapshotCache::in_native_directory(&folder),
                &keys,
                || now,
            )
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let (clear_tx, clear_rx) = mpsc::channel();
        let clearer = Arc::clone(&coordinator);
        let clear = thread::spawn(move || {
            let _ = clear_tx.send(clearer.clear_local_session());
        });
        let cleared = clear_rx.recv_timeout(Duration::from_secs(1));
        if cleared.is_err() {
            let _ = release_tx.send(());
            let _ = task.join();
            panic!("signout blocked on network");
        }
        assert_eq!(cleared.unwrap(), Ok(()));
        clear.join().unwrap();
        let (_, mut second, callback) = start_login(&coordinator, now);
        second.profile = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
        coordinator.accept(&callback, &second, || now).unwrap();
        release_tx.send(()).unwrap();
        assert!(matches!(
            task.join().unwrap(),
            Err(CoordinatorError::Authorization)
        ));
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Connected));
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
    }

    #[test]
    fn pkce_session_and_encrypted_snapshot_work_together_with_synthetic_transport() {
        let now = Instant::now();
        let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
        let (_browser, transport, callback) = start_login(&coordinator, now);
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Pending));
        assert_eq!(
            coordinator.accept("https://foreign.test/callback?code=bad", &transport, || now),
            Err(CoordinatorError::InvalidCallback)
        );
        coordinator.accept(&callback, &transport, || now).unwrap();
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Connected));
        assert_eq!(
            coordinator.accept(&callback, &transport, || now),
            Err(CoordinatorError::InvalidCallback)
        );
        let fixture = Fixture::new();
        let cache = SnapshotCache::in_native_directory(&fixture.0);
        let keys = keys();
        coordinator
            .synchronize(&transport, &cache, &keys, || now)
            .unwrap();
        assert_eq!(transport.session_calls.get(), 2); // initial login and post-download recheck
        let state = coordinator.state.lock().unwrap();
        let State::Connected(session) = &*state else {
            panic!("no synthetic session");
        };
        let saved = cache.prepare(session, &keys, now).unwrap().1.unwrap();
        assert_eq!(saved.profile_ref(), PROFILE);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(saved.json()).unwrap()["cursor"]
                ["changeSeq"],
            "42"
        );
        drop(state);
        let entry = fs::read_dir(&fixture.0).unwrap().next().unwrap().unwrap();
        let ciphertext = fs::read(entry.path()).unwrap();
        assert!(!ciphertext
            .windows(PROFILE.len())
            .any(|v| v == PROFILE.as_bytes()));
        coordinator.clear_local_session().unwrap();
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Idle));
        assert!(matches!(
            coordinator.synchronize(&transport, &cache, &keys, || now),
            Err(CoordinatorError::Authorization)
        ));
    }
    #[test]
    fn older_server_snapshot_is_not_reported_as_a_successful_sync() {
        let now = Instant::now();
        let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
        let (_, transport, callback) = start_login(&coordinator, now);
        coordinator.accept(&callback, &transport, || now).unwrap();
        let fixture = Fixture::new();
        let cache = SnapshotCache::in_native_directory(&fixture.0);
        let keys = keys();
        coordinator
            .synchronize(&transport, &cache, &keys, || now)
            .unwrap();
        transport.snapshot_sequence.set(41);
        assert!(matches!(
            coordinator.synchronize(&transport, &cache, &keys, || now),
            Err(CoordinatorError::Cache)
        ));
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Connected));
        let state = coordinator.state.lock().unwrap();
        let State::Connected(session) = &*state else {
            panic!("no synthetic session");
        };
        assert_eq!(
            cache
                .prepare(session, &keys, now)
                .unwrap()
                .1
                .unwrap()
                .change_seq(),
            42
        );
    }
    #[test]
    fn transient_server_errors_preserve_session_and_cached_snapshot() {
        for status in [408, 429, 500, 503] {
            for fail_recheck in [false, true] {
                let now = Instant::now();
                let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
                let (_, transport, callback) = start_login(&coordinator, now);
                coordinator.accept(&callback, &transport, || now).unwrap();
                let fixture = Fixture::new();
                let cache = SnapshotCache::in_native_directory(&fixture.0);
                let keys = keys();
                coordinator
                    .synchronize(&transport, &cache, &keys, || now)
                    .unwrap();
                if fail_recheck {
                    transport.recheck_status.set(status);
                } else {
                    transport.snapshot_status.set(status);
                }
                transport.snapshot_sequence.set(43);
                assert!(matches!(
                    coordinator.synchronize(&transport, &cache, &keys, || now),
                    Err(CoordinatorError::Network)
                ));
                assert_eq!(coordinator.status(now), Ok(LoginStatus::Connected));
                let state = coordinator.state.lock().unwrap();
                let State::Connected(session) = &*state else {
                    panic!("no synthetic session");
                };
                assert_eq!(
                    cache
                        .prepare(session, &keys, now)
                        .unwrap()
                        .1
                        .unwrap()
                        .change_seq(),
                    42
                );
            }
        }
    }
    #[test]
    fn revoked_or_changed_account_after_download_cannot_write_the_cache() {
        for changed in [false, true] {
            let now = Instant::now();
            let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
            let (_browser, mut transport, callback) = start_login(&coordinator, now);
            coordinator.accept(&callback, &transport, || now).unwrap();
            transport.reject_recheck = !changed;
            transport.profile_changed = changed;
            let fixture = Fixture::new();
            let cache = SnapshotCache::in_native_directory(&fixture.0);
            let keys = keys();
            assert!(matches!(
                coordinator.synchronize(&transport, &cache, &keys, || now),
                Err(CoordinatorError::Authorization)
            ));
            assert_eq!(coordinator.status(now), Ok(LoginStatus::Idle));
            assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0);
        }
    }
    #[test]
    fn cancel_denial_and_expiry_do_not_leave_a_connected_account() {
        let now = Instant::now();
        let coordinator = LoginCoordinator::new(CONSENT, REDIRECT);
        let (browser, transport, _) = start_login(&coordinator, now);
        assert_eq!(
            coordinator.begin(&browser, now),
            Err(CoordinatorError::Busy)
        );
        let deny = format!(
            "{REDIRECT}?error=access_denied&state={}",
            browser.fields()["state"]
        );
        assert_eq!(
            coordinator.accept(&deny, &transport, || now),
            Err(CoordinatorError::Denied)
        );
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Idle));
        let (_browser, transport, callback) = start_login(&coordinator, now);
        assert_eq!(
            coordinator.accept(&callback, &transport, || now + Duration::from_secs(301)),
            Err(CoordinatorError::Authorization)
        );
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Idle));
        let failed = Browser {
            url: RefCell::new(None),
            fail: true,
        };
        assert_eq!(
            coordinator.begin(&failed, now),
            Err(CoordinatorError::Unavailable)
        );
        assert_eq!(coordinator.status(now), Ok(LoginStatus::Idle));
    }
}
