//! Bounded, opt-in previous-new-moon candidate from the shared event generator.
//! Input/output are geocentric and contain no names, paths or coordinates.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use virgostars_events_core::{BodyId, TimestampMicros};
use virgostars_events_generator::{
    lunar::{lunar_phase_candidates, LunarPhase},
    LongitudeProvider, SearchWindow,
};

const UNIX_EPOCH_JD: f64 = 2_440_587.5;
const MICROS_PER_DAY: i64 = 86_400_000_000;
const SEARCH_DAYS: i64 = 35;
const STEP_US: i64 = 6 * 3_600_000_000;
const PRECISION_US: i64 = 1_000_000;
static SEARCH_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    protocol_version: u8,
    julian_day_ut: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Response {
    protocol_version: u8,
    status: &'static str,
    julian_day_ut: Option<f64>,
    longitude_deg: Option<f64>,
}

pub(crate) fn failure(status: &'static str) -> Response {
    Response {
        protocol_version: 1,
        status,
        julian_day_ut: None,
        longitude_deg: None,
    }
}

/// Uses the shared candidate brackets and actual provider speeds; not a scientific certification.
pub(crate) fn search<P: LongitudeProvider>(provider: &P, end_jd: f64) -> Response {
    let end_us = ((end_jd - UNIX_EPOCH_JD) * MICROS_PER_DAY as f64).round() as i64;
    let Some(start_us) = end_us.checked_sub(SEARCH_DAYS * MICROS_PER_DAY) else {
        return failure("unavailable");
    };
    let window = SearchWindow {
        start_us,
        end_us,
        step_us: STEP_US,
        precision_us: PRECISION_US,
    };
    let Ok(candidates) = lunar_phase_candidates(provider, window) else {
        return failure("unavailable");
    };
    let Some(last) = candidates
        .iter()
        .rev()
        .find(|event| event.phase == LunarPhase::NewMoon)
    else {
        return failure("unavailable");
    };
    let instant_us = last.bracket_start_us + (last.bracket_end_us - last.bracket_start_us) / 2;
    let Ok(moon) = BodyId::try_from("Moon") else {
        return failure("unavailable");
    };
    let Ok(position) = provider.sample(&moon, TimestampMicros::new(instant_us)) else {
        return failure("unavailable");
    };
    if !position.longitude_degrees.is_finite()
        || !(0.0..360.0).contains(&position.longitude_degrees)
    {
        return failure("unavailable");
    }
    let jd = UNIX_EPOCH_JD + instant_us as f64 / MICROS_PER_DAY as f64;
    if jd > end_jd || jd < end_jd - SEARCH_DAYS as f64 {
        return failure("unavailable");
    }
    Response {
        protocol_version: 1,
        status: "ok",
        julian_day_ut: Some(jd),
        longitude_deg: Some(position.longitude_degrees),
    }
}

struct SearchGuard;
impl Drop for SearchGuard {
    fn drop(&mut self) {
        SEARCH_RUNNING.store(false, Ordering::Release);
    }
}
fn acquire_search() -> Option<SearchGuard> {
    SEARCH_RUNNING
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .ok()
        .map(|_| SearchGuard)
}

fn valid_request(request: &Request) -> bool {
    request.protocol_version == 1
        && request.julian_day_ut.is_finite()
        && (2_305_447.5..2_598_007.5).contains(&request.julian_day_ut)
}

#[tauri::command]
pub(crate) async fn previous_new_moon(request: Request) -> Response {
    if !valid_request(&request) {
        return failure("invalid_request");
    }
    let Some(guard) = acquire_search() else {
        return failure("busy");
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        #[cfg(all(feature = "virgostars-ephemeris", not(feature = "swiss-ephemeris")))]
        {
            crate::virgostars_provider::previous_new_moon(request.julian_day_ut)
        }
        #[cfg(any(not(feature = "virgostars-ephemeris"), feature = "swiss-ephemeris"))]
        {
            let _ = request;
            failure("provider_unavailable")
        }
    })
    .await
    .unwrap_or_else(|_| failure("unavailable"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use virgostars_events_generator::LongitudeSample;
    struct Synthetic {
        moon_rate: f64,
        invalid: bool,
    }
    impl LongitudeProvider for Synthetic {
        fn sample(&self, body: &BodyId, at: TimestampMicros) -> Result<LongitudeSample, String> {
            if self.invalid {
                return Err("synthetic unavailable".into());
            }
            let days = at.as_i64() as f64 / MICROS_PER_DAY as f64;
            let (longitude, speed) = if body.as_str() == "Sun" {
                (10.0 + days, 1.0)
            } else if body.as_str() == "Moon" {
                (10.0 + self.moon_rate * days, self.moon_rate)
            } else {
                return Err("unsupported".into());
            };
            Ok(LongitudeSample {
                longitude_degrees: longitude.rem_euclid(360.0),
                longitude_speed_degrees_per_day: speed,
            })
        }
    }
    #[test]
    fn finds_previous_new_moon_without_confusing_opposition() {
        let response = search(
            &Synthetic {
                moon_rate: 13.0,
                invalid: false,
            },
            UNIX_EPOCH_JD + 34.0,
        );
        assert_eq!(response.status, "ok");
        assert!((response.julian_day_ut.unwrap() - (UNIX_EPOCH_JD + 30.0)).abs() < 2e-5);
        assert!((response.longitude_deg.unwrap() - 40.0).abs() < 1e-3);
    }
    #[test]
    fn exact_conjunction_at_end_is_not_replaced_by_the_prior_cycle() {
        let response = search(
            &Synthetic {
                moon_rate: 13.0,
                invalid: false,
            },
            UNIX_EPOCH_JD + 30.0,
        );
        assert_eq!(response.status, "ok");
        assert!((response.julian_day_ut.unwrap() - (UNIX_EPOCH_JD + 30.0)).abs() < 2e-5);
    }
    #[test]
    fn fails_closed_for_provider_error_or_nonadvancing_moon() {
        assert_eq!(
            search(
                &Synthetic {
                    moon_rate: 13.0,
                    invalid: true
                },
                UNIX_EPOCH_JD + 34.0
            )
            .status,
            "unavailable"
        );
        assert_eq!(
            search(
                &Synthetic {
                    moon_rate: 0.5,
                    invalid: false
                },
                UNIX_EPOCH_JD + 34.0
            )
            .status,
            "unavailable"
        );
        assert_eq!(
            search(
                &Synthetic {
                    moon_rate: 1.1,
                    invalid: false
                },
                UNIX_EPOCH_JD + 100.0
            )
            .status,
            "unavailable"
        );
    }
    #[test]
    fn validates_protocol_and_supported_julian_boundaries() {
        assert!(valid_request(&Request {
            protocol_version: 1,
            julian_day_ut: 2_305_447.5
        }));
        assert!(!valid_request(&Request {
            protocol_version: 1,
            julian_day_ut: 2_598_007.5
        }));
        assert!(!valid_request(&Request {
            protocol_version: 1,
            julian_day_ut: f64::NAN
        }));
        assert!(!valid_request(&Request {
            protocol_version: 2,
            julian_day_ut: 2_451_545.0
        }));
    }
    #[test]
    fn search_guard_rejects_overlap_and_releases_on_drop() {
        let first = acquire_search().expect("first search");
        assert!(acquire_search().is_none());
        drop(first);
        assert!(acquire_search().is_some());
    }
    #[cfg(all(feature = "virgostars-ephemeris", not(feature = "swiss-ephemeris")))]
    #[test]
    #[ignore = "requires an externally supplied classic DE441 slice covering Dec 1999 to Mar 2000"]
    fn real_de441_new_moons_match_nasa_minute_references() {
        // NASA GSFC phase table: Jan 6 18:14, Feb 5 13:03, Mar 6 05:17 UT,
        // rounded to a minute; tolerate 10 minutes for model/time-policy differences.
        // https://eclipse.gsfc.nasa.gov/phase/phases1901.html
        assert!(std::env::var_os("VIRGOSTARS_DE441_PATH").is_some());
        for (query, reference) in [
            (2_451_564.0, 2_451_550.259_722_222),
            (2_451_595.0, 2_451_580.043_75),
            (2_451_624.0, 2_451_609.720_138_889),
        ] {
            let result = crate::virgostars_provider::previous_new_moon(query);
            assert_eq!(result.status, "ok");
            let error_seconds = (result.julian_day_ut.unwrap() - reference).abs() * 86_400.0;
            println!("Absolute difference from minute-rounded NASA table: {error_seconds:.1} s");
            assert!(error_seconds < 600.0);
            assert!((0.0..360.0).contains(&result.longitude_deg.unwrap()));
        }
    }
}
