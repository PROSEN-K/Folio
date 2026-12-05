use crate::db::{DbError, FolioDb};
use crate::models::ThumbProgress;
use image::imageops::FilterType;
use image::DynamicImage;
use rayon::prelude::*;
use rusqlite::params;
use std::fs::{self, File};
use std::io::{self, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub const GRID_THUMB_PX: u32 = 256;
pub const PREVIEW_THUMB_PX: u32 = 1024;
pub const FULL_PREVIEW_PX: u32 = 2560;

/// Locate FFmpeg binary (bundled LGPL sidecar override, FOLIO_FFMPEG_PATH, or PATH).
pub fn resolve_ffmpeg_path(preferred: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = preferred {
        if p.exists() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(env_path) = std::env::var("FOLIO_FFMPEG_PATH") {
        let p = PathBuf::from(env_path);
        if p.exists() {
            return Some(p);
        }
    }
    let candidates = if cfg!(windows) {
        vec!["ffmpeg.exe", "ffmpeg"]
    } else {
        vec![
            "ffmpeg",
            "/opt/homebrew/bin/ffmpeg",
            "/usr/local/bin/ffmpeg",
            "/usr/bin/ffmpeg",
        ]
    };
    for cand in candidates {
        let p = PathBuf::from(cand);
        if p.is_absolute() && p.exists() {
            return Some(p);
        }
        let mut cmd = Command::new(cand);
        cmd.arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_windows_console(&mut cmd);
        if let Ok(st) = cmd.status() {
            if st.success() {
                return Some(PathBuf::from(cand));
            }
        }
    }
    None
}

pub fn resolve_ffprobe_path(ffmpeg_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(ff) = ffmpeg_path {
        if let Some(parent) = ff.parent() {
            let probe = if cfg!(windows) {
                parent.join("ffprobe.exe")
            } else {
                parent.join("ffprobe")
            };
            if probe.exists() {
                return Some(probe);
            }
        }
    }
    let cand = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let mut cmd = Command::new(cand);
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_windows_console(&mut cmd);
    if cmd.status().map(|s| s.success()).unwrap_or(false) {
        Some(PathBuf::from(cand))
    } else {
        None
    }
}

pub fn probe_video_duration_ffprobe(ffmpeg_path: Option<&Path>, source: &Path) -> Option<f64> {
    let probe = resolve_ffprobe_path(ffmpeg_path)?;
    let mut cmd = Command::new(probe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=noprint_wrappers=1:nokey=1",
    ])
    .arg(source)
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    hide_windows_console(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
}

fn hide_windows_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

pub fn apply_exif_orientation(img: DynamicImage, orientation: i64) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

fn encode_jpeg_atomic(img: &DynamicImage, max_edge: u32, quality: u8, dest: &Path) -> bool {
    let resized = if img.width().max(img.height()) > max_edge {
        img.resize(max_edge, max_edge, FilterType::Triangle)
    } else {
        img.clone()
    };
    let rgb = resized.to_rgb8();
    let tmp = dest.with_extension(format!("tmp.{}.jpg", std::process::id()));
    let Ok(mut out) = File::create(&tmp) else {
        return false;
    };
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    if encoder.encode_image(&rgb).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    drop(out);
    fs::rename(&tmp, dest).is_ok()
}

/// Native Windows Imaging Component (WIC) HEIC decoder.
/// Works natively when Microsoft's HEIF / HEVC Image Extensions are installed on Windows 11,
/// without spawning an external process. Falls back to bundled LGPL FFmpeg if WIC cannot decode.
#[cfg(target_os = "windows")]
fn decode_heic_wic(source: &Path) -> Option<DynamicImage> {
    use image::RgbImage;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wide_path: Vec<u16> = source
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide_path.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat24bppRGB,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = w.checked_mul(3)?;
        let buf_len = (stride as usize).checked_mul(h as usize)?;
        let mut buf = vec![0u8; buf_len];
        converter.CopyPixels(std::ptr::null(), stride, &mut buf).ok()?;
        let rgb = RgbImage::from_raw(w, h, buf)?;
        Some(DynamicImage::ImageRgb8(rgb))
    }
}

#[cfg(not(target_os = "windows"))]
fn decode_heic_wic(_source: &Path) -> Option<DynamicImage> {
    None
}

#[cfg(target_os = "macos")]
fn sips_dimensions(source: &Path) -> Option<(u32, u32)> {
    let out = Command::new("sips").args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(source).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let get = |key: &str| -> Option<u32> {
        text.lines().find(|l| l.trim_start().starts_with(key))?.split(':').nth(1)?.trim().parse().ok()
    };
    Some((get("pixelWidth")?, get("pixelHeight")?))
}

fn render_heic_sips(source: &Path, dest: &Path, max_edge: u32, quality: u8, orientation: i64) -> bool {
    #[cfg(target_os = "macos")]
    {
        let ok = Command::new("sips")
            .args([
                "-Z",
                &max_edge.to_string(),
                "-s",
                "format",
                "jpeg",
                "-s",
                "formatOptions",
                &quality.to_string(),
            ])
            .arg(source)
            .arg("--out")
            .arg(dest)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success() && dest.exists())
            .unwrap_or(false);
        if ok && matches!(orientation, 5..=8) {
            // sips honours HEIF `irot` but ignores a bare EXIF Orientation tag. If the output still has
            // the stored (unrotated) aspect ratio, apply the EXIF rotation ourselves.
            if let (Some((sw, sh)), Ok((ow, oh))) =
                (sips_dimensions(source), image::image_dimensions(dest))
            {
                if sw != sh && (sw > sh) == (ow > oh) {
                    if let Ok(img) = image::open(dest) {
                        let _ = encode_jpeg_atomic(
                            &apply_exif_orientation(img, orientation),
                            max_edge,
                            quality,
                            dest,
                        );
                    }
                }
            }
        }
        return ok;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (source, dest, max_edge, quality, orientation);
        false
    }
}

/// Fallback HEIC renderer on Linux hosts whose system FFmpeg predates FFmpeg 7.0 HEIF demuxing.
/// Uses system `heif-convert` or ImageMagick `convert` if installed; no-op on macOS/Windows.
#[cfg(target_os = "linux")]
fn render_heic_linux_fallback(source: &Path, dest: &Path, max_edge: u32, quality: u8) -> bool {
    let resize_arg = format!("{}x{}>", max_edge, max_edge);
    let q_arg = quality.to_string();
    let ok = Command::new("convert")
        .arg(source)
        .args(["-resize", &resize_arg, "-quality", &q_arg])
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success() && dest.exists())
        .unwrap_or(false);
    if ok {
        return true;
    }
    Command::new("heif-convert")
        .args(["-q", &q_arg])
        .arg(source)
        .arg(dest)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success() && dest.exists())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn render_heic_linux_fallback(_source: &Path, _dest: &Path, _max_edge: u32, _quality: u8) -> bool {
    false
}

fn run_ffmpeg_still_render(
    ffmpeg_bin: &Path,
    source: &Path,
    dest: &Path,
    max_edge: u32,
    is_hdr: bool,
    seek_sec: Option<f64>,
    qscale: &str,
) -> bool {
    let scale_filter = format!(
        "scale='if(gte(iw,ih),min({},iw),-2)':'if(gte(iw,ih),-2,min({},ih))'",
        max_edge, max_edge
    );
    let hdr_filter = format!(
        "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p,{}",
        scale_filter
    );

    let filters_to_try: Vec<&str> = if is_hdr {
        vec![&hdr_filter, &scale_filter]
    } else {
        vec![&scale_filter]
    };

    for vf in filters_to_try {
        let mut cmd = Command::new(ffmpeg_bin);
        cmd.args(["-y", "-loglevel", "error"]);
        if let Some(ss) = seek_sec {
            cmd.args(["-ss", &format!("{:.3}", ss)]);
        }
        cmd.arg("-i")
            .arg(source)
            .args(["-frames:v", "1", "-vf", vf, "-q:v", qscale])
            .arg(dest)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_windows_console(&mut cmd);
        if cmd.status().map(|s| s.success() && dest.exists()).unwrap_or(false) {
            return true;
        }
    }
    false
}

/// Generate BOTH 256px grid thumbnail and 1024px preview thumbnail keyed by content hash.
/// Strictly read-only on `source_path`. Returns `<hash>.jpg` if generation succeeded.
pub fn ensure_thumbnails_pair(
    source_path: &Path,
    thumb_256_dir: &Path,
    thumb_1024_dir: &Path,
    fast_hash: &str,
    media_type: &str,
    format: &str,
    orientation: i64,
    duration_sec: Option<f64>,
    is_hdr: bool,
    ffmpeg_bin: Option<&Path>,
) -> Option<String> {
    let thumb_file = format!("{}.jpg", fast_hash);
    let dest_256 = thumb_256_dir.join(&thumb_file);
    let dest_1024 = thumb_1024_dir.join(&thumb_file);

    if dest_256.exists() && dest_1024.exists() {
        return Some(thumb_file);
    }
    let _ = fs::create_dir_all(thumb_256_dir);
    let _ = fs::create_dir_all(thumb_1024_dir);

    // 1. Video poster frame at 10% of real duration (auto-rotated by FFmpeg, HDR tone-mapped)
    if media_type == "video" {
        let ff = ffmpeg_bin?;
        let dur = duration_sec
            .filter(|d| *d > 0.0)
            .or_else(|| probe_video_duration_ffprobe(Some(ff), source_path))
            .unwrap_or(5.0);
        let seek_sec = (dur * 0.10).clamp(0.0, (dur - 0.1).max(0.0));
        if run_ffmpeg_still_render(ff, source_path, &dest_1024, PREVIEW_THUMB_PX, is_hdr, Some(seek_sec), "3") {
            if let Ok(poster) = image::open(&dest_1024) {
                let _ = encode_jpeg_atomic(&poster, GRID_THUMB_PX, 80, &dest_256);
            }
            if dest_256.exists() {
                return Some(thumb_file);
            }
        }
        // Fallback seek at 0s if short/unseekable container
        if run_ffmpeg_still_render(ff, source_path, &dest_1024, PREVIEW_THUMB_PX, is_hdr, Some(0.0), "3") {
            if let Ok(poster) = image::open(&dest_1024) {
                let _ = encode_jpeg_atomic(&poster, GRID_THUMB_PX, 80, &dest_256);
            }
            if dest_256.exists() {
                return Some(thumb_file);
            }
        }
        return None;
    }

    // 2. HEIC / HEIF photos: macOS `sips` -> Windows WIC -> bundled LGPL FFmpeg -> Rust fallback
    if format.eq_ignore_ascii_case("HEIC") {
        // macOS native sips (respects EXIF orientation natively)
        if render_heic_sips(source_path, &dest_1024, PREVIEW_THUMB_PX, 84, orientation) {
            if let Ok(img) = image::open(&dest_1024) {
                if encode_jpeg_atomic(&img, GRID_THUMB_PX, 80, &dest_256) {
                    return Some(thumb_file);
                }
            }
        }
        // Windows native WIC (uses Microsoft HEIF/HEVC Image Extensions when installed)
        if let Some(wic_img) = decode_heic_wic(source_path) {
            let oriented = apply_exif_orientation(wic_img, orientation);
            if encode_jpeg_atomic(&oriented, PREVIEW_THUMB_PX, 84, &dest_1024)
                && encode_jpeg_atomic(&oriented, GRID_THUMB_PX, 80, &dest_256)
            {
                return Some(thumb_file);
            }
        }
        // Bundled LGPL FFmpeg fallback (works on Windows without HEIF extension & Linux)
        if let Some(ff) = ffmpeg_bin {
            if run_ffmpeg_still_render(ff, source_path, &dest_1024, PREVIEW_THUMB_PX, is_hdr, None, "3") {
                if let Ok(img) = image::open(&dest_1024) {
                    let oriented = apply_exif_orientation(img, orientation);
                    let _ = encode_jpeg_atomic(&oriented, PREVIEW_THUMB_PX, 84, &dest_1024);
                    if encode_jpeg_atomic(&oriented, GRID_THUMB_PX, 80, &dest_256) {
                        return Some(thumb_file);
                    }
                }
            }
        }
        // Linux fallback when system FFmpeg predates FFmpeg 7.0 HEIF demuxing
        if render_heic_linux_fallback(source_path, &dest_1024, PREVIEW_THUMB_PX, 84) {
            if let Ok(img) = image::open(&dest_1024) {
                let oriented = apply_exif_orientation(img, orientation);
                let _ = encode_jpeg_atomic(&oriented, PREVIEW_THUMB_PX, 84, &dest_1024);
                if encode_jpeg_atomic(&oriented, GRID_THUMB_PX, 80, &dest_256) {
                    return Some(thumb_file);
                }
            }
        }
    }

    // 3. JPG / JPEG / PNG (and fallback if a .heic is actually JPEG-encoded)
    if let Ok(img) = image::open(source_path) {
        let oriented = apply_exif_orientation(img, orientation);
        if encode_jpeg_atomic(&oriented, PREVIEW_THUMB_PX, 84, &dest_1024)
            && encode_jpeg_atomic(&oriented, GRID_THUMB_PX, 80, &dest_256)
        {
            return Some(thumb_file);
        }
    }

    // Last-resort FFmpeg decode for unusual JPEG/PNG subformats
    if let Some(ff) = ffmpeg_bin {
        if run_ffmpeg_still_render(ff, source_path, &dest_1024, PREVIEW_THUMB_PX, is_hdr, None, "3") {
            if let Ok(img) = image::open(&dest_1024) {
                let oriented = apply_exif_orientation(img, orientation);
                let _ = encode_jpeg_atomic(&oriented, PREVIEW_THUMB_PX, 84, &dest_1024);
                if encode_jpeg_atomic(&oriented, GRID_THUMB_PX, 80, &dest_256) {
                    return Some(thumb_file);
                }
            }
        }
    }

    None
}

/// On-demand cached full-resolution JPEG preview (2560px long edge, quality 85, EXIF-oriented,
/// HDR tone-mapped) so Windows WebView2 displays HEIC photos crisply at full size.
pub fn ensure_full_preview_2560(
    source_path: &Path,
    preview_2560_dir: &Path,
    fast_hash: &str,
    orientation: i64,
    is_hdr: bool,
    ffmpeg_bin: Option<&Path>,
) -> Option<PathBuf> {
    let dest = preview_2560_dir.join(format!("{}.jpg", fast_hash));
    if dest.exists() {
        return Some(dest);
    }
    let _ = fs::create_dir_all(preview_2560_dir);

    if render_heic_sips(source_path, &dest, FULL_PREVIEW_PX, 85, orientation) {
        return Some(dest);
    }
    if let Some(wic_img) = decode_heic_wic(source_path) {
        let oriented = apply_exif_orientation(wic_img, orientation);
        if encode_jpeg_atomic(&oriented, FULL_PREVIEW_PX, 85, &dest) {
            return Some(dest);
        }
    }
    if let Some(ff) = ffmpeg_bin {
        if run_ffmpeg_still_render(ff, source_path, &dest, FULL_PREVIEW_PX, is_hdr, None, "2") {
            if orientation != 1 {
                if let Ok(img) = image::open(&dest) {
                    let oriented = apply_exif_orientation(img, orientation);
                    let _ = encode_jpeg_atomic(&oriented, FULL_PREVIEW_PX, 85, &dest);
                }
            }
            return Some(dest);
        }
    }
    if render_heic_linux_fallback(source_path, &dest, FULL_PREVIEW_PX, 85) {
        if orientation != 1 {
            if let Ok(img) = image::open(&dest) {
                let oriented = apply_exif_orientation(img, orientation);
                let _ = encode_jpeg_atomic(&oriented, FULL_PREVIEW_PX, 85, &dest);
            }
        }
        return Some(dest);
    }
    if let Ok(img) = image::open(source_path) {
        let oriented = apply_exif_orientation(img, orientation);
        if encode_jpeg_atomic(&oriented, FULL_PREVIEW_PX, 85, &dest) {
            return Some(dest);
        }
    }
    None
}

/// On-demand cached H.264 SDR MP4 preview for HEVC/H.265 or HDR phone videos that the host
/// WebView cannot play natively. Uses LGPL/OS-native encoders (VideoToolbox on macOS,
/// MediaFoundation `h264_mf` on Windows, `libopenh264` or `libx264` fallback).
pub fn ensure_h264_preview(
    source_path: &Path,
    video_cache_dir: &Path,
    fast_hash: &str,
    is_hdr: bool,
    ffmpeg_bin: Option<&Path>,
) -> Option<PathBuf> {
    let dest = video_cache_dir.join(format!("{}.mp4", fast_hash));
    if dest.exists() {
        return Some(dest);
    }
    let ff = ffmpeg_bin?;
    let _ = fs::create_dir_all(video_cache_dir);

    let tmp = video_cache_dir.join(format!("{}.tmp.{}.mp4", fast_hash, std::process::id()));
    let scale_vf = "scale='min(1920,iw)':-2,format=yuv420p";
    let hdr_vf = "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,scale='min(1920,iw)':-2,format=yuv420p";

    let encoders: &[&str] = if cfg!(target_os = "macos") {
        &["h264_videotoolbox", "libopenh264", "libx264"]
    } else if cfg!(target_os = "windows") {
        &["h264_mf", "libopenh264", "libx264"]
    } else {
        &["libopenh264", "libx264"]
    };

    let vf_list: Vec<&str> = if is_hdr {
        vec![hdr_vf, scale_vf]
    } else {
        vec![scale_vf]
    };

    for enc in encoders {
        for vf in &vf_list {
            let mut cmd = Command::new(ff);
            cmd.args(["-y", "-loglevel", "error", "-i"])
                .arg(source_path)
                .args([
                    "-vf",
                    vf,
                    "-c:v",
                    enc,
                    "-b:v",
                    "6M",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "128k",
                    "-movflags",
                    "+faststart",
                ])
                .arg(&tmp)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            hide_windows_console(&mut cmd);
            if cmd.status().map(|s| s.success() && tmp.exists()).unwrap_or(false) {
                if fs::rename(&tmp, &dest).is_ok() {
                    return Some(dest);
                }
            }
            let _ = fs::remove_file(&tmp);
        }
    }
    None
}

/// Strictly read-only extraction of Samsung Motion Photo embedded MP4 trailer into local cache.
/// Never modifies or writes next to the original JPG/HEIC file.
pub fn ensure_motion_photo_mp4(
    source_path: &Path,
    motion_offset: u64,
    motion_cache_dir: &Path,
    fast_hash: &str,
) -> Option<PathBuf> {
    let dest = motion_cache_dir.join(format!("{}.mp4", fast_hash));
    if dest.exists() {
        return Some(dest);
    }
    let _ = fs::create_dir_all(motion_cache_dir);
    let mut src = File::open(source_path).ok()?;
    src.seek(SeekFrom::Start(motion_offset)).ok()?;

    let tmp = motion_cache_dir.join(format!("{}.tmp.{}.mp4", fast_hash, std::process::id()));
    let mut out = File::create(&tmp).ok()?;
    if io::copy(&mut src, &mut out).is_err() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    drop(out);
    fs::rename(&tmp, &dest).ok()?;
    Some(dest)
}

#[derive(Debug, Clone)]
pub struct PendingThumbJob {
    pub id: i64,
    pub content_hash: String,
    pub source_file: String,
    pub media_type: String,
    pub format: String,
    pub orientation: i64,
    pub duration_sec: Option<f64>,
    pub is_hdr: bool,
}

#[derive(Debug, Clone)]
pub struct ThumbPoolResult {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub heic_succeeded: usize,
    pub elapsed_ms: u64,
}

/// Runs a dedicated CPU-bounded background worker pool (`CPU count - 1`, min 1) to generate
/// missing 256px + 1024px thumbnails for all online pending media items without blocking scans or UI.
pub fn run_thumbnail_pool<F>(db: &FolioDb, on_progress: F) -> Result<ThumbPoolResult, DbError>
where
    F: Fn(ThumbProgress) + Send + Sync,
{
    let t0 = std::time::Instant::now();
    let jobs: Vec<PendingThumbJob> = {
        let conn = db.connect()?;
        let mut stmt = conn.prepare(
            "SELECT id, content_hash, source_file, media_type, format, orientation, duration_sec, is_hdr
             FROM media
             WHERE is_offline = 0 AND is_missing = 0 AND is_live_companion = 0 AND thumb_ready = 0
             ORDER BY taken_at DESC, id DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PendingThumbJob {
                    id: r.get(0)?,
                    content_hash: r.get(1)?,
                    source_file: r.get(2)?,
                    media_type: r.get(3)?,
                    format: r.get(4)?,
                    orientation: r.get(5)?,
                    duration_sec: r.get(6)?,
                    is_hdr: r.get::<_, i64>(7)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    let total = jobs.len();
    if total == 0 {
        on_progress(ThumbProgress {
            completed: 0,
            total: 0,
            succeeded: 0,
            failed: 0,
            media_id: None,
            thumb_url: None,
            preview_url: None,
            done: true,
        });
        return Ok(ThumbPoolResult {
            total: 0,
            succeeded: 0,
            failed: 0,
            heic_succeeded: 0,
            elapsed_ms: 0,
        });
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1).max(1))
        .unwrap_or(2);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .thread_name(|i| format!("folio-thumb-{}", i))
        .build()
        .map_err(|e| DbError::Validation(format!("Failed to build thumbnail pool: {}", e)))?;

    let ffmpeg_bin = resolve_ffmpeg_path(db.ffmpeg_override.as_deref());
    let completed = Arc::new(AtomicUsize::new(0));
    let succeeded = Arc::new(AtomicUsize::new(0));
    let failed = Arc::new(AtomicUsize::new(0));
    let heic_succeeded = Arc::new(AtomicUsize::new(0));
    let db_write_lock = Arc::new(Mutex::new(()));

    pool.install(|| {
        jobs.par_iter().for_each(|job| {
            let src = Path::new(&job.source_file);
            let generated = ensure_thumbnails_pair(
                src,
                &db.thumb_256_dir,
                &db.thumb_1024_dir,
                &job.content_hash,
                &job.media_type,
                &job.format,
                job.orientation,
                job.duration_sec,
                job.is_hdr,
                ffmpeg_bin.as_deref(),
            );

            let (ok_thumb, thumb_url, preview_url) = match generated {
                Some(file_name) => {
                    if let Ok(_guard) = db_write_lock.lock() {
                        if let Ok(conn) = db.connect() {
                            let _ = conn.execute(
                                "UPDATE media SET thumb_file = ?1, thumb_ready = 1 WHERE id = ?2",
                                params![file_name, job.id],
                            );
                        }
                    }
                    succeeded.fetch_add(1, Ordering::Relaxed);
                    if job.format.eq_ignore_ascii_case("HEIC") {
                        heic_succeeded.fetch_add(1, Ordering::Relaxed);
                    }
                    (
                        true,
                        Some(FolioDb::media_thumb_256_url(&file_name)),
                        Some(FolioDb::media_thumb_1024_url(&file_name)),
                    )
                }
                None => {
                    failed.fetch_add(1, Ordering::Relaxed);
                    (false, None, None)
                }
            };

            let done_now = completed.fetch_add(1, Ordering::Relaxed) + 1;
            // Emit per-item update for first 80 items or every 16 items / completion so UI stays snappy
            if done_now <= 80 || done_now % 16 == 0 || done_now == total || ok_thumb {
                on_progress(ThumbProgress {
                    completed: done_now,
                    total,
                    succeeded: succeeded.load(Ordering::Relaxed),
                    failed: failed.load(Ordering::Relaxed),
                    media_id: if ok_thumb { Some(job.id) } else { None },
                    thumb_url,
                    preview_url,
                    done: done_now == total,
                });
            }
        });
    });

    Ok(ThumbPoolResult {
        total,
        succeeded: succeeded.load(Ordering::Relaxed),
        failed: failed.load(Ordering::Relaxed),
        heic_succeeded: heic_succeeded.load(Ordering::Relaxed),
        elapsed_ms: t0.elapsed().as_millis() as u64,
    })
}

pub fn directory_size_kb(dir: &Path) -> u64 {
    let bytes: u64 = walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum();
    bytes / 1024
}
