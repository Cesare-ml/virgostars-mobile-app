//! Locally imported recorded synods; no dataset, paths or digests from the WebView.
//! The reader and phase conventions are shared with VirgoStars Desktop.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::Manager;
use virgostars_event_ephemeris::{Event, VirgoStarsEventEphemeris};

pub(crate) const ARCHIVE_NAME: &str = "synods-imported.vseph-p0";
// Digest of the exact historical Studio snapshot; this is an integrity pin,
// not a statement about coverage, correctness or distribution rights.
const ARCHIVE_SHA256: &str = "c7746927f9132aea8fc338524d4bc6927010229e1589ff6f1bff5e4f8f6d8c2e";
const MAX_BYTES: u64 = 6 * 1024 * 1024;
static READER_LOCK: Mutex<()> = Mutex::new(());

fn open(path: &Path) -> Option<VirgoStarsEventEphemeris> {
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_BYTES {
        return None;
    }
    VirgoStarsEventEphemeris::open_verified_in(path, ARCHIVE_SHA256, path.parent()?).ok()
}
pub(crate) fn validate_archive(path: &Path) -> bool {
    let Ok(_guard) = READER_LOCK.try_lock() else {
        return false;
    };
    open(path).is_some()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    protocol_version: u8,
    utc_millis: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    body: String,
    start_millis: Option<i64>,
    phase: Option<String>,
    phase_status: Option<String>,
    phase_starts_millis: Option<[i64; 4]>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    protocol_version: u8,
    status: &'static str,
    records: Vec<Record>,
}
fn response(status: &'static str, records: Vec<Record>) -> Response {
    Response {
        protocol_version: 1,
        status,
        records,
    }
}

fn query(folder: PathBuf, request: Request) -> Response {
    if request.protocol_version != 1
        || !(-62_135_596_800_000..32_535_216_000_000).contains(&request.utc_millis)
    {
        return response("invalid_request", vec![]);
    }
    let path = folder.join(ARCHIVE_NAME);
    if !path.is_file() {
        return response("archive_missing", vec![]);
    }
    let Ok(_guard) = READER_LOCK.try_lock() else {
        return response("unavailable", vec![]);
    };
    let Some(reader) = open(&path) else {
        return response("archive_invalid", vec![]);
    };
    let Some(instant) = request.utc_millis.checked_mul(1000) else {
        return response("invalid_request", vec![]);
    };
    let Ok(synods) = reader.synods_at(instant) else {
        return response("unavailable", vec![]);
    };
    if synods.len() > 128 {
        return response("unavailable", vec![]);
    }
    let records = synods
        .into_iter()
        .map(|(body, snapshot)| {
            // Like Desktop, expose planetary boundaries only when all three
            // recorded thresholds and the next recorded start are ordered.
            let starts = if matches!(
                body.as_str(),
                "Mercury"
                    | "Venus"
                    | "Mars"
                    | "Jupiter"
                    | "Saturn"
                    | "Uranus"
                    | "Neptune"
                    | "Pluto"
            ) {
                match (&snapshot.record, snapshot.next_recorded_start) {
                    (Some(record), Some(next)) => match &record.event {
                        Event::Synod(event) => event.phases().and_then(|p| {
                            if p.len() != 3 {
                                return None;
                            }
                            let times = [
                                event.start().as_i64(),
                                p[0].at().as_i64(),
                                p[1].at().as_i64(),
                                p[2].at().as_i64(),
                            ];
                            if !times.windows(2).all(|w| w[0] < w[1]) || times[3] >= next.as_i64() {
                                return None;
                            }
                            let millis = times.map(|t| t.div_euclid(1000));
                            millis.windows(2).all(|w| w[0] < w[1]).then_some(millis)
                        }),
                        _ => None,
                    },
                    _ => None,
                }
            } else {
                None
            };
            Record {
                body: body.as_str().to_owned(),
                start_millis: snapshot.record.map(|r| r.at().as_i64().div_euclid(1000)),
                phase: snapshot
                    .phase
                    .and_then(|p| p.stage.map(|s| s.code().to_owned())),
                phase_status: snapshot.phase.map(|p| p.status.code().to_owned()),
                phase_starts_millis: starts,
            }
        })
        .collect();
    response("ok", records)
}

#[tauri::command]
pub async fn synod_events(app: tauri::AppHandle, request: Request) -> Response {
    let Ok(folder) = app.path().app_local_data_dir() else {
        return response("unavailable", vec![]);
    };
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(all(target_os="android",feature="archive-mobile"))]
        let folder=match crate::android_bundled_ephemeris::ensure(&folder) {Ok(root)=>root,Err(_)=>return response("archive_missing",vec![])};
        query(folder.join("ephemeris"), request)
    })
        .await
        .unwrap_or_else(|_| response("unavailable", vec![]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_request_before_accessing_archive() {
        let dir = std::env::temp_dir();
        assert_eq!(
            query(
                dir.clone(),
                Request {
                    protocol_version: 2,
                    utc_millis: 0
                }
            )
            .status,
            "invalid_request"
        );
        assert_eq!(
            query(
                dir,
                Request {
                    protocol_version: 1,
                    utc_millis: 32_535_216_000_000
                }
            )
            .status,
            "invalid_request"
        );
    }
    #[test]
    fn missing_or_invalid_archive_never_returns_events() {
        let dir = std::env::temp_dir().join(format!("vs-synod-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let req = || Request {
            protocol_version: 1,
            utc_millis: 0,
        };
        assert_eq!(query(dir.clone(), req()).status, "archive_missing");
        std::fs::write(dir.join(ARCHIVE_NAME), b"not an archive").unwrap();
        let bad = query(dir.clone(), req());
        assert_eq!(bad.status, "archive_invalid");
        assert!(bad.records.is_empty());
        std::fs::remove_file(dir.join(ARCHIVE_NAME)).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    #[ignore = "requires the separately supplied historical Studio event archive"]
    fn local_studio_snapshot_yields_recorded_mars_event() {
        let path = PathBuf::from(std::env::var_os("VIRGOSTARS_SYNOD_TEST_ARCHIVE").unwrap());
        let dir = std::env::temp_dir().join(format!("vs-synod-real-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(path, dir.join(ARCHIVE_NAME)).unwrap();
        let answer = query(
            dir.clone(),
            Request {
                protocol_version: 1,
                utc_millis: 959_817_600_000,
            },
        );
        assert_eq!(answer.status, "ok");
        assert!(answer
            .records
            .iter()
            .any(|r| r.body == "Mars" && r.start_millis.is_some()));
        std::fs::remove_file(dir.join(ARCHIVE_NAME)).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
