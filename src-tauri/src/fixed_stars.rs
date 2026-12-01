//! Experimental Desktop-compatible star catalogue; paths never cross IPC.
use serde::{Deserialize, Serialize};
use crate::chart_calculation::{self, ChartRequestV1};

#[derive(Clone, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub(crate) struct FixedStarRecord {
    pub id:u32, pub name:String, pub magnitude:Option<f64>, pub epoch_tdb_jd:f64,
    pub ra_deg:Option<f64>, pub dec_deg:Option<f64>, pub pm_ra_mas_year:Option<f64>,
    pub pm_dec_mas_year:Option<f64>, pub parallax_mas:Option<f64>, pub radial_velocity_km_s:Option<f64>,
    pub approximate_ecliptic:Option<ApproximateEcliptic>, pub constellation:Option<String>,
    #[serde(default)] pub interpretations:std::collections::BTreeMap<String,String>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub(crate) struct ApproximateEcliptic {pub longitude_deg:f64, pub latitude_deg:f64}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixedStarCatalog {schema:String, provenance:String, stars:Vec<FixedStarRecord>}

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct FixedStar {pub id:u32, pub name:String, pub longitude_deg:f64, pub latitude_deg:f64,
    pub magnitude:Option<f64>, pub approximate:bool, pub constellation:Option<String>,
    pub true_altitude_deg:Option<f64>, pub azimuth_south_west_deg:Option<f64>,
    pub interpretations:std::collections::BTreeMap<String,String>}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct FixedStarResponse {pub protocol_version:u8, pub status:&'static str,
    pub catalog:&'static str, pub unavailable_count:usize, pub stars:Vec<FixedStar>}
pub(crate) fn response(status:&'static str) -> FixedStarResponse {
    FixedStarResponse {protocol_version:1,status,catalog:"none",unavailable_count:0,stars:vec![]}
}

// Parser and bounded interpretation data are adapted from VirgoStars Desktop.
#[cfg(all(feature="virgostars-ephemeris", not(feature="swiss-ephemeris")))]
pub(crate) fn parse_catalog(text:&str) -> Option<Vec<FixedStarRecord>> {
    let catalog:FixedStarCatalog=serde_json::from_str(text).ok()?;
    if catalog.schema!="virgostars-desktop-stars/1" || catalog.provenance.trim().is_empty() ||
       catalog.provenance.len()>500 || catalog.stars.is_empty() || catalog.stars.len()>2048 {return None;}
    let mut ids=std::collections::HashSet::new();
    for s in &catalog.stars {
        if s.id==0 || s.id>1_000_000 || !ids.insert(s.id) || s.name.is_empty() || s.name.len()>80 ||
           !s.name.chars().all(|c| c.is_alphanumeric() || " .'-".contains(c)) ||
           s.constellation.as_ref().is_some_and(|v|v.len()>160 || v.chars().any(char::is_control)) ||
           !s.epoch_tdb_jd.is_finite() || s.magnitude.is_some_and(|v|!v.is_finite() || !(-10.0..=20.0).contains(&v)) ||
           s.interpretations.len()>32 || s.interpretations.iter().any(|(k,v)|k.is_empty() || k.len()>80 || v.len()>8192 || v.contains('\0')) {return None;}
        let valid=if let Some(p)=&s.approximate_ecliptic {
            p.longitude_deg.is_finite() && (0.0..360.0).contains(&p.longitude_deg) && p.latitude_deg.is_finite() && p.latitude_deg.abs()<90.0 &&
            [s.ra_deg,s.dec_deg,s.pm_ra_mas_year,s.pm_dec_mas_year,s.parallax_mas,s.radial_velocity_km_s].iter().all(Option::is_none)
        } else {match (s.ra_deg,s.dec_deg,s.pm_ra_mas_year,s.pm_dec_mas_year,s.parallax_mas,s.radial_velocity_km_s) {
            (Some(ra),Some(dec),Some(pmra),Some(pmdec),Some(parallax),Some(rv)) =>
                [ra,dec,pmra,pmdec,parallax,rv].iter().all(|v|v.is_finite()) && (0.0..360.0).contains(&ra) && dec.abs()<90.0 && (0.001..=10000.0).contains(&parallax) && rv.abs()<299_792.458,
            _=>false,
        }};
        if !valid {return None;}
    }
    Some(catalog.stars)
}

#[cfg(all(feature="virgostars-ephemeris", not(feature="swiss-ephemeris")))]
pub(crate) fn catalogue(path:Option<&std::path::Path>) -> Result<(Vec<FixedStarRecord>, &'static str),()> {
    use std::io::Read;
    if let Some(path)=path {
        const MAX:u64=8*1024*1024;
        let file=std::fs::File::open(path).map_err(|_|())?;
        if file.metadata().map_err(|_|())?.len()>MAX {return Err(());}
        let mut text=String::new();file.take(MAX+1).read_to_string(&mut text).map_err(|_|())?;
        if text.len() as u64>MAX {return Err(());}
        return Ok((parse_catalog(&text).ok_or(())?,"catalog"));
    }
    // No third-party catalogue is bundled; callers must supply their own data.
    Err(())
}

#[tauri::command]
pub(crate) async fn calculate_fixed_stars(request:ChartRequestV1) -> FixedStarResponse {
    let Some(valid)=chart_calculation::validate(&request) else {return response("invalid_request");};
    #[cfg(all(feature="virgostars-ephemeris", not(feature="swiss-ephemeris")))]
    {return tauri::async_runtime::spawn_blocking(move || crate::virgostars_provider::fixed_stars(&valid))
        .await.unwrap_or_else(|_|response("unavailable"));}
    #[cfg(any(not(feature="virgostars-ephemeris"), feature="swiss-ephemeris"))]
    {let _=valid;response("provider_unavailable")}
}

#[cfg(all(test, feature="virgostars-ephemeris", not(feature="swiss-ephemeris")))]
mod tests {
    use super::*;
    const STAR:&str=r#"{"id":1,"name":"Example","magnitude":2.0,"epochTdbJd":2451545.0,"raDeg":40.0,"decDeg":20.0,"pmRaMasYear":1.0,"pmDecMasYear":1.0,"parallaxMas":10.0,"radialVelocityKmS":0.0}"#;
    fn catalog(stars:&str)->String {format!(r#"{{"schema":"virgostars-desktop-stars/1","provenance":"fictional fixture","stars":[{stars}]}}"#)}
    #[test] fn validates_desktop_catalogue_and_rejects_duplicates_and_incomplete_positions() {
        assert_eq!(parse_catalog(&catalog(STAR)).unwrap().len(),1);
        assert!(parse_catalog(&catalog(&format!("{STAR},{STAR}"))).is_none());
        assert!(parse_catalog(&catalog(&STAR.replace("\"raDeg\":40.0,", ""))).is_none());
        assert!(parse_catalog(&catalog(&STAR.replace("\"raDeg\":40.0", "\"raDeg\":360.0"))).is_none());
    }
    #[test] fn missing_or_invalid_catalogue_has_no_fallback() {
        assert!(catalogue(None).is_err());
        assert!(catalogue(Some(std::path::Path::new("nonexistent-fixed-star-catalog.json"))).is_err());
    }
}
