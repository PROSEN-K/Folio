use std::fs;
use std::path::Path;

struct MapLabel {
    name: &'static str,
    lat: f64,
    lon: f64,
    min_zoom: u32,
    is_region: bool,
}

const LABELS: &[MapLabel] = &[
    MapLabel { name: "EUROPE", lat: 50.5, lon: 14.0, min_zoom: 2, is_region: true },
    MapLabel { name: "ASIA", lat: 44.0, lon: 92.0, min_zoom: 2, is_region: true },
    MapLabel { name: "AFRICA", lat: 6.0, lon: 21.0, min_zoom: 2, is_region: true },
    MapLabel { name: "NORTH AMERICA", lat: 46.0, lon: -102.0, min_zoom: 2, is_region: true },
    MapLabel { name: "SOUTH AMERICA", lat: -16.0, lon: -59.0, min_zoom: 2, is_region: true },
    MapLabel { name: "London", lat: 51.5074, lon: -0.1278, min_zoom: 3, is_region: false },
    MapLabel { name: "Paris", lat: 48.8566, lon: 2.3522, min_zoom: 3, is_region: false },
    MapLabel { name: "Rome", lat: 41.9028, lon: 12.4964, min_zoom: 3, is_region: false },
    MapLabel { name: "Tokyo", lat: 35.6762, lon: 139.6503, min_zoom: 3, is_region: false },
    MapLabel { name: "New York", lat: 40.7128, lon: -74.006, min_zoom: 2, is_region: false },
    MapLabel { name: "Sydney", lat: -33.8688, lon: 151.2093, min_zoom: 3, is_region: false },
];

const LAND_POLYS: &[&[(f64, f64)]] = &[
    &[
        (-9.5, 37.0), (-5.5, 36.0), (-1.0, 37.6), (3.2, 42.4), (7.5, 43.8), (13.8, 45.6),
        (19.5, 40.4), (29.0, 41.2), (39.5, 47.2), (44.0, 56.0), (42.0, 66.5), (20.0, 69.5),
        (5.2, 61.5), (10.6, 59.9), (8.5, 55.0), (1.8, 50.9), (-4.5, 48.4), (-9.2, 43.0),
    ],
    &[
        (7.5, 43.8), (9.2, 44.4), (11.2, 42.4), (13.7, 41.2), (15.6, 38.1),
        (18.4, 40.1), (14.2, 42.5), (12.6, 44.4), (13.6, 45.7), (9.5, 46.5),
    ],
    &[(-24.4, 65.5), (-18.5, 66.1), (-13.6, 65.1), (-16.2, 64.0), (-22.7, 63.8)],
    &[
        (130.9, 34.0), (135.4, 34.6), (139.7, 35.4), (141.6, 38.6),
        (141.3, 41.4), (137.2, 37.3), (133.0, 35.5),
    ],
    &[
        (29.0, 41.2), (50.0, 40.0), (60.0, 25.0), (78.0, 8.2), (100.0, 13.5),
        (104.0, 1.5), (121.5, 24.5), (126.0, 35.0), (142.0, 54.0), (175.0, 66.0),
        (100.0, 73.0), (44.0, 66.5),
    ],
    &[
        (-17.5, 14.8), (-5.8, 35.8), (10.8, 37.2), (32.5, 31.2), (51.3, 11.8),
        (33.0, -26.0), (20.0, -34.8), (9.2, -1.0), (-16.0, 11.5),
    ],
    &[
        (-166.0, 60.5), (-136.0, 57.5), (-124.2, 40.0), (-105.0, 20.0), (-83.0, 9.0),
        (-97.5, 25.5), (-81.0, 25.2), (-70.0, 42.0), (-60.0, 46.5), (-82.0, 63.0),
        (-156.0, 71.2),
    ],
    &[
        (-79.5, 9.0), (-62.0, 10.5), (-35.0, -6.0), (-48.5, -26.0),
        (-68.0, -54.5), (-74.5, -46.0), (-81.0, -5.0),
    ],
    &[(114.0, -22.0), (142.5, -11.0), (153.5, -28.0), (146.0, -39.0), (115.2, -34.2)],
];

fn lon_lat_to_pixel(lon: f64, lat: f64, z: u32, tx: u32, ty: u32) -> (f64, f64) {
    let n = (1u64 << z) as f64;
    let world_x = ((lon + 180.0) / 360.0) * n;
    let lat_rad = lat.to_radians();
    let world_y = ((1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / std::f64::consts::PI) / 2.0) * n;
    ((world_x - tx as f64) * 256.0, (world_y - ty as f64) * 256.0)
}

pub fn get_or_generate_offline_tile(tile_dir: &Path, z: u32, x: u32, y: u32) -> Vec<u8> {
    let safe_z = z.min(18);
    let max_coord = 1u32.checked_shl(safe_z).unwrap_or(u32::MAX);
    let safe_x = x % max_coord.max(1);
    let safe_y = y.min(max_coord.saturating_sub(1));

    let dir = tile_dir.join(safe_z.to_string()).join(safe_x.to_string());
    let file_path = dir.join(format!("{}.svg", safe_y));
    if let Ok(bytes) = fs::read(&file_path) {
        return bytes;
    }

    let mut land_svg = String::new();
    for poly in LAND_POLYS {
        let pts: Vec<String> = poly
            .iter()
            .map(|(lon, lat)| {
                let (px, py) = lon_lat_to_pixel(*lon, *lat, safe_z, safe_x, safe_y);
                format!("{:.1},{:.1}", px, py)
            })
            .collect();
        land_svg.push_str(&format!(
            r##"<polygon points="{}" fill="#222732" stroke="#394252" stroke-width="1.1" stroke-linejoin="round" />"##,
            pts.join(" ")
        ));
    }

    let mut label_svg = String::new();
    for lbl in LABELS {
        if safe_z < lbl.min_zoom || (lbl.is_region && safe_z > 6) {
            continue;
        }
        let (px, py) = lon_lat_to_pixel(lbl.lon, lbl.lat, safe_z, safe_x, safe_y);
        if (-60.0..=316.0).contains(&px) && (-20.0..=276.0).contains(&py) {
            if lbl.is_region {
                label_svg.push_str(&format!(
                    r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" fill="#59647A" font-family="sans-serif" font-size="9" font-weight="600" letter-spacing="1.6">{}</text>"##,
                    px, py, lbl.name
                ));
            } else {
                label_svg.push_str(&format!(
                    r##"<circle cx="{:.1}" cy="{:.1}" r="2.2" fill="#8B96AB" /><text x="{:.1}" y="{:.1}" fill="#B2BAC9" font-family="sans-serif" font-size="10.5">{}</text>"##,
                    px, py, px + 6.0, py + 3.5, lbl.name
                ));
            }
        }
    }

    let svg = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><rect width="256" height="256" fill="#13171F" /><line x1="0" y1="0" x2="256" y2="0" stroke="#1F2531" stroke-width="0.6" /><line x1="0" y1="0" x2="0" y2="256" stroke="#1F2531" stroke-width="0.6" /><g>{}</g><g>{}</g></svg>"##,
        land_svg, label_svg
    );

    let bytes = svg.into_bytes();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(&file_path, &bytes);
    bytes
}

pub fn count_cached_tiles(tile_dir: &Path) -> usize {
    walkdir::WalkDir::new(tile_dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .count()
}

// ---------------------------------------------------------------------------------------------
// Real OpenStreetMap raster tiles, fetched on demand and cached on disk.
//
// Follows the OSM tile usage policy: on-demand only (no bulk pre-fetching), a descriptive
// User-Agent, at most 2 simultaneous connections, cached copies re-used, back-off when offline,
// visible attribution in the UI. If the network is unavailable the placeholder SVG tile is served,
// so the map keeps working offline with whatever has been cached.
// ---------------------------------------------------------------------------------------------

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const OSM_MAX_ZOOM: u32 = 18;
const OSM_TILE_USER_AGENT: &str = concat!(
    "Folio/",
    env!("CARGO_PKG_VERSION"),
    " (desktop photo library; https://github.com/PROSEN-K/Folio)"
);
const OSM_REFRESH_AFTER: Duration = Duration::from_secs(14 * 24 * 3600);
const OSM_MAX_PARALLEL: usize = 2;
const OSM_BACKOFF_MS: u64 = 60_000;
const OSM_MAX_TILE_BYTES: u64 = 2 * 1024 * 1024;

static OSM_BACKOFF_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static OSM_GATE: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

pub struct TileResponse {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

/// Only tiles that exist in the standard slippy-map scheme are ever requested or cached.
pub fn is_valid_tile_coord(z: u32, x: u32, y: u32) -> bool {
    z <= OSM_MAX_ZOOM && (x as u64) < (1u64 << z) && (y as u64) < (1u64 << z)
}

pub fn osm_cache_path(tile_dir: &Path, z: u32, x: u32, y: u32) -> PathBuf {
    tile_dir
        .join("osm")
        .join(z.to_string())
        .join(x.to_string())
        .join(format!("{}.png", y))
}

fn is_png(b: &[u8]) -> bool {
    b.len() > 8 && b[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Network tiles are on unless `FOLIO_OFFLINE_TILES=1`.
pub fn network_tiles_enabled() -> bool {
    std::env::var("FOLIO_OFFLINE_TILES")
        .map(|v| v.trim() != "1")
        .unwrap_or(true)
}

/// Fetch one tile from tile.openstreetmap.org (max 2 in flight, 60 s back-off after a failure).
pub fn fetch_osm_tile_http(z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    if now_ms() < OSM_BACKOFF_UNTIL_MS.load(Ordering::Relaxed) {
        return Err("tile server back-off active".into());
    }
    {
        let (lock, cv) = &OSM_GATE;
        let mut active = lock.lock().map_err(|_| "tile gate poisoned".to_string())?;
        while *active >= OSM_MAX_PARALLEL {
            active = cv.wait(active).map_err(|_| "tile gate poisoned".to_string())?;
        }
        *active += 1;
    }
    let url = format!("https://tile.openstreetmap.org/{}/{}/{}.png", z, x, y);
    let result = (|| -> Result<Vec<u8>, String> {
        use std::io::Read;
        let resp = ureq::get(&url)
            .header("User-Agent", OSM_TILE_USER_AGENT)
            .config()
            .timeout_global(Some(Duration::from_secs(8)))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let mut buf = Vec::new();
        resp.into_body()
            .into_reader()
            .take(OSM_MAX_TILE_BYTES)
            .read_to_end(&mut buf)
            .map_err(|e| e.to_string())?;
        Ok(buf)
    })();
    {
        let (lock, cv) = &OSM_GATE;
        if let Ok(mut active) = lock.lock() {
            *active = active.saturating_sub(1);
        }
        cv.notify_one();
    }
    if result.is_err() {
        OSM_BACKOFF_UNTIL_MS.store(now_ms() + OSM_BACKOFF_MS, Ordering::Relaxed);
    }
    result
}

/// Cache-first tile lookup. `fetch` is injected so the logic is testable without a network.
/// Order: fresh cached PNG -> network fetch (validated as PNG, written atomically) ->
/// stale cached PNG -> generated offline placeholder.
pub fn get_tile_with<F>(tile_dir: &Path, z: u32, x: u32, y: u32, fetch: Option<F>) -> TileResponse
where
    F: Fn(u32, u32, u32) -> Result<Vec<u8>, String>,
{
    let placeholder = |dir: &Path| TileResponse {
        bytes: get_or_generate_offline_tile(dir, z, x, y),
        content_type: "image/svg+xml",
    };
    if !is_valid_tile_coord(z, x, y) {
        return placeholder(tile_dir);
    }
    let path = osm_cache_path(tile_dir, z, x, y);
    let mut stale: Option<Vec<u8>> = None;
    if let Ok(bytes) = fs::read(&path) {
        if is_png(&bytes) {
            let fresh = fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .map(|age| age < OSM_REFRESH_AFTER)
                .unwrap_or(false);
            if fresh || fetch.is_none() {
                return TileResponse { bytes, content_type: "image/png" };
            }
            stale = Some(bytes);
        }
    }
    if let Some(f) = fetch {
        if let Ok(bytes) = f(z, x, y) {
            if is_png(&bytes) {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let tmp = path.with_extension(format!("tmp{}", std::process::id()));
                if fs::write(&tmp, &bytes).is_ok() && fs::rename(&tmp, &path).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
                return TileResponse { bytes, content_type: "image/png" };
            }
        }
    }
    if let Some(bytes) = stale {
        return TileResponse { bytes, content_type: "image/png" };
    }
    placeholder(tile_dir)
}

/// Production entry point used by the `folio://` tile protocol.
pub fn get_tile(tile_dir: &Path, z: u32, x: u32, y: u32) -> TileResponse {
    if network_tiles_enabled() {
        get_tile_with(tile_dir, z, x, y, Some(fetch_osm_tile_http))
    } else {
        get_tile_with(tile_dir, z, x, y, None::<fn(u32, u32, u32) -> Result<Vec<u8>, String>>)
    }
}

/// Number of real OpenStreetMap tiles cached on disk (placeholders are not counted).
pub fn count_cached_osm_tiles(tile_dir: &Path) -> usize {
    walkdir::WalkDir::new(tile_dir.join("osm"))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_file()
                && e.path().extension().map(|x| x == "png").unwrap_or(false)
        })
        .count()
}

#[cfg(test)]
mod osm_tests {
    use super::*;
    use std::cell::Cell;

    fn png() -> Vec<u8> {
        let mut v = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        v.extend_from_slice(&[0u8; 32]);
        v
    }
    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("folio_tiles_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn coordinate_validation_blocks_out_of_range_tiles() {
        assert!(is_valid_tile_coord(0, 0, 0));
        assert!(is_valid_tile_coord(18, (1 << 18) - 1, 5));
        assert!(!is_valid_tile_coord(19, 0, 0));
        assert!(!is_valid_tile_coord(2, 4, 0));
        assert!(!is_valid_tile_coord(2, 0, 4));
    }

    #[test]
    fn fetched_tile_is_cached_and_second_request_uses_no_network() {
        let dir = tmp("cache");
        let calls = Cell::new(0);
        let fetch = |_z: u32, _x: u32, _y: u32| {
            calls.set(calls.get() + 1);
            Ok(png())
        };
        let r1 = get_tile_with(&dir, 5, 10, 12, Some(&fetch));
        assert_eq!(r1.content_type, "image/png");
        assert_eq!(calls.get(), 1);
        assert!(osm_cache_path(&dir, 5, 10, 12).is_file());
        let r2 = get_tile_with(&dir, 5, 10, 12, Some(&fetch));
        assert_eq!(r2.content_type, "image/png");
        assert_eq!(calls.get(), 1, "fresh cached tile must not hit the network");
        assert_eq!(count_cached_osm_tiles(&dir), 1);
    }

    #[test]
    fn offline_or_bad_response_falls_back_to_placeholder_and_caches_nothing() {
        let dir = tmp("offline");
        let failing = |_z: u32, _x: u32, _y: u32| Err::<Vec<u8>, String>("offline".into());
        assert_eq!(get_tile_with(&dir, 4, 3, 3, Some(&failing)).content_type, "image/svg+xml");
        let html = |_z: u32, _x: u32, _y: u32| {
            Ok::<Vec<u8>, String>(b"<html>blocked</html> padding".to_vec())
        };
        assert_eq!(get_tile_with(&dir, 4, 3, 3, Some(&html)).content_type, "image/svg+xml");
        assert_eq!(count_cached_osm_tiles(&dir), 0);
        let no_net = None::<fn(u32, u32, u32) -> Result<Vec<u8>, String>>;
        assert_eq!(get_tile_with(&dir, 4, 3, 3, no_net).content_type, "image/svg+xml");
    }

    #[test]
    fn invalid_coordinates_never_reach_the_network() {
        let dir = tmp("invalid");
        let calls = Cell::new(0);
        let fetch = |_z: u32, _x: u32, _y: u32| {
            calls.set(calls.get() + 1);
            Ok(png())
        };
        let r = get_tile_with(&dir, 30, 1, 1, Some(&fetch));
        assert_eq!(r.content_type, "image/svg+xml");
        assert_eq!(calls.get(), 0);
    }
}
