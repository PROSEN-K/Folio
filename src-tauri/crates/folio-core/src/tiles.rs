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
