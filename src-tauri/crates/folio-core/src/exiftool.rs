use chrono::{DateTime, FixedOffset, NaiveDateTime};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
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
    /// Local wall-clock capture time (`YYYY-MM-DDTHH:MM:SS`)
    pub taken_at: Option<String>,
    /// UTC capture timestamp (`YYYY-MM-DDTHH:MM:SSZ`) when offset or UTC source is known
    pub taken_at_utc: Option<String>,
    /// Original timezone offset (e.g. "+02:00", "-07:00", "Z")
    pub taken_tz_offset: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<i64>,
    pub orientation: i64,
    pub video_rotation: i64,
    pub video_codec: Option<String>,
    pub is_hdr: bool,
    pub content_identifier: Option<String>,
    pub motion_photo_flag: bool,
    pub micro_video_offset: Option<u64>,
    pub motion_item_length: Option<u64>,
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
    let candidates = if cfg!(windows) {
        vec!["exiftool.exe", "exiftool"]
    } else {
        vec![
            "exiftool",
            "/usr/local/bin/exiftool",
            "/opt/homebrew/bin/exiftool",
            "/usr/bin/exiftool",
        ]
    };
    for cand in candidates {
        let p = PathBuf::from(cand);
        if p.is_absolute() && p.exists() {
            return Some(p);
        }
        let mut cmd = Command::new(cand);
        cmd.arg("-ver").stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Some(PathBuf::from(cand));
            }
        }
    }
    None
}

/// Persistent ExifTool process running in `-stay_open True -@ -` batch mode.
/// Uses `-json -G -n -struct -api QuickTimeUTC=1` so QuickTime `CreateDate` is preserved as UTC
/// while `Keys:CreationDate` retains its original local timezone offset.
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

fn normalize_tz_offset(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.eq_ignore_ascii_case("Z") || t == "+00:00" || t == "-00:00" || t == "+0000" {
        return Some("Z".to_string());
    }
    let bytes = t.as_bytes();
    if (bytes[0] == b'+' || bytes[0] == b'-') && bytes.len() == 6 && bytes[3] == b':' {
        if t[1..3].parse::<u32>().is_ok() && t[4..6].parse::<u32>().is_ok() {
            return Some(t.to_string());
        }
    }
    if (bytes[0] == b'+' || bytes[0] == b'-') && bytes.len() == 5 {
        if t[1..3].parse::<u32>().is_ok() && t[3..5].parse::<u32>().is_ok() {
            return Some(format!("{}:{}", &t[0..3], &t[3..5]));
        }
    }
    None
}

fn parse_fixed_offset(offset: &str) -> Option<FixedOffset> {
    if offset == "Z" {
        return FixedOffset::east_opt(0);
    }
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let clean = offset.trim_start_matches(['+', '-']);
    let (h_s, m_s) = clean.split_once(':')?;
    let h: i32 = h_s.parse().ok()?;
    let m: i32 = m_s.parse().ok()?;
    FixedOffset::east_opt(sign * (h * 3600 + m * 60))
}

/// Normalize an EXIF / QuickTime / XMP datetime string into `(local_iso, utc_iso, tz_offset)`.
/// If `explicit_offset` is provided (e.g. `EXIF:OffsetTimeOriginal`), applies it when the
/// datetime string itself has no embedded offset. If `is_utc_source` is true (e.g. QuickTime
/// `CreateDate`), marks offset as `"Z"` and populates `utc_iso`.
pub fn parse_datetime_with_tz(
    raw: &str,
    explicit_offset: Option<&str>,
    is_utc_source: bool,
) -> Option<(String, Option<String>, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.len() < 10 {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let date_part = if bytes.get(4) == Some(&b':') && bytes.get(7) == Some(&b':') {
        format!("{}-{}-{}", &trimmed[0..4], &trimmed[5..7], &trimmed[8..10])
    } else if bytes.get(4) == Some(&b'-') && bytes.get(7) == Some(&b'-') {
        trimmed[0..10].to_string()
    } else {
        return None;
    };

    if date_part == "0000-00-00" || date_part.starts_with("0000") {
        return None;
    }

    let time_part = if trimmed.len() >= 19 {
        &trimmed[11..19]
    } else {
        "00:00:00"
    };
    let local_iso = format!("{}T{}", date_part, time_part);
    let naive = NaiveDateTime::parse_from_str(&local_iso, "%Y-%m-%dT%H:%M:%S").ok()?;

    // Extract embedded timezone suffix after seconds (skipping optional fractional seconds like .123)
    let mut embedded_tz: Option<String> = None;
    if trimmed.len() > 19 {
        let rest = trimmed[19..].trim();
        let after_frac = if let Some(stripped) = rest.strip_prefix('.') {
            let digits_len = stripped.bytes().take_while(|b| b.is_ascii_digit()).count();
            &stripped[digits_len..]
        } else {
            rest
        };
        embedded_tz = normalize_tz_offset(after_frac);
    }

    let tz = embedded_tz
        .or_else(|| explicit_offset.and_then(normalize_tz_offset))
        .or_else(|| if is_utc_source { Some("Z".to_string()) } else { None });

    let utc_iso = tz.as_deref().and_then(|off| {
        let fo = parse_fixed_offset(off)?;
        let dt = DateTime::<FixedOffset>::from_naive_utc_and_offset(
            naive - chrono::Duration::seconds(fo.local_minus_utc() as i64),
            fo,
        );
        Some(dt.to_utc().format("%Y-%m-%dT%H:%M:%SZ").to_string())
    });

    Some((local_iso, utc_iso, tz))
}

/// Extract a capture date from common phone/camera filenames BEFORE falling back to file mtime.
/// Handles: `20241231_235959.jpg`, `IMG_20241231_235959.jpg`, `PXL_20241231_235959123.MP.jpg`,
/// `VID_20241231_235959.mp4`, `Screenshot_20241231-235959.png`, `2024-12-31 23.59.59.png`.
pub fn parse_date_from_filename(filename: &str) -> Option<String> {
    let b = filename.as_bytes();
    let n = b.len();

    // Pattern 1: YYYYMMDD[_-]HHMMSS (Samsung, Pixel, Android, WhatsApp, etc.)
    if n >= 15 {
        for i in 0..=(n - 15) {
            if (b[i] == b'1' || b[i] == b'2')
                && b[i..i + 8].iter().all(|c| c.is_ascii_digit())
                && (b[i + 8] == b'_' || b[i + 8] == b'-' || b[i + 8] == b' ')
                && b[i + 9..i + 15].iter().all(|c| c.is_ascii_digit())
            {
                let y: u32 = filename[i..i + 4].parse().ok()?;
                let mo: u32 = filename[i + 4..i + 6].parse().ok()?;
                let d: u32 = filename[i + 6..i + 8].parse().ok()?;
                let h: u32 = filename[i + 9..i + 11].parse().ok()?;
                let mi: u32 = filename[i + 11..i + 13].parse().ok()?;
                let s: u32 = filename[i + 13..i + 15].parse().ok()?;
                if (1990..=2100).contains(&y)
                    && (1..=12).contains(&mo)
                    && (1..=31).contains(&d)
                    && h < 24
                    && mi < 60
                    && s < 60
                {
                    let candidate = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", y, mo, d, h, mi, s);
                    if NaiveDateTime::parse_from_str(&candidate, "%Y-%m-%dT%H:%M:%S").is_ok() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    // Pattern 2: YYYY-MM-DD[_ T]HH[:.-]MM[:.-]SS (macOS/iOS screenshots, Dropbox Camera Uploads)
    if n >= 19 {
        for i in 0..=(n - 19) {
            if (b[i] == b'1' || b[i] == b'2')
                && b[i..i + 4].iter().all(|c| c.is_ascii_digit())
                && b[i + 4] == b'-'
                && b[i + 5..i + 7].iter().all(|c| c.is_ascii_digit())
                && b[i + 7] == b'-'
                && b[i + 8..i + 10].iter().all(|c| c.is_ascii_digit())
                && matches!(b[i + 10], b' ' | b'_' | b'T' | b'-')
                && b[i + 11..i + 13].iter().all(|c| c.is_ascii_digit())
                && matches!(b[i + 13], b':' | b'.' | b'-')
                && b[i + 14..i + 16].iter().all(|c| c.is_ascii_digit())
                && matches!(b[i + 16], b':' | b'.' | b'-')
                && b[i + 17..i + 19].iter().all(|c| c.is_ascii_digit())
            {
                let candidate = format!(
                    "{}-{}-{}T{}:{}:{}",
                    &filename[i..i + 4],
                    &filename[i + 5..i + 7],
                    &filename[i + 8..i + 10],
                    &filename[i + 11..i + 13],
                    &filename[i + 14..i + 16],
                    &filename[i + 17..i + 19]
                );
                if NaiveDateTime::parse_from_str(&candidate, "%Y-%m-%dT%H:%M:%S").is_ok() {
                    return Some(candidate);
                }
            }
        }
    }

    None
}

/// Parse QuickTime / Keys / Samsung `GPSCoordinates` strings in either:
/// - ISO 6709 format: `+37.7749-122.4194/` or `+37.7749-122.4194+015.0/`
/// - Space/comma-separated decimal degrees: `41.8897 12.4694 12.0` or `41.8897, -12.4694`
pub fn parse_gps_coordinates_string(raw: &str) -> Option<(f64, f64)> {
    let s = raw.trim().trim_end_matches('/');
    if s.is_empty() {
        return None;
    }

    // Space or comma separated numbers (ExifTool `-n` output for QuickTime:GPSCoordinates)
    let tokens: Vec<f64> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    if tokens.len() >= 2 {
        let (la, lo) = (tokens[0], tokens[1]);
        if (-90.0..=90.0).contains(&la) && (-180.0..=180.0).contains(&lo) && (la != 0.0 || lo != 0.0) {
            return Some((la, lo));
        }
    }

    // ISO 6709 compact format: `+37.7749-122.4194` or `+48.8566+002.3522+035.0`
    if s.starts_with('+') || s.starts_with('-') {
        let mut sign_positions = Vec::new();
        for (idx, ch) in s.char_indices() {
            if ch == '+' || ch == '-' {
                sign_positions.push(idx);
            }
        }
        if sign_positions.len() >= 2 {
            let lat_s = &s[sign_positions[0]..sign_positions[1]];
            let lon_end = sign_positions.get(2).copied().unwrap_or(s.len());
            let lon_s = &s[sign_positions[1]..lon_end];
            if let (Ok(la), Ok(lo)) = (lat_s.parse::<f64>(), lon_s.parse::<f64>()) {
                if (-90.0..=90.0).contains(&la)
                    && (-180.0..=180.0).contains(&lo)
                    && (la != 0.0 || lo != 0.0)
                {
                    return Some((la, lo));
                }
            }
        }
    }

    None
}

/// Strictly read-only byte-level detector for Samsung / Android Motion Photo embedded MP4 trailers.
/// Checks XMP `MicroVideoOffset` / `Container:ItemLength` first, then checks Samsung's
/// `MotionPhoto_Data` marker, validating that an authentic ISO BMFF `ftyp` box starts at the offset.
pub fn detect_motion_photo_video_offset(
    path: &Path,
    has_motion_flag: bool,
    micro_video_offset: Option<u64>,
    item_length: Option<u64>,
) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    if file_len < 64 {
        return None;
    }

    let check_mp4_at = |f: &mut File, pos: u64| -> bool {
        if pos + 12 > file_len {
            return false;
        }
        let mut hdr = [0u8; 12];
        if f.seek(SeekFrom::Start(pos)).is_err() || f.read_exact(&mut hdr).is_err() {
            return false;
        }
        &hdr[4..8] == b"ftyp"
    };

    // 1. Direct XMP offset from EOF (Google Camera MicroVideoOffset or MotionPhoto ItemLength)
    for len_from_eof in [micro_video_offset, item_length].into_iter().flatten() {
        if len_from_eof > 64 && len_from_eof < file_len {
            let candidate = file_len - len_from_eof;
            if check_mp4_at(&mut file, candidate) {
                return Some(candidate);
            }
        }
    }

    // 2. Samsung `MotionPhoto_Data` ASCII trailer marker (only scan when XMP indicates motion photo,
    // or scan trailing 8 MB chunk quickly if flagged).
    if !has_motion_flag {
        return None;
    }
    let scan_window = file_len.min(12 * 1024 * 1024);
    let start_pos = file_len - scan_window;
    let mut buf = vec![0u8; scan_window as usize];
    if file.seek(SeekFrom::Start(start_pos)).is_err() || file.read_exact(&mut buf).is_err() {
        return None;
    }

    let marker = b"MotionPhoto_Data";
    if let Some(pos) = buf.windows(marker.len()).position(|w| w == marker) {
        let after_marker = start_pos + (pos + marker.len()) as u64;
        if check_mp4_at(&mut file, after_marker) {
            return Some(after_marker);
        }
    }

    // Fallback: locate embedded `ftypmp42` / `ftypisom` / `ftypmp41` after JPEG EOI (`0xFF 0xD9`)
    for i in 4..buf.len().saturating_sub(8) {
        if &buf[i..i + 4] == b"ftyp" {
            let brand = &buf[i + 4..i + 8];
            if matches!(brand, b"mp42" | b"mp41" | b"isom" | b"qt  " | b"M4V ") {
                let candidate = start_pos + (i - 4) as u64;
                if candidate > 32 && check_mp4_at(&mut file, candidate) {
                    return Some(candidate);
                }
            }
        }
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

fn extract_motion_directory_length(obj: &serde_json::Map<String, Value>) -> Option<u64> {
    let dir = obj
        .get("XMP:Directory")
        .or_else(|| obj.get("XMP-Container:Directory"))?;
    let arr = dir.as_array()?;
    for entry in arr {
        let item = entry.get("Item").unwrap_or(entry);
        let Some(map) = item.as_object() else { continue };
        let mime = first_str(map, &["Mime", "ItemMime"]).unwrap_or_default();
        let semantic = first_str(map, &["Semantic", "ItemSemantic"]).unwrap_or_default();
        if mime.to_ascii_lowercase().starts_with("video/")
            || semantic.eq_ignore_ascii_case("MotionPhoto")
        {
            if let Some(len) = first_i64(map, &["Length", "ItemLength"]) {
                if len > 64 {
                    return Some(len as u64);
                }
            }
        }
    }
    None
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

    // 1. Capture date + timezone offset priority:
    //    (a) EXIF:DateTimeOriginal + EXIF:OffsetTimeOriginal / OffsetTime
    //    (b) QuickTime / Keys CreationDate (includes local capture timezone offset!)
    //    (c) QuickTime CreateDate / MediaCreateDate (UTC per QuickTime spec)
    //    (d) EXIF:CreateDate / XMP:DateCreated / IPTC:DateCreated
    let exif_offset = first_str(
        obj,
        &[
            "EXIF:OffsetTimeOriginal",
            "EXIF:OffsetTime",
            "EXIF:OffsetTimeDigitized",
        ],
    );

    let parsed_dt = first_str(obj, &["EXIF:DateTimeOriginal"])
        .and_then(|d| parse_datetime_with_tz(&d, exif_offset.as_deref(), false))
        .or_else(|| {
            first_str(obj, &["QuickTime:CreationDate", "Keys:CreationDate"])
                .and_then(|d| parse_datetime_with_tz(&d, None, false))
        })
        .or_else(|| {
            first_str(
                obj,
                &[
                    "QuickTime:CreateDate",
                    "QuickTime:MediaCreateDate",
                    "QuickTime:TrackCreateDate",
                ],
            )
            .and_then(|d| parse_datetime_with_tz(&d, None, true))
        })
        .or_else(|| {
            first_str(
                obj,
                &[
                    "EXIF:CreateDate",
                    "XMP:DateCreated",
                    "XMP:CreateDate",
                    "XMP-xmp:CreateDate",
                    "IPTC:DateCreated",
                ],
            )
            .and_then(|d| parse_datetime_with_tz(&d, exif_offset.as_deref(), false))
        });

    if let Some((local_iso, utc_iso, tz)) = parsed_dt {
        meta.taken_at = Some(local_iso);
        meta.taken_at_utc = utc_iso;
        meta.taken_tz_offset = tz;
    }

    // Camera & lens
    meta.camera_make = first_str(obj, &["EXIF:Make", "QuickTime:Make", "Keys:Make", "XMP:Make"]);
    meta.camera_model = first_str(
        obj,
        &[
            "EXIF:Model",
            "QuickTime:Model",
            "Keys:Model",
            "QuickTime:AndroidModel",
            "XMP:Model",
        ],
    );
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

    // Orientation (photos) and Rotation matrix (videos)
    meta.orientation = first_i64(obj, &["EXIF:Orientation"]).unwrap_or(1);
    let raw_rot = first_i64(
        obj,
        &["Composite:Rotation", "QuickTime:Rotation", "Track1:Rotation"],
    )
    .unwrap_or(0);
    meta.video_rotation = ((raw_rot % 360) + 360) % 360;

    // Video codec & HDR detection (HEVC / Dolby Vision / HLG / HDR10+)
    meta.video_codec = first_str(
        obj,
        &[
            "QuickTime:CompressorID",
            "Track1:CompressorID",
            "QuickTime:CompressorName",
            "QuickTime:VideoCodec",
        ],
    );
    let transfer = first_str(
        obj,
        &[
            "QuickTime:ColorTransferCharacteristics",
            "QuickTime:TransferCharacteristics",
            "Track1:ColorTransferCharacteristics",
            "QuickTime:TransferFunction",
            "XMP:HDRFormat",
            "EXIF:HDRHeadroom",
            "QuickTime:DolbyVisionProfile",
        ],
    );
    if let Some(ref tf) = transfer {
        let low = tf.to_ascii_lowercase();
        if low.contains("hlg")
            || low.contains("2084")
            || low.contains("pq")
            || low.contains("arib")
            || low.contains("dolby")
            || low.contains("hdr")
            || matches!(tf.trim(), "16" | "18")
        {
            meta.is_hdr = true;
        }
    }
    if obj.contains_key("QuickTime:DolbyVisionVersion")
        || obj.contains_key("QuickTime:MasteringDisplayColorVolume")
        || obj.contains_key("QuickTime:ContentLightLevel")
    {
        meta.is_hdr = true;
    }

    // iPhone Live Photo ContentIdentifier
    meta.content_identifier = first_str(
        obj,
        &[
            "MakerNotes:ContentIdentifier",
            "Apple:ContentIdentifier",
            "QuickTime:ContentIdentifier",
            "Keys:ContentIdentifier",
            "Composite:ContentIdentifier",
        ],
    );

    // Samsung / Google Motion Photo detection
    let mp_flag = first_i64(obj, &["XMP:MotionPhoto", "XMP:MicroVideo"]).unwrap_or(0);
    meta.micro_video_offset = first_i64(
        obj,
        &[
            "XMP:MicroVideoOffset",
            "XMP-GCamera:MicroVideoOffset",
            "Trailer:EmbeddedVideoOffset",
            "Samsung:EmbeddedVideoOffset",
        ],
    )
    .and_then(|v| if v > 0 { Some(v as u64) } else { None });
    meta.motion_item_length = extract_motion_directory_length(obj);
    meta.motion_photo_flag = mp_flag > 0
        || meta.micro_video_offset.is_some()
        || meta.motion_item_length.is_some()
        || obj.contains_key("Trailer:EmbeddedVideo")
        || obj.contains_key("Samsung:MotionPhotoVideo")
        || obj.contains_key("XMP:MotionPhotoVideo")
        || obj.contains_key("XMP:MotionPhotoPresentationTimestampUs");

    // Dimensions (swap logical display dimensions for 90°/270° rotated videos or EXIF orientation 5..8)
    let raw_w = first_i64(
        obj,
        &[
            "File:ImageWidth",
            "EXIF:ExifImageWidth",
            "QuickTime:ImageWidth",
            "QuickTime:SourceImageWidth",
            "PNG:ImageWidth",
        ],
    )
    .unwrap_or(0);
    let raw_h = first_i64(
        obj,
        &[
            "File:ImageHeight",
            "EXIF:ExifImageHeight",
            "QuickTime:ImageHeight",
            "QuickTime:SourceImageHeight",
            "PNG:ImageHeight",
        ],
    )
    .unwrap_or(0);
    let swaps_axes = matches!(meta.orientation, 5..=8) || matches!(meta.video_rotation, 90 | 270);
    if swaps_axes && raw_w > 0 && raw_h > 0 {
        meta.width = raw_h;
        meta.height = raw_w;
    } else {
        meta.width = raw_w;
        meta.height = raw_h;
    }

    meta.duration_sec = first_f64(
        obj,
        &[
            "QuickTime:Duration",
            "QuickTime:MediaDuration",
            "Composite:Duration",
            "Track1:TrackDuration",
        ],
    );

    // GPS: EXIF numeric pairs + QuickTime/Keys/Samsung GPSCoordinates strings
    let lat = first_f64(
        obj,
        &[
            "Composite:GPSLatitude",
            "EXIF:GPSLatitude",
            "QuickTime:GPSLatitude",
            "Keys:GPSLatitude",
            "XMP:GPSLatitude",
        ],
    );
    let lon = first_f64(
        obj,
        &[
            "Composite:GPSLongitude",
            "EXIF:GPSLongitude",
            "QuickTime:GPSLongitude",
            "Keys:GPSLongitude",
            "XMP:GPSLongitude",
        ],
    );
    if let (Some(la), Some(lo)) = (lat, lon) {
        if (-90.0..=90.0).contains(&la) && (-180.0..=180.0).contains(&lo) && (la != 0.0 || lo != 0.0) {
            meta.lat = Some(la);
            meta.lon = Some(lo);
        }
    } else if let Some(coord_str) = first_str(
        obj,
        &[
            "QuickTime:GPSCoordinates",
            "Keys:GPSCoordinates",
            "UserData:GPSCoordinates",
            "Composite:GPSPosition",
            "XMP:GPSPosition",
        ],
    ) {
        if let Some((la, lo)) = parse_gps_coordinates_string(&coord_str) {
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

    for raw in collect_string_list(
        obj.get("XMP:HierarchicalSubject")
            .or_else(|| obj.get("XMP-lr:HierarchicalSubject")),
    ) {
        let parts: Vec<&str> = raw.split('|').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !parts.is_empty() {
            let full = parts.join(" > ");
            if let Some(last) = parts.last() {
                leaf_names.insert(last.to_lowercase());
            }
            tag_set.insert(full);
        }
    }

    for raw in collect_string_list(
        obj.get("XMP:TagsList")
            .or_else(|| obj.get("XMP-digiKam:TagsList")),
    ) {
        let parts: Vec<&str> = raw.split('/').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !parts.is_empty() {
            let full = parts.join(" > ");
            if let Some(last) = parts.last() {
                leaf_names.insert(last.to_lowercase());
            }
            tag_set.insert(full);
        }
    }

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
    if let Some(mwg) = obj
        .get("XMP:RegionInfo")
        .or_else(|| obj.get("XMP-mwg-rs:RegionInfo"))
    {
        faces.extend(parse_mwg_faces(mwg));
    }
    if let Some(ms) = obj
        .get("XMP:RegionInfoMP")
        .or_else(|| obj.get("XMP-MP:RegionInfo"))
    {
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
            "EXIF:OffsetTimeOriginal": "+02:00",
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
        assert_eq!(parsed.taken_tz_offset.as_deref(), Some("+02:00"));
        assert_eq!(parsed.taken_at_utc.as_deref(), Some("2025-05-14T16:42:11Z"));
        assert_eq!(parsed.camera_model.as_deref(), Some("Leica Q3"));
        assert_eq!(parsed.rating, 5);
        assert!(parsed.tag_paths.contains(&"Travel > Italy > Rome".to_string()));
        assert!(parsed.tag_paths.contains(&"Events > Summer".to_string()));
        assert!(parsed.tag_paths.contains(&"Street".to_string()));
        assert!(!parsed.tag_paths.contains(&"Rome".to_string()));
        assert_eq!(parsed.faces.len(), 2);
    }

    #[test]
    fn parses_phone_timezones_iso6709_gps_hdr_rotation_live_and_filename_dates() {
        // iPhone HDR portrait MOV with QuickTime CreationDate + ISO 6709 GPS + ContentIdentifier
        let iphone_mov = json!({
            "SourceFile": "/Phone/IMG_1234.MOV",
            "QuickTime:CreationDate": "2025:08:10 21:15:30-07:00",
            "QuickTime:CreateDate": "2025:08:11 04:15:30",
            "QuickTime:GPSCoordinates": "+37.7749-122.4194+015.0/",
            "QuickTime:Rotation": 90,
            "QuickTime:ImageWidth": 3840,
            "QuickTime:ImageHeight": 2160,
            "QuickTime:CompressorID": "hvc1",
            "QuickTime:ColorTransferCharacteristics": "ARIB STD-B67 (HLG)",
            "QuickTime:Duration": 14.5,
            "Keys:ContentIdentifier": "ABCD-1234-LIVE"
        });
        let parsed = parse_exiftool_record(&iphone_mov);
        assert_eq!(parsed.taken_at.as_deref(), Some("2025-08-10T21:15:30"));
        assert_eq!(parsed.taken_tz_offset.as_deref(), Some("-07:00"));
        assert_eq!(parsed.taken_at_utc.as_deref(), Some("2025-08-11T04:15:30Z"));
        assert!((parsed.lat.unwrap() - 37.7749).abs() < 1e-4);
        assert!((parsed.lon.unwrap() + 122.4194).abs() < 1e-4);
        assert_eq!(parsed.video_rotation, 90);
        // Portrait 90 deg rotation swaps 3840x2160 -> 2160x3840 logical display size
        assert_eq!(parsed.width, 2160);
        assert_eq!(parsed.height, 3840);
        assert!(parsed.is_hdr);
        assert_eq!(parsed.video_codec.as_deref(), Some("hvc1"));
        assert_eq!(parsed.content_identifier.as_deref(), Some("ABCD-1234-LIVE"));

        // Filename date fallbacks
        assert_eq!(
            parse_date_from_filename("20241231_235959.jpg").as_deref(),
            Some("2024-12-31T23:59:59")
        );
        assert_eq!(
            parse_date_from_filename("IMG_20241231_081522_edited.jpg").as_deref(),
            Some("2024-12-31T08:15:22")
        );
        assert_eq!(
            parse_date_from_filename("Screenshot_20250601-120533.png").as_deref(),
            Some("2025-06-01T12:05:33")
        );
        assert_eq!(
            parse_date_from_filename("2025-04-02 14.33.10.png").as_deref(),
            Some("2025-04-02T14:33:10")
        );
    }
}
