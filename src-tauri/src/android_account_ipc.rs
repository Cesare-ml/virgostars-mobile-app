//! Opt-in Android account IPC. Only typed operations and bounded chart
//! summaries cross this boundary; credentials and callback URLs stay native.
use crate::android_archive::{no_backup_folder, AndroidKeyStore};
use crate::android_chart_snapshot::ChartSummary;
use crate::android_https_transport::AndroidHttpsTransport;
#[cfg(not(feature = "android-persistent-account-experimental"))]
use crate::android_login_coordinator::LoginStatus;
use crate::android_login_coordinator::{CoordinatorError, LoginCoordinator};
use crate::android_snapshot_cache::SnapshotCache;
use crate::android_system_browser::AndroidSystemBrowser;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Instant;
use crate::chart_archive::ChartRecordV1;
use crate::chart_archive::chart_archive_sync::CreatePayload;

const CONSENT: &str = "https://virgostars.it/collega-dispositivo";
const CALLBACK: &str = "https://virgostars.it/android/oauth/callback";
static ACCOUNT: OnceLock<LoginCoordinator> = OnceLock::new();

#[cfg(feature="android-write-sync-experimental")]
pub(crate) fn scoped_archive(paths:&crate::chart_archive::ArchivePaths,keys:&dyn crate::archive_keys::KeyStore,
    request:&crate::chart_archive::ArchiveRequestV1,now_ms:i64)->Result<crate::chart_archive::ArchiveResponseV1,()> {
    ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK)).archive_for_current_profile(paths,keys,request,now_ms,Instant::now())
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountOperation {
    Status,
    Begin,
    Resume,
    Sync,
    Close,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountReply {
    version: u8,
    status: &'static str,
    charts: Option<Vec<ChartSummary>>,
}
fn reply(status: &'static str, charts: Option<Vec<ChartSummary>>) -> AccountReply {
    AccountReply {
        version: 1,
        status,
        charts,
    }
}
fn safe_error(error: CoordinatorError) -> &'static str {
    match error {
        CoordinatorError::Busy => "busy",
        CoordinatorError::Denied => "denied",
        CoordinatorError::Authorization => "authorization",
        CoordinatorError::Network => "network",
        CoordinatorError::Cache => "cache",
        CoordinatorError::InvalidCallback => "invalid_callback",
        CoordinatorError::Unavailable => "unavailable",
    }
}
#[cfg(not(feature = "android-persistent-account-experimental"))]
fn execute(operation: AccountOperation) -> AccountReply {
    let coordinator = ACCOUNT.get_or_init(|| LoginCoordinator::new(CONSENT, CALLBACK));
    let result: Result<AccountReply, CoordinatorError> = (|| match operation {
        AccountOperation::Status => {
            let mut current = coordinator.status(Instant::now())?;
            if current == LoginStatus::Pending {
                crate::android_app_link::process(
                    coordinator,
                    &AndroidHttpsTransport,
                    Instant::now,
                )?;
                current = coordinator.status(Instant::now())?;
            }
            Ok(reply(
                match current {
                    LoginStatus::Idle => "idle",
                    LoginStatus::Pending => "pending",
                    LoginStatus::Connected => "connected",
                },
                None,
            ))
        }
        AccountOperation::Begin => {
            coordinator.begin_after(
                &AndroidSystemBrowser,
                Instant::now(),
                crate::android_app_link::discard_stale,
            )?;
            Ok(reply("pending", None))
        }
        AccountOperation::Resume => Err(CoordinatorError::Unavailable),
        AccountOperation::Sync => {
            let folder = no_backup_folder().map_err(|_| CoordinatorError::Cache)?;
            let keys = AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
            let cache = SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
            let charts =
                coordinator.synchronize(&AndroidHttpsTransport, &cache, &keys, Instant::now)?;
            Ok(reply("synced", Some(charts)))
        }
        AccountOperation::Close => {
            coordinator.clear_local_session()?;
            Ok(reply("idle", None))
        }
    })();
    result.unwrap_or_else(|error| reply(safe_error(error), None))
}

#[cfg(feature = "android-persistent-account-experimental")]
fn execute(operation: AccountOperation) -> AccountReply {
    use crate::android_login_coordinator::PersistentStatus;
    use crate::android_refresh_store::EncryptedRefreshStore;
    use crate::android_refresh_transport::{NetworkRefresh, NetworkRevoke};
    let coordinator = ACCOUNT.get_or_init(|| LoginCoordinator::new_persistent(CONSENT, CALLBACK));
    let result: Result<AccountReply, CoordinatorError> = (|| {
        let folder = no_backup_folder().map_err(|_| CoordinatorError::Cache)?;
        let keys = AndroidKeyStore::new(&folder.join("account-refresh-key-v1"));
        let store = EncryptedRefreshStore::new(&folder.join("account-refresh-v1"), &keys);
        let state = || coordinator.persistent_status(&store, Instant::now());
        let status_reply = |status: PersistentStatus| {
            reply(
                match status {
                    PersistentStatus::Idle => "idle",
                    PersistentStatus::Pending => "pending",
                    PersistentStatus::Connected => "connected",
                    PersistentStatus::ResumeAvailable => "resume_available",
                    PersistentStatus::RecoveryRequired => "recovery_required",
                },
                None,
            )
        };
        let recover = |error: CoordinatorError| -> Result<AccountReply, CoordinatorError> {
            if state()? == PersistentStatus::RecoveryRequired {
                Ok(status_reply(PersistentStatus::RecoveryRequired))
            } else {
                Err(error)
            }
        };
        match operation {
            AccountOperation::Status => {
                let mut current = state()?;
                if current == PersistentStatus::Pending {
                    if let Err(error) = crate::android_app_link::process_persistent(
                        coordinator,
                        &store,
                        &AndroidHttpsTransport,
                        Instant::now,
                    ) {
                        return recover(error);
                    }
                    current = state()?;
                }
                Ok(status_reply(current))
            }
            AccountOperation::Begin => {
                coordinator.begin_persistent_after(
                    &AndroidSystemBrowser,
                    &store,
                    Instant::now(),
                    || {
                        store.provision_key().map_err(|_| CoordinatorError::Cache)?;
                        crate::android_app_link::discard_stale()
                    },
                )?;
                Ok(reply("pending", None))
            }
            AccountOperation::Resume => {
                let transport = NetworkRefresh {
                    transport: &AndroidHttpsTransport,
                    now: Instant::now,
                };
                match coordinator.resume_persistent(&store, &transport, Instant::now) {
                    Ok(()) => Ok(reply("connected", None)),
                    Err(error) => recover(error),
                }
            }
            AccountOperation::Sync => {
                let cache_keys = AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
                let cache =
                    SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
                match coordinator.synchronize(
                    &AndroidHttpsTransport,
                    &cache,
                    &cache_keys,
                    Instant::now,
                ) {
                    Ok(charts) => Ok(reply("synced", Some(charts))),
                    Err(CoordinatorError::Authorization) => {
                        let current = state()?;
                        if matches!(
                            current,
                            PersistentStatus::ResumeAvailable | PersistentStatus::RecoveryRequired
                        ) {
                            Ok(status_reply(current))
                        } else {
                            Err(CoordinatorError::Authorization)
                        }
                    }
                    Err(error) => Err(error),
                }
            }
            AccountOperation::Close => {
                let transport = NetworkRevoke {
                    transport: &AndroidHttpsTransport,
                };
                match coordinator.disconnect_persistent(&store, &transport) {
                    Ok(()) => Ok(reply("idle", None)),
                    Err(error) => recover(error),
                }
            }
        }
    })();
    result.unwrap_or_else(|error| reply(safe_error(error), None))
}

#[tauri::command]
pub async fn account_control(operation: AccountOperation) -> AccountReply {
    tauri::async_runtime::spawn_blocking(move || execute(operation))
        .await
        .unwrap_or_else(|_| reply("unavailable", None))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountCreateRequest { chart:ChartRecordV1, payload:CreatePayload }

#[derive(Serialize)]
pub struct AccountCreateReply { version:u8, status:&'static str }

#[derive(Deserialize)]
#[serde(tag="operation",rename_all="snake_case",deny_unknown_fields)]
pub enum AccountFormDraftRequest { Read, Commit {binding:String,expected:u64,draft:Option<serde_json::Value>} }
#[cfg(feature="android-write-sync-experimental")]
#[derive(Serialize)]
pub struct AccountFormDraftView {#[serde(flatten)] state:crate::android_account_form_draft::DraftState,binding:String}
#[derive(Serialize)]
pub struct AccountFormDraftReply {
    version:u8,status:&'static str,
    #[cfg(feature="android-write-sync-experimental")]
    state:Option<AccountFormDraftView>,
    #[cfg(not(feature="android-write-sync-experimental"))]
    state:Option<()>,
}
#[tauri::command]
pub async fn account_form_draft(request:AccountFormDraftRequest)->AccountFormDraftReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        {
            use crate::android_account_form_draft::{DraftError,DraftStore,FormDraft};
            let result=(|| {
                let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
                let folder=no_backup_folder().map_err(|_|DraftError::Unavailable)?;
                let store=DraftStore::in_native_directory(&folder.join("account-form-drafts-v1"));
                let keys=AndroidKeyStore::new(&folder.join("account-form-draft-key-v1"));
                match request {
                    AccountFormDraftRequest::Read=>coordinator.read_form_draft(&store,&keys,Instant::now()),
                    AccountFormDraftRequest::Commit{binding,expected,draft}=>{
                        let draft=match draft {
                            Some(value)=>{
                                if value.to_string().len()>16*1024 {return Err(DraftError::Invalid);}
                                Some(serde_json::from_value::<FormDraft>(value).map_err(|_|DraftError::Invalid)?)
                            },None=>None,
                        };
                        coordinator.commit_form_draft(&store,&keys,&binding,expected,draft,Instant::now)
                    }
                }
            })();
            match result {
                Ok((state,binding))=>AccountFormDraftReply{version:1,status:"ok",state:Some(AccountFormDraftView{state,binding})},
                Err(error)=>AccountFormDraftReply{version:1,state:None,status:match error {
                    DraftError::Authorization=>"authorization",DraftError::Locked=>"locked",DraftError::Corrupt=>"corrupt",
                    DraftError::Conflict=>"conflict",DraftError::Invalid=>"invalid_request",DraftError::Unavailable=>"unconfirmed",
                }},
            }
        }
        #[cfg(not(feature="android-write-sync-experimental"))]
        {let _=request;AccountFormDraftReply{version:1,status:"not_available",state:None}}
    }).await.unwrap_or(AccountFormDraftReply{version:1,status:"unconfirmed",state:None})
}

#[tauri::command]
pub async fn account_create(request:Option<AccountCreateRequest>) -> AccountCreateReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature = "android-write-sync-experimental")]
        let status = (|| {
            let coordinator=ACCOUNT.get_or_init(|| LoginCoordinator::new_persistent(CONSENT,CALLBACK));
            let Some(request)=request else { return Ok(if coordinator.can_create_chart(Instant::now()) {"available"} else {"not_available"}); };
            let folder=no_backup_folder().map_err(|_| "archive_unavailable")?;
            coordinator.create_chart(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),
                &AndroidHttpsTransport,&request.chart,&request.payload,Instant::now)?;
            Ok::<_,&'static str>("created")
        })().unwrap_or_else(|error| match error {
            "authorization"|"sync_conflict"|"sync_unconfirmed"|"invalid_request"|"archive_locked"|"archive_full"|"archive_corrupt"|"archive_newer"|"archive_unavailable"|"create_archive_full"|"create_invalid_request"|"create_mutation_conflict"|"create_write_scope_required"|"create_rate_limited" => error,
            _ => "unavailable",
        });
        #[cfg(not(feature = "android-write-sync-experimental"))]
        let status = { let _=request; "not_available" };
        AccountCreateReply{version:1,status}
    }).await.unwrap_or(AccountCreateReply{version:1,status:"sync_unconfirmed"})
}

#[derive(Deserialize)]
#[serde(tag="operation",rename_all="snake_case",deny_unknown_fields)]
pub enum AccountDeleteRequest {
    Probe,
    Delete {chart:ChartRecordV1,baseline:CreatePayload},
    Keep {chart_id:String},
}

#[tauri::command]
pub async fn account_delete(request:AccountDeleteRequest)->AccountCreateReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature = "android-write-sync-experimental")]
        let status=(|| {
            let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
            match request {
                AccountDeleteRequest::Probe => Ok(if coordinator.can_manage_chart(Instant::now()) {"available"} else {"not_available"}),
                AccountDeleteRequest::Delete{chart,baseline} => {
                    let folder=no_backup_folder().map_err(|_|"archive_unavailable")?;
                    coordinator.delete_chart(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),
                        &AndroidHttpsTransport,&chart,&baseline,Instant::now)?;
                    Ok("deleted")
                }
                AccountDeleteRequest::Keep{chart_id} => {
                    let folder=no_backup_folder().map_err(|_|"archive_unavailable")?;
                    coordinator.keep_delete_conflict(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&chart_id,Instant::now())?;
                    Ok("kept")
                }
            }
        })().unwrap_or_else(|error|match error {
            "authorization"|"sync_conflict"|"sync_unconfirmed"|"not_linked"|"network"|"invalid_request"|"archive_locked"|"archive_full"|"archive_corrupt"|"archive_newer"|"archive_unavailable"=>error,
            _=>"unavailable",
        });
        #[cfg(not(feature = "android-write-sync-experimental"))]
        let status={let _=request;"not_available"};
        AccountCreateReply{version:1,status}
    }).await.unwrap_or(AccountCreateReply{version:1,status:"sync_unconfirmed"})
}

#[derive(Deserialize)]
#[serde(tag="operation",rename_all="snake_case",deny_unknown_fields)]
pub enum AccountUpdateRequest {
    Save {original:ChartRecordV1,baseline:CreatePayload,draft:AccountUpdateDraft},
    Retry {chart_id:String},
    Keep {chart_id:String},
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct AccountUpdateDraft {chart:ChartRecordV1,payload:CreatePayload}

#[tauri::command]
pub async fn account_update(request:AccountUpdateRequest)->AccountCreateReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        let status=(|| {
            let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
            let folder=no_backup_folder().map_err(|_|"archive_unavailable")?;
            let paths=crate::chart_archive::ArchivePaths::mobile(&folder);
            let keys=AndroidKeyStore::new(&folder);
            match request {
                AccountUpdateRequest::Save{original,baseline,draft}=>{
                    let draft=crate::chart_archive::chart_archive_update::Draft{chart:draft.chart,payload:draft.payload};
                    coordinator.update_chart(&paths,&keys,&AndroidHttpsTransport,&original,&baseline,&draft,Instant::now)?;
                    Ok("updated")
                }
                AccountUpdateRequest::Retry{chart_id}=>{
                    coordinator.retry_update(&paths,&keys,&AndroidHttpsTransport,&chart_id,Instant::now)?;
                    Ok("updated")
                }
                AccountUpdateRequest::Keep{chart_id}=>{
                    coordinator.keep_update_conflict(&paths,&keys,&chart_id,Instant::now())?;
                    Ok("kept")
                }
            }
        })().unwrap_or_else(|error|match error {
            "authorization"|"sync_conflict"|"update_conflict"|"sync_unconfirmed"|"not_linked"|"not_pending"|"network"|"invalid_request"|"archive_locked"|"archive_full"|"archive_corrupt"|"archive_newer"|"archive_unavailable"=>error,
            _=>"unavailable",
        });
        #[cfg(not(feature="android-write-sync-experimental"))]
        let status={let _=request;"not_available"};
        AccountCreateReply{version:1,status}
    }).await.unwrap_or(AccountCreateReply{version:1,status:"sync_unconfirmed"})
}

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct AccountReconcileReply {
    version:u8,
    status:&'static str,
    #[cfg(feature="android-write-sync-experimental")]
    report:Option<crate::chart_archive::chart_archive_reconcile::Report>,
    #[cfg(not(feature="android-write-sync-experimental"))]
    report:Option<()>,
}

#[tauri::command]
pub async fn account_reconcile()->AccountReconcileReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        {
            let result=(|| {
                let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
                let folder=no_backup_folder().map_err(|_|"archive_unavailable")?;
                coordinator.reconcile_outbox(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&AndroidHttpsTransport,Instant::now)
            })();
            match result {
                Ok(report)=>AccountReconcileReply{version:1,status:"ok",report:Some(report)},
                Err("authorization")=>AccountReconcileReply{version:1,status:"authorization",report:None},
                Err(_)=>AccountReconcileReply{version:1,status:"unavailable",report:None},
            }
        }
        #[cfg(not(feature="android-write-sync-experimental"))]
        {AccountReconcileReply{version:1,status:"not_available",report:None}}
    }).await.unwrap_or(AccountReconcileReply{version:1,status:"unavailable",report:None})
}

#[derive(Serialize)]
pub struct AccountImportReply {
    version:u8,status:&'static str,
    #[cfg(feature="android-write-sync-experimental")]
    report:Option<crate::chart_archive::chart_archive_inbound::ImportReport>,
    #[cfg(not(feature="android-write-sync-experimental"))]
    report:Option<()>,
}
#[tauri::command]
pub async fn account_import_snapshot(binding:String)->AccountImportReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        {
            let result=(|| {
                let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
                let folder=no_backup_folder().map_err(|_|"unavailable")?;
                let cache_keys=AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
                let cache=SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
                coordinator.import_cached_snapshot(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&cache,&cache_keys,&AndroidHttpsTransport,&binding,Instant::now)
            })();
            match result {
                Ok(report)=>AccountImportReply{version:1,status:"ok",report:Some(report)},
                Err("authorization")=>AccountImportReply{version:1,status:"authorization",report:None},
                Err("pending_creates")=>AccountImportReply{version:1,status:"pending_creates",report:None},
                Err(_)=>AccountImportReply{version:1,status:"unavailable",report:None},
            }
        }
        #[cfg(not(feature="android-write-sync-experimental"))]
        {let _=binding;AccountImportReply{version:1,status:"not_available",report:None}}
    }).await.unwrap_or(AccountImportReply{version:1,status:"unavailable",report:None})
}

#[derive(Serialize)]
pub struct AccountInboundReply {
    version:u8,status:&'static str,
    #[cfg(feature="android-write-sync-experimental")]
    report:Option<crate::chart_archive::chart_archive_inbound::InboundReport>,
    #[cfg(not(feature="android-write-sync-experimental"))]
    report:Option<()>,
}
#[tauri::command]
pub async fn account_apply_snapshot(protected_chart_id:Option<String>)->AccountInboundReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        {
            let result=(|| {
                let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
                let folder=no_backup_folder().map_err(|_|"unavailable")?;
                let cache_keys=AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
                let cache=SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
                coordinator.reconcile_cached_snapshot(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&cache,&cache_keys,&AndroidHttpsTransport,protected_chart_id.as_deref(),Instant::now)
            })();
            match result {
                Ok(report)=>AccountInboundReply{version:1,status:"ok",report:Some(report)},
                Err("authorization")=>AccountInboundReply{version:1,status:"authorization",report:None},
                Err(_)=>AccountInboundReply{version:1,status:"unavailable",report:None},
            }
        }
        #[cfg(not(feature="android-write-sync-experimental"))]
        {let _=protected_chart_id;AccountInboundReply{version:1,status:"not_available",report:None}}
    }).await.unwrap_or(AccountInboundReply{version:1,status:"unavailable",report:None})
}

#[derive(Serialize)]
pub struct AccountConflictReply {
    version:u8,status:&'static str,
    #[cfg(feature="android-write-sync-experimental")]
    view:Option<crate::chart_archive::chart_archive_inbound::ConflictView>,
    #[cfg(not(feature="android-write-sync-experimental"))]
    view:Option<()>,
}

#[tauri::command]
pub async fn account_keep_missing(chart_id:String,remote_id:String)->AccountCreateReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        let status=(|| {
            let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
            let folder=no_backup_folder().map_err(|_|"unavailable")?;
            let cache_keys=AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
            let cache=SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
            coordinator.keep_missing(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&cache,&cache_keys,&AndroidHttpsTransport,&chart_id,&remote_id,Instant::now)?;
            Ok::<_,&'static str>("kept")
        })().unwrap_or_else(|error|match error {
            "authorization"|"review_changed"|"sync_conflict"|"sync_unconfirmed"|"invalid_request"=>error,
            _=>"unavailable",
        });
        #[cfg(not(feature="android-write-sync-experimental"))]
        let status={let _=(chart_id,remote_id);"not_available"};
        AccountCreateReply{version:1,status}
    }).await.unwrap_or(AccountCreateReply{version:1,status:"sync_unconfirmed"})
}
#[tauri::command]
pub async fn account_conflict_view(chart_id:String)->AccountConflictReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        {
            let result=(|| {
                let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
                let folder=no_backup_folder().map_err(|_|"unavailable")?;
                let cache_keys=AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
                let cache=SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
                coordinator.conflict_view(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&cache,&cache_keys,&AndroidHttpsTransport,&chart_id,Instant::now)
            })();
            match result {
                Ok(view)=>AccountConflictReply{version:1,status:"ok",view:Some(view)},
                Err("authorization")=>AccountConflictReply{version:1,status:"authorization",view:None},
                Err("not_conflict")=>AccountConflictReply{version:1,status:"not_conflict",view:None},
                Err(_)=>AccountConflictReply{version:1,status:"unavailable",view:None},
            }
        }
        #[cfg(not(feature="android-write-sync-experimental"))]
        {let _=chart_id;AccountConflictReply{version:1,status:"not_available",view:None}}
    }).await.unwrap_or(AccountConflictReply{version:1,status:"unavailable",view:None})
}

#[tauri::command]
pub async fn account_accept_remote(chart_id:String,review_token:String)->AccountCreateReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        let status=(|| {
            let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
            let folder=no_backup_folder().map_err(|_|"unavailable")?;
            let cache_keys=AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
            let cache=SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
            coordinator.accept_remote(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&cache,&cache_keys,&AndroidHttpsTransport,&chart_id,&review_token,Instant::now)?;
            Ok::<_,&'static str>("accepted")
        })().unwrap_or_else(|error|match error {
            "authorization"|"not_conflict"|"review_changed"|"remote_missing"|"unsupported"|"network"|"sync_unconfirmed"|"invalid_request"=>error,
            _=>"unavailable",
        });
        #[cfg(not(feature="android-write-sync-experimental"))]
        let status={let _=(chart_id,review_token);"not_available"};
        AccountCreateReply{version:1,status}
    }).await.unwrap_or(AccountCreateReply{version:1,status:"sync_unconfirmed"})
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct AccountMergeRequest {chart_id:String,review_token:String,chart:ChartRecordV1,payload:CreatePayload}

#[tauri::command]
pub async fn account_merge_conflict(request:AccountMergeRequest)->AccountCreateReply {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(feature="android-write-sync-experimental")]
        let status=(|| {
            let coordinator=ACCOUNT.get_or_init(||LoginCoordinator::new_persistent(CONSENT,CALLBACK));
            let folder=no_backup_folder().map_err(|_|"unavailable")?;
            let cache_keys=AndroidKeyStore::new(&folder.join("account-cache-key-v1"));
            let cache=SnapshotCache::in_native_directory(&folder.join("account-snapshots-v1"));
            coordinator.merge_conflict(&crate::chart_archive::ArchivePaths::mobile(&folder),&AndroidKeyStore::new(&folder),&cache,&cache_keys,
                &AndroidHttpsTransport,&request.chart_id,&request.review_token,&request.chart,&request.payload,Instant::now)?;
            Ok::<_,&'static str>("queued")
        })().unwrap_or_else(|error|match error {
            "authorization"|"not_conflict"|"review_changed"|"remote_missing"|"unsupported"|"network"|"sync_unconfirmed"|"invalid_request"=>error,
            _=>"unavailable",
        });
        #[cfg(not(feature="android-write-sync-experimental"))]
        let status={let _=request;"not_available"};
        AccountCreateReply{version:1,status}
    }).await.unwrap_or(AccountCreateReply{version:1,status:"sync_unconfirmed"})
}
