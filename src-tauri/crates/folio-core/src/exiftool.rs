use serde_json::Value;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ExifToolError {
    #[error("ExifTool binary not found. Place exiftool in PATH or bundle as Tauri sidecar.")]
    NotFound,
    #[error("Failed to spawn ExifTool: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("Failed to parse ExifTool JSON output: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone)]
pub struct ImportedFace {
    pub name: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub source: String, // "xmp_mwg" or "ms_photo"
}

#[derive(Debug, Clone, Default)]
pub struct ImportedMetadata {
    pub source_file: String,
    pub taken_at: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<i64>,
    pub orientation: i64,
    pub width: i64,
    pub height: i64,
    pub duration_sec: Option<f64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: Option<String>,
    pub rating: i64,
    pub tag_paths: Vec<String>,
    pub faces: Vec<ImportedFace>,
}

/// Locate ExifTool executable (explicit sidecar path, FOLIO_EXIFTOOL_PATH env var, or PATH).
pub fn resolve_exiftool_path(preferred: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = preferred {
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(env_path) = std::env::var("FOLIO_EXIFTOOL_PATH") {
        let p = PathBuf::from(env_path);
        if p.exists() {
            return Some(p);
        }
    }
    // Check common sidecar / PATH names
    let candidates = if cfg!(windows) {
        vec!["exiftool.exe", "exiftool"]
    } else {
        vec!["exiftool", "/usr/local/bin/exiftool", "/opt/homebrew/bin/exiftool", "/usr/bin/exiftool"]
    };
    for cand in candidates {
        let p = PathBuf::from(cand);
        if p.is_absolute() && p.exists() {
            return Some(p);
        }
        if let Ok(out) = Command::new(cand).arg("-ver").stdout(Stdio::piped()).stderr(Stdio::null()).output() {
            if out.status.success() {
                return Some(PathBuf::from(cand));
            }
        }
    }
    None
}

/// Persistent ExifTool process running in `-stay_open True -@ -` batch mode.
/// Reads metadata with `-json -G -n -struct` so all numeric fields (GPS, FNumber, ExposureTime,
/// Orientation, Region Area) are unformatted numbers and structured XMP face regions stay nested.
pub struct ExifToolWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    seq: u64,
}

impl ExifToolWorker {
    pub fn spawn(binary_path: &Path) -> Result<Self, ExifToolError> {
        let mut cmd = Command::new(binary_path);
        cmd.args([
            "-stay_open",
            "True",
            "-@",
            "-",
            "-common_args",
            "-json",
            "-G",
            "-n",
            "-struct",
            "-charset",
            "filename=UTF8",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| {
            ExifToolError::Spawn(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "stdin unavailable",
            ))
        })?;
        let stdout = BufReader::new(child.stdout.take().ok_or_else(|| {
            ExifToolError::Spawn(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "stdout unavailable",
            ))
        })?);

        Ok(Self {
            child,
            stdin,
            stdout,
            seq: 0,
        })
    }

    /// Reads metadata for a batch of paths in one stay_open roundtrip.
    pub fn read_batch(&mut self, paths: &[PathBuf]) -> Result<Vec<ImportedMetadata>, ExifToolError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }

        self.seq += 1;
        let seq = self.seq;
        let sentinel = format!("{{ready{}}}", seq);

        for p in paths {
            writeln!(self.stdin, "{}", p.to_string_lossy())?;
        }
        writeln!(self.stdin, "-execute{}", seq)?;
        self.stdin.flush()?;

        let mut json_buf = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            let n = self.stdout.read_line(&mut line)?;
            if n == 0 {
                break;
            }
            let trimmed_line = line.trim();
            if trimmed_line == sentinel {
                break;
            }
            if let Some(prefix) = trimmed_line.strip_suffix(&sentinel) {
                if !prefix.is_empty() {
                    json_buf.push_str(prefix);
                    json_buf.push('\n');
                }
                break;
            }
            json_buf.push_str(&line);
        }

        let trimmed = json_buf.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        let records: Vec<Value> = serde_json::from_str(trimmed)?;
        Ok(records.iter().map(parse_exiftool_record).collect())
    }
}

impl Drop for ExifToolWorker {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "-stay_open\nFalse");
        let _ = self.stdin.flush();
        let _ = self.child.wait();
    }
}

fn first_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            match v {
                Value::String(s) if !s.trim().is_empty() => return Some(s.trim().to_string()),
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn first_f64(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(n) = v.as_f64() {
                if n.is_finite() {
                    return Some(n);
                }
            } else if let Some(s) = v.as_str() {
                if let Ok(n) = s.trim().parse::<f64>() {
                    if n.is_finite() {
                        return Some(n);
                    }
                }
            }
        }
    }
    None
}

fn first_i64(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<i64> {
    first_f64(obj, keys).map(|v| v.round() as i64)
}

fn normalize_exif_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 10 {
        return None;
    }
    // ExifTool dates often look like "2025:05:14 18:42:11" or "2025:05:14 18:42:11+02:00"
    let bytes = trimmed.as_bytes();
    if bytes.get(4) == Some(&b':') && bytes.get(7) == Some(&b':') {
        let date_part = format!(
            "{}-{}-{}",
            &trimmed[0..4],
            &trimmed[5..7],
            &trimmed[8..10]
        );
        if date_part == "0000-00-00" {
            return None;
        }
        let time_part = if trimmed.len() >= 19 {
            &trimmed[11..19]
        } else {
            "00:00:00"
        };
        return Some(format!("{}T{}", date_part, time_part));
    }
    if trimmed.contains('T') && trimmed.len() >= 19 {
        return Some(trimmed[0..19].to_string());
    }
    None
}

fn collect_string_list(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                vec![]
            } else {
                vec![t.to_string()]
            }
        }
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| match v {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

fn format_shutter(sec: f64) -> String {
    if sec <= 0.0 {
        return String::new();
    }
    if sec < 1.0 {
        let denom = (1.0 / sec).round() as i64;
        format!("1/{}s", denom.max(1))
    } else if (sec - sec.round()).abs() < 0.05 {
        format!("{}s", sec.round() as i64)
    } else {
        format!("{:.1}s", sec)
    }
}

fn parse_mwg_faces(region_info: &Value) -> Vec<ImportedFace> {
    let mut out = Vec::new();
    let Some(list) = region_info.get("RegionList").and_then(|v| v.as_array()) else {
        return out;
    };
    for region in list {
        let Some(obj) = region.as_object() else {
            continue;
        };
        let region_type = obj.get("Type").and_then(|v| v.as_str()).unwrap_or("Face");
        if !region_type.eq_ignore_ascii_case("Face") {
            continue;
        }
        let name = obj
            .get("Name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let Some(area) = obj.get("Area").and_then(|v| v.as_object()) else {
            continue;
        };
        let Some(cx) = first_f64(area, &["X"]) else { continue };
        let Some(cy) = first_f64(area, &["Y"]) else { continue };
        let Some(w) = first_f64(area, &["W"]) else { continue };
        let Some(h) = first_f64(area, &["H"]) else { continue };
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        // MWG-RS Area (X, Y) is the center of the box; convert to normalized top-left (x, y)
        let x = (cx - w / 2.0).clamp(0.0, 1.0);
        let y = (cy - h / 2.0).clamp(0.0, 1.0);
        out.push(ImportedFace {
            name,
            x,
            y,
            w: w.clamp(0.0, 1.0 - x),
            h: h.clamp(0.0, 1.0 - y),
            source: "xmp_mwg".to_string(),
        });
    }
    out
}

fn parse_ms_photo_faces(region_info: &Value) -> Vec<ImportedFace> {
    let mut out = Vec::new();
    let Some(list) = region_info.get("Regions").and_then(|v| v.as_array()) else {
        return out;
    };
    for region in list {
        let Some(obj) = region.as_object() else {
            continue;
        };
        let name = obj
            .get("PersonDisplayName")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let Some(rect_str) = obj.get("Rectangle").and_then(|v| v.as_str()) else {
            continue;
        };
        let nums: Vec<f64> = rect_str
            .split(',')
            .filter_map(|p| p.trim().parse::<f64>().ok())
            .collect();
        if nums.len() != 4 {
            continue;
        }
        let (x, y, w, h) = (
            nums[0].clamp(0.0, 1.0),
            nums[1].clamp(0.0, 1.0),
            nums[2].clamp(0.0, 1.0),
            nums[3].clamp(0.0, 1.0),
        );
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        out.push(ImportedFace {
            name,
            x,
            y,
            w: w.min(1.0 - x),
            h: h.min(1.0 - y),
            source: "ms_photo".to_string(),
        });
    }
    out
}

/// Parse a single ExifTool `-json -G -n -struct` JSON object into structured `ImportedMetadata`.
pub fn parse_exiftool_record(val: &Value) -> ImportedMetadata {
    let mut meta = ImportedMetadata {
        orientation: 1,
        ..Default::default()
    };
    let Some(obj) = val.as_object() else {
        return meta;
    };

    meta.source_file = first_str(obj, &["SourceFile"]).unwrap_or_default();

    // Capture Date
    if let Some(raw_date) = first_str(
        obj,
        &[
            "EXIF:DateTimeOriginal",
            "QuickTime:CreateDate",
            "QuickTime:MediaCreateDate",
            "EXIF:CreateDate",
            "XMP:DateCreated",
            "XMP:CreateDate",
            "XMP-xmp:CreateDate",
            "IPTC:DateCreated",
        ],
    ) {
        meta.taken_at = normalize_exif_date(&raw_date);
    }

    // Camera & lens
    meta.camera_make = first_str(obj, &["EXIF:Make", "QuickTime:Make", "XMP:Make"]);
    meta.camera_model = first_str(obj, &["EXIF:Model", "QuickTime:Model", "XMP:Model"]);
    meta.lens_model = first_str(
        obj,
        &["EXIF:LensModel", "Composite:LensID", "XMP:Lens", "XMP-aux:Lens"],
    );

    if let Some(fl) = first_f64(obj, &["EXIF:FocalLength", "Composite:FocalLength35efl"]) {
        if fl > 0.0 {
            meta.focal_length = Some(format!("{}mm", fl.round() as i64));
        }
    }
    if let Some(fnum) = first_f64(obj, &["EXIF:FNumber", "Composite:Aperture"]) {
        if fnum > 0.0 {
            meta.aperture = Some(format!("f/{:.1}", fnum).replace(".0", ""));
        }
    }
    if let Some(exp) = first_f64(obj, &["EXIF:ExposureTime", "Composite:ShutterSpeed"]) {
        let formatted = format_shutter(exp);
        if !formatted.is_empty() {
            meta.shutter_speed = Some(formatted);
        }
    }
    meta.iso = first_i64(obj, &["EXIF:ISO", "EXIF:RecommendedExposureIndex"]);
    meta.orientation = first_i64(obj, &["EXIF:Orientation", "QuickTime:Rotation"]).unwrap_or(1);

    meta.width = first_i64(
        obj,
        &[
            "File:ImageWidth",
            "EXIF:ExifImageWidth",
            "QuickTime:ImageWidth",
            "QuickTime:SourceImageWidth",
        ],
    )
    .unwrap_or(0);
    meta.height = first_i64(
        obj,
        &[
            "File:ImageHeight",
            "EXIF:ExifImageHeight",
            "QuickTime:ImageHeight",
            "QuickTime:SourceImageHeight",
        ],
    )
    .unwrap_or(0);

    meta.duration_sec = first_f64(obj, &["QuickTime:Duration", "Composite:Duration", "Track1:TrackDuration"]);

    // GPS (-n ensures signed decimal degrees in Composite:GPSLatitude / EXIF:GPSLatitude)
    let lat = first_f64(obj, &["Composite:GPSLatitude", "EXIF:GPSLatitude", "QuickTime:GPSLatitude", "XMP:GPSLatitude"]);
    let lon = first_f64(obj, &["Composite:GPSLongitude", "EXIF:GPSLongitude", "QuickTime:GPSLongitude", "XMP:GPSLongitude"]);
    if let (Some(la), Some(lo)) = (lat, lon) {
        if (-90.0..=90.0).contains(&la) && (-180.0..=180.0).contains(&lo) && (la != 0.0 || lo != 0.0) {
            meta.lat = Some(la);
            meta.lon = Some(lo);
        }
    }

    // Location name if present in IPTC/XMP
    let loc_parts: Vec<String> = [
        first_str(obj, &["XMP:Sub-location", "IPTC:Sub-location"]),
        first_str(obj, &["XMP:City", "IPTC:City"]),
        first_str(obj, &["XMP:Country", "IPTC:Country-PrimaryLocationName"]),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !loc_parts.is_empty() {
        meta.location_name = Some(loc_parts.join(", "));
    }

    // Rating (XMP:Rating / EXIF:Rating, clamped 0..=5)
    if let Some(r) = first_i64(obj, &["XMP:Rating", "XMP-xmp:Rating", "EXIF:Rating"]) {
        meta.rating = r.clamp(0, 5);
    }

    // Hierarchical tags: Lightroom (|) and digiKam (/)
    let mut tag_set = HashSet::<String>::new();
    let mut leaf_names = HashSet::<String>::new();

    for raw in collect_string_list(obj.get("XMP:HierarchicalSubject").or_else(|| obj.get("XMP-lr:HierarchicalSubject"))) {
        let parts: Vec<&str> = raw.split('|').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !parts.is_empty() {
            let full = parts.join(" > ");
            if let Some(last) = parts.last() {
                leaf_names.insert(last.to_lowercase());
            }
            tag_set.insert(full);
        }
    }

    for raw in collect_string_list(obj.get("XMP:TagsList").or_else(|| obj.get("XMP-digiKam:TagsList"))) {
        let parts: Vec<&str> = raw.split('/').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !parts.is_empty() {
            let full = parts.join(" > ");
            if let Some(last) = parts.last() {
                leaf_names.insert(last.to_lowercase());
            }
            tag_set.insert(full);
        }
    }

    // Flat XMP:Subject / IPTC:Keywords (skip duplicates already covered by hierarchical leaf)
    for key in ["XMP:Subject", "XMP-dc:Subject", "IPTC:Keywords"] {
        for kw in collect_string_list(obj.get(key)) {
            if !leaf_names.contains(&kw.to_lowercase()) {
                tag_set.insert(kw);
            }
        }
    }

    let mut tag_paths: Vec<String> = tag_set.into_iter().collect();
    tag_paths.sort();
    meta.tag_paths = tag_paths;

    // Face regions: MWG-RS + Microsoft Photo
    let mut faces = Vec::new();
    if let Some(mwg) = obj.get("XMP:RegionInfo").or_else(|| obj.get("XMP-mwg-rs:RegionInfo")) {
        faces.extend(parse_mwg_faces(mwg));
    }
    if let Some(ms) = obj.get("XMP:RegionInfoMP").or_else(|| obj.get("XMP-MP:RegionInfo")) {
        for ms_face in parse_ms_photo_faces(ms) {
            let dup = faces.iter().any(|existing| {
                existing.name == ms_face.name
                    && (existing.x - ms_face.x).abs() < 0.08
                    && (existing.y - ms_face.y).abs() < 0.08
            });
            if !dup {
                faces.push(ms_face);
            }
        }
    }
    meta.faces = faces;

    meta
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_hierarchical_tags_rating_gps_and_both_face_schemas() {
        let sample = json!({
            "SourceFile": "/Photos/rome.jpg",
            "EXIF:DateTimeOriginal": "2025:05:14 18:42:11",
            "EXIF:Make": "Leica",
            "EXIF:Model": "Leica Q3",
            "EXIF:LensModel": "Summilux 28mm f/1.7 ASPH",
            "EXIF:FocalLength": 28.0,
            "EXIF:FNumber": 2.0,
            "EXIF:ExposureTime": 0.002,
            "EXIF:ISO": 100,
            "EXIF:Orientation": 1,
            "File:ImageWidth": 6000,
            "File:ImageHeight": 4000,
            "Composite:GPSLatitude": 41.8897,
            "Composite:GPSLongitude": 12.4694,
            "XMP:Rating": 5,
            "XMP:HierarchicalSubject": ["Travel|Italy|Rome"],
            "XMP:TagsList": ["Events/Summer"],
            "IPTC:Keywords": ["Rome", "Street"],
            "XMP:RegionInfo": {
                "RegionList": [
                    {
                        "Name": "Elena Conti",
                        "Type": "Face",
                        "Area": { "X": 0.50, "Y": 0.40, "W": 0.20, "H": 0.30 }
                    }
                ]
            },
            "XMP:RegionInfoMP": {
                "Regions": [
                    {
                        "PersonDisplayName": "Marco Bellini",
                        "Rectangle": "0.10, 0.20, 0.15, 0.25"
                    }
                ]
            }
        });

        let parsed = parse_exiftool_record(&sample);
        assert_eq!(parsed.taken_at.as_deref(), Some("2025-05-14T18:42:11"));
        assert_eq!(parsed.camera_model.as_deref(), Some("Leica Q3"));
        assert_eq!(parsed.focal_length.as_deref(), Some("28mm"));
        assert_eq!(parsed.aperture.as_deref(), Some("f/2"));
        assert_eq!(parsed.shutter_speed.as_deref(), Some("1/500s"));
        assert_eq!(parsed.rating, 5);
        assert_eq!(parsed.lat, Some(41.8897));
        assert_eq!(parsed.lon, Some(12.4694));
        assert!(parsed.tag_paths.contains(&"Travel > Italy > Rome".to_string()));
        assert!(parsed.tag_paths.contains(&"Events > Summer".to_string()));
        assert!(parsed.tag_paths.contains(&"Street".to_string()));
        // "Rome" is leaf of "Travel > Italy > Rome", so not duplicated flat
        assert!(!parsed.tag_paths.contains(&"Rome".to_string()));

        assert_eq!(parsed.faces.len(), 2);
        let elena = parsed.faces.iter().find(|f| f.name.as_deref() == Some("Elena Conti")).unwrap();
        assert_eq!(elena.source, "xmp_mwg");
        assert!((elena.x - 0.40).abs() < 1e-6);
        assert!((elena.y - 0.25).abs() < 1e-6);

        let marco = parsed.faces.iter().find(|f| f.name.as_deref() == Some("Marco Bellini")).unwrap();
        assert_eq!(marco.source, "ms_photo");
        assert!((marco.x - 0.10).abs() < 1e-6);
        assert!((marco.y - 0.20).abs() < 1e-6);
    }
}
