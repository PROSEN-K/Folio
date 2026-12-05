//! Address search and reverse lookup through OpenStreetMap Nominatim.
//!
//! Follows the Nominatim usage policy: user-triggered requests only (no autocomplete-as-you-type),
//! at most one request per second, a descriptive User-Agent. The only data sent is the address text
//! the user typed, or the coordinates they picked on the map.

use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const USER_AGENT: &str = concat!(
    "Folio/",
    env!("CARGO_PKG_VERSION"),
    " (desktop photo library; https://github.com/PROSEN-K/Folio)"
);
const MIN_INTERVAL: Duration = Duration::from_millis(1100);
const MAX_QUERY_CHARS: usize = 200;

static LAST_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeoHit {
    pub display_name: String,
    pub lat: f64,
    pub lon: f64,
}

fn coord_ok(lat: f64, lon: f64) -> bool {
    lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

/// Parse a Nominatim `jsonv2` search response (array of objects with string lat/lon).
pub fn parse_search_response(body: &str) -> Vec<GeoHit> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|it| {
            let lat = it.get("lat")?.as_str()?.parse::<f64>().ok()?;
            let lon = it.get("lon")?.as_str()?.parse::<f64>().ok()?;
            let name = it.get("display_name")?.as_str()?.trim().to_string();
            (coord_ok(lat, lon) && !name.is_empty()).then_some(GeoHit {
                display_name: name,
                lat,
                lon,
            })
        })
        .collect()
}

/// Parse a Nominatim reverse response into a short label ("City, Country" when possible).
pub fn parse_reverse_response(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("error").is_some() {
        return None;
    }
    if let Some(addr) = v.get("address") {
        let pick = |keys: &[&str]| -> Option<String> {
            keys.iter()
                .find_map(|k| addr.get(*k).and_then(|x| x.as_str()))
                .map(|s| s.to_string())
        };
        let place = pick(&["city", "town", "village", "municipality", "hamlet", "suburb", "county", "state"]);
        let country = pick(&["country"]);
        match (place, country) {
            (Some(p), Some(c)) => return Some(format!("{}, {}", p, c)),
            (Some(p), None) => return Some(p),
            (None, Some(c)) => return Some(c),
            _ => {}
        }
    }
    v.get("display_name")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

fn throttle() {
    let wait = {
        let mut last = LAST_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let wait = match *last {
            Some(t) => MIN_INTERVAL.saturating_sub(now.duration_since(t)),
            None => Duration::ZERO,
        };
        *last = Some(now + wait);
        wait
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

fn http_get(url: &str, params: &[(&str, &str)]) -> Result<String, String> {
    throttle();
    let mut req = ureq::get(url).header("User-Agent", USER_AGENT);
    for (k, v) in params {
        req = req.query(k, v);
    }
    let mut resp = req
        .config()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .call()
        .map_err(|e| format!("Address lookup failed (offline?): {}", e))?;
    resp.body_mut()
        .read_to_string()
        .map_err(|e| format!("Address lookup failed: {}", e))
}

pub fn search(query: &str) -> Result<Vec<GeoHit>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err("Address is too long".into());
    }
    let body = http_get(
        "https://nominatim.openstreetmap.org/search",
        &[("q", q), ("format", "jsonv2"), ("limit", "5")],
    )?;
    Ok(parse_search_response(&body))
}

pub fn reverse(lat: f64, lon: f64) -> Result<Option<String>, String> {
    if !coord_ok(lat, lon) {
        return Err("Invalid coordinates".into());
    }
    let (lat_s, lon_s) = (format!("{:.6}", lat), format!("{:.6}", lon));
    let body = http_get(
        "https://nominatim.openstreetmap.org/reverse",
        &[("lat", &lat_s), ("lon", &lon_s), ("format", "jsonv2"), ("zoom", "14")],
    )?;
    Ok(parse_reverse_response(&body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_results_and_skips_bad_entries() {
        let body = r#"[
            {"lat":"41.8933203","lon":"12.4829321","display_name":"Rome, Lazio, Italy"},
            {"lat":"abc","lon":"1","display_name":"broken"},
            {"lat":"95","lon":"1","display_name":"out of range"},
            {"lat":"48.8566","lon":"2.3522","display_name":"Paris, France"}
        ]"#;
        let hits = parse_search_response(body);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].display_name, "Rome, Lazio, Italy");
        assert!((hits[1].lat - 48.8566).abs() < 1e-9);
        assert!(parse_search_response("not json").is_empty());
        assert!(parse_search_response("{}").is_empty());
    }

    #[test]
    fn reverse_prefers_city_and_country() {
        let body = r#"{"display_name":"Via X, Rome, Italy","address":{"city":"Rome","country":"Italy","road":"Via X"}}"#;
        assert_eq!(parse_reverse_response(body).as_deref(), Some("Rome, Italy"));
        let village = r#"{"display_name":"d","address":{"village":"Vernazza","country":"Italy"}}"#;
        assert_eq!(parse_reverse_response(village).as_deref(), Some("Vernazza, Italy"));
        let no_addr = r#"{"display_name":"Somewhere"}"#;
        assert_eq!(parse_reverse_response(no_addr).as_deref(), Some("Somewhere"));
        assert_eq!(parse_reverse_response(r#"{"error":"Unable to geocode"}"#), None);
    }

    #[test]
    fn rejects_invalid_coordinates_without_network() {
        assert!(reverse(100.0, 0.0).is_err());
        assert!(reverse(0.0, f64::NAN).is_err());
        assert!(search("   ").unwrap().is_empty());
        assert!(search(&"x".repeat(500)).is_err());
    }
}
