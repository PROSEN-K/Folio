use image::imageops::FilterType;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// Generates a 480px JPEG thumbnail inside `thumb_dir` keyed by `fast_hash`.
/// Strictly read-only on `source_path`. Returns the thumbnail filename (`<hash>.jpg`).
pub fn ensure_thumbnail(
    source_path: &Path,
    thumb_dir: &Path,
    fast_hash: &str,
    media_type: &str,
    format: &str,
    orientation: i64,
) -> Option<String> {
    let thumb_file = format!("{}.jpg", fast_hash);
    let dest = thumb_dir.join(&thumb_file);
    if dest.exists() {
        return Some(thumb_file);
    }
    let _ = fs::create_dir_all(thumb_dir);

    if media_type == "video" {
        if generate_video_thumb_ffmpeg(source_path, &dest) {
            return Some(thumb_file);
        }
        return None;
    }

    if format.eq_ignore_ascii_case("HEIC") {
        // Try macOS native `sips` first, then `ffmpeg`
        if generate_heic_thumb_native(source_path, &dest) {
            return Some(thumb_file);
        }
        if generate_image_thumb_ffmpeg(source_path, &dest) {
            return Some(thumb_file);
        }
        // Fallback if file is actually JPEG-encoded with .heic extension
        if generate_jpeg_thumb_rust(source_path, &dest, orientation) {
            return Some(thumb_file);
        }
        return None;
    }

    if generate_jpeg_thumb_rust(source_path, &dest, orientation) {
        return Some(thumb_file);
    }
    if generate_image_thumb_ffmpeg(source_path, &dest) {
        return Some(thumb_file);
    }
    None
}

fn generate_jpeg_thumb_rust(source: &Path, dest: &Path, orientation: i64) -> bool {
    let Ok(img) = image::open(source) else {
        return false;
    };
    let oriented = match orientation {
        3 => img.rotate180(),
        6 => img.rotate90(),
        8 => img.rotate270(),
        2 => img.fliph(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        7 => img.rotate270().fliph(),
        _ => img,
    };
    let resized = oriented.resize(480, 480, FilterType::Triangle);
    let rgb = resized.to_rgb8();
    let Ok(mut out) = fs::File::create(dest) else {
        return false;
    };
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    encoder.encode_image(&rgb).is_ok()
}

fn generate_video_thumb_ffmpeg(source: &Path, dest: &Path) -> bool {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-ss",
        "00:00:00.5",
        "-i",
    ])
    .arg(source)
    .args([
        "-vframes",
        "1",
        "-vf",
        "scale=480:-2",
        "-q:v",
        "4",
    ])
    .arg(dest)
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    cmd.status().map(|s| s.success() && dest.exists()).unwrap_or(false)
}

fn generate_image_thumb_ffmpeg(source: &Path, dest: &Path) -> bool {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-i"])
        .arg(source)
        .args(["-vf", "scale=480:-2", "-q:v", "4"])
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    cmd.status().map(|s| s.success() && dest.exists()).unwrap_or(false)
}

fn generate_heic_thumb_native(source: &Path, dest: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        return Command::new("sips")
            .args(["-Z", "480", "-s", "format", "jpeg"])
            .arg(source)
            .arg("--out")
            .arg(dest)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success() && dest.exists())
            .unwrap_or(false);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (source, dest);
        false
    }
}
