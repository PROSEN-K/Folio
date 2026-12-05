use folio_core::db::FolioDb;
use folio_core::faces::{
    ensure_models_downloaded, get_face_model_status as core_get_face_model_status,
    rematch_and_cluster_faces, run_face_pipeline, DEFAULT_MATCH_THRESHOLD, FACE_MODEL_VERSION,
};
use folio_core::models::*;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use folio_core::thumbs::{
    ensure_full_preview_2560, ensure_h264_preview, ensure_motion_photo_mp4, resolve_ffmpeg_path,
    run_thumbnail_pool,
};
use folio_core::tiles::get_tile;
use folio_core::watcher::RootWatcher;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

struct AppState {
    db: Arc<FolioDb>,
    scanning: Arc<AtomicBool>,
    thumb_worker_running: Arc<AtomicBool>,
    face_worker_running: Arc<AtomicBool>,
    face_worker_paused: Arc<AtomicBool>,
    face_last_progress: Arc<Mutex<Option<FaceScanProgress>>>,
    watcher: Mutex<Option<RootWatcher>>,
}

fn find_bundled_exiftool(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            let candidates = if cfg!(windows) {
                vec!["exiftool.exe", "binaries/exiftool.exe"]
            } else {
                vec!["exiftool", "binaries/exiftool"]
            };
            for name in candidates {
                let p = dir.join(name);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    if let Ok(res_dir) = app.path().resource_dir() {
        let candidates = if cfg!(windows) {
            vec!["binaries/exiftool.exe", "exiftool.exe"]
        } else {
            vec!["binaries/exiftool", "exiftool"]
        };
        for name in candidates {
            let p = res_dir.join(name);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

fn find_bundled_ffmpeg(app: &AppHandle) -> Option<PathBuf> {
    let candidates = if cfg!(windows) {
        vec![
            "ffmpeg/ffmpeg.exe",
            "resources/ffmpeg/ffmpeg.exe",
            "ffmpeg.exe",
            "binaries/ffmpeg.exe",
        ]
    } else {
        vec![
            "ffmpeg/ffmpeg",
            "resources/ffmpeg/ffmpeg",
            "ffmpeg",
            "binaries/ffmpeg",
        ]
    };

    if let Ok(res_dir) = app.path().resource_dir() {
        for name in &candidates {
            let p = res_dir.join(name);
            if p.exists() {
                return Some(p);
            }
        }
    }
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(dir) = exe_path.parent() {
            for name in &candidates {
                let p = dir.join(name);
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn spawn_face_worker(
    app: &AppHandle,
    db: Arc<FolioDb>,
    running_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    last_progress: Arc<Mutex<Option<FaceScanProgress>>>,
    threshold: f64,
) {
    if running_flag
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    pause_flag.store(false, Ordering::SeqCst);
    let app_bg = app.clone();
    std::thread::spawn(move || {
        let res = run_face_pipeline(&db, Arc::clone(&pause_flag), threshold, |progress| {
            if let Ok(mut guard) = last_progress.lock() {
                *guard = Some(progress.clone());
            }
            let _ = app_bg.emit("face-progress", progress);
        });
        if let Err(err) = res {
            let err_prog = FaceScanProgress {
                phase: "error".to_string(),
                scanned: 0,
                total: 0,
                faces_found: 0,
                seeded_embeddings: 0,
                suggestions_made: 0,
                unknown_clusters: 0,
                photos_per_sec: 0.0,
                paused: false,
                running: false,
                done: false,
                model_version: FACE_MODEL_VERSION.to_string(),
                error: Some(err.to_string()),
            };
            if let Ok(mut guard) = last_progress.lock() {
                *guard = Some(err_prog.clone());
            }
            let _ = app_bg.emit("face-progress", err_prog);
        }
        running_flag.store(false, Ordering::SeqCst);
    });
}

fn spawn_thumbnail_worker(
    app: &AppHandle,
    db: Arc<FolioDb>,
    flag: Arc<AtomicBool>,
    face_running: Arc<AtomicBool>,
    face_paused: Arc<AtomicBool>,
    face_last_progress: Arc<Mutex<Option<FaceScanProgress>>>,
) {
    if flag
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let app_bg = app.clone();
    std::thread::spawn(move || {
        let _ = run_thumbnail_pool(&db, |progress| {
            let _ = app_bg.emit("thumb-progress", progress);
        });
        flag.store(false, Ordering::SeqCst);
        // Auto-chain offline face detection after thumbnails complete if models are downloaded & not paused
        if core_get_face_model_status(&db.models_dir).ready
            && !face_paused.load(Ordering::Relaxed)
        {
            spawn_face_worker(
                &app_bg,
                db,
                face_running,
                face_paused,
                face_last_progress,
                DEFAULT_MATCH_THRESHOLD,
            );
        }
    });
}

fn refresh_file_watcher(app: &AppHandle, state: &AppState) {
    let paths: Vec<PathBuf> = match state.db.bootstrap() {
        Ok(b) => b
            .roots
            .into_iter()
            .filter(|r| !r.is_offline)
            .map(|r| PathBuf::from(r.path))
            .collect(),
        Err(_) => return,
    };

    let db_arc = Arc::clone(&state.db);
    let scanning_arc = Arc::clone(&state.scanning);
    let thumb_arc = Arc::clone(&state.thumb_worker_running);
    let face_run_arc = Arc::clone(&state.face_worker_running);
    let face_pause_arc = Arc::clone(&state.face_worker_paused);
    let face_prog_arc = Arc::clone(&state.face_last_progress);
    let app_handle = app.clone();

    let next_watcher = if paths.is_empty() {
        None
    } else {
        RootWatcher::start(paths, move || {
            if scanning_arc
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return;
            }
            let db_bg = Arc::clone(&db_arc);
            let app_bg = app_handle.clone();
            let flag_bg = Arc::clone(&scanning_arc);
            let thumb_flag = Arc::clone(&thumb_arc);
            let fr = Arc::clone(&face_run_arc);
            let fp = Arc::clone(&face_pause_arc);
            let flp = Arc::clone(&face_prog_arc);
            std::thread::spawn(move || {
                let res = scan_watched_roots(&db_bg, None, &ScanOptions::default(), |progress| {
                    let _ = app_bg.emit("scan-progress", progress);
                });
                flag_bg.store(false, Ordering::SeqCst);
                if let Ok(summary) = res {
                    let _ = app_bg.emit("scan-complete", summary);
                    spawn_thumbnail_worker(&app_bg, db_bg, thumb_flag, fr, fp, flp);
                }
            });
        })
        .ok()
    };

    if let Ok(mut guard) = state.watcher.lock() {
        *guard = next_watcher;
    }
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("heic") | Some("heif") | Some("hif") => "image/heic",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

fn parse_range_header(range_val: &str, file_len: u64) -> Option<(u64, u64)> {
    let spec = range_val.strip_prefix("bytes=")?;
    let first_range = spec.split(',').next()?.trim();
    let (start_s, end_s) = first_range.split_once('-')?;
    if start_s.is_empty() {
        let suffix: u64 = end_s.parse().ok()?;
        let start = file_len.saturating_sub(suffix);
        return Some((start, file_len.saturating_sub(1)));
    }
    let start: u64 = start_s.parse().ok()?;
    let end: u64 = if end_s.is_empty() {
        (start + 2 * 1024 * 1024 - 1).min(file_len.saturating_sub(1))
    } else {
        end_s.parse::<u64>().ok()?.min(file_len.saturating_sub(1))
    };
    if start > end || start >= file_len {
        return None;
    }
    Some((start, end))
}

fn serve_file_with_range(
    path: &Path,
    range_header: Option<&str>,
) -> tauri::http::Response<Vec<u8>> {
    let Ok(mut file) = File::open(path) else {
        return tauri::http::Response::builder()
            .status(404)
            .header("Content-Type", "text/plain")
            .body(b"File not reachable (drive may be offline)".to_vec())
            .unwrap();
    };
    let Ok(meta) = file.metadata() else {
        return tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap();
    };
    let file_len = meta.len();
    let mime = mime_for_path(path);

    if let Some(rh) = range_header {
        if let Some((start, end)) = parse_range_header(rh, file_len) {
            let chunk_len = (end - start + 1) as usize;
            let mut buf = vec![0u8; chunk_len];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                return tauri::http::Response::builder()
                    .status(206)
                    .header("Content-Type", mime)
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Range", format!("bytes {}-{}/{}", start, end, file_len))
                    .header("Content-Length", chunk_len.to_string())
                    .body(buf)
                    .unwrap();
            }
        }
    }

    let mut buf = Vec::with_capacity(file_len.min(64 * 1024 * 1024) as usize);
    if file.read_to_end(&mut buf).is_err() {
        return tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap();
    }
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "public, max-age=86400")
        .body(buf)
        .unwrap()
}

fn safe_filename(rest: &str) -> String {
    let decoded = urlencoding::decode(rest).unwrap_or_else(|_| rest.into());
    Path::new(decoded.as_ref())
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn handle_folio_protocol(
    db: &FolioDb,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    let host = uri.host().unwrap_or("");
    let path = uri.path().trim_start_matches('/');
    let query = uri.query().unwrap_or("");

    // Support both folio://thumb256/<file> AND folio://localhost/thumb256/<file> (or http://folio.localhost/...)
    let (kind, rest): (&str, &str) = match host {
        "thumb" | "thumb256" | "thumb1024" | "preview" | "media" | "video-h264" | "motion" | "tile" => {
            (host, path)
        }
        _ => match path.split_once('/') {
            Some((k, r)) => (k, r),
            None => (path, ""),
        },
    };

    let range = request.headers().get("range").and_then(|v| v.to_str().ok());

    match kind {
        "thumb" | "thumb256" => {
            let safe = safe_filename(rest);
            if safe.is_empty() {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            }
            serve_file_with_range(&db.thumb_256_dir.join(safe), None)
        }
        "thumb1024" => {
            let safe = safe_filename(rest);
            if safe.is_empty() {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            }
            serve_file_with_range(&db.thumb_1024_dir.join(safe), None)
        }
        "preview" => {
            let id_str = rest.split('/').next().unwrap_or("");
            let Ok(media_id) = id_str.parse::<i64>() else {
                return tauri::http::Response::builder().status(400).body(Vec::new()).unwrap();
            };
            let Ok(Some(info)) = db.get_media_render_info(media_id) else {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            };
            // If drive is offline or file is missing, serve cached 1024px preview!
            if info.is_offline || info.is_missing || !info.source_file.exists() {
                if !info.thumb_file.is_empty() {
                    let cached_1024 = db.thumb_1024_dir.join(&info.thumb_file);
                    if cached_1024.exists() {
                        return serve_file_with_range(&cached_1024, None);
                    }
                    let cached_256 = db.thumb_256_dir.join(&info.thumb_file);
                    if cached_256.exists() {
                        return serve_file_with_range(&cached_256, None);
                    }
                }
                return tauri::http::Response::builder()
                    .status(404)
                    .body(b"Offline media has no cached preview".to_vec())
                    .unwrap();
            }

            let ff = resolve_ffmpeg_path(db.ffmpeg_override.as_deref());
            if let Some(preview_path) = ensure_full_preview_2560(
                &info.source_file,
                &db.preview_2560_dir,
                &info.content_hash,
                info.orientation,
                info.is_hdr,
                ff.as_deref(),
            ) {
                return serve_file_with_range(&preview_path, None);
            }
            // Fallback to 1024px thumbnail if full preview decode failed
            if !info.thumb_file.is_empty() {
                let p = db.thumb_1024_dir.join(&info.thumb_file);
                if p.exists() {
                    return serve_file_with_range(&p, None);
                }
            }
            tauri::http::Response::builder()
                .status(500)
                .body(b"Unable to render HEIC full preview".to_vec())
                .unwrap()
        }
        "media" => {
            let id_str = rest.split('/').next().unwrap_or("");
            let Ok(media_id) = id_str.parse::<i64>() else {
                return tauri::http::Response::builder().status(400).body(Vec::new()).unwrap();
            };
            let Ok(Some(info)) = db.get_media_render_info(media_id) else {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            };
            if info.is_offline || info.is_missing {
                return tauri::http::Response::builder()
                    .status(404)
                    .header("Content-Type", "text/plain")
                    .body(b"Original file is offline or missing".to_vec())
                    .unwrap();
            }
            serve_file_with_range(&info.source_file, range)
        }
        "video-h264" => {
            let id_str = rest.split('/').next().unwrap_or("");
            let Ok(media_id) = id_str.parse::<i64>() else {
                return tauri::http::Response::builder().status(400).body(Vec::new()).unwrap();
            };
            let Ok(Some(info)) = db.get_media_render_info(media_id) else {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            };
            if info.is_offline || info.is_missing || !info.source_file.exists() {
                return tauri::http::Response::builder()
                    .status(404)
                    .body(b"Original video is offline or missing".to_vec())
                    .unwrap();
            }
            let ff = resolve_ffmpeg_path(db.ffmpeg_override.as_deref());
            match ensure_h264_preview(
                &info.source_file,
                &db.video_cache_dir,
                &info.content_hash,
                info.is_hdr,
                ff.as_deref(),
            ) {
                Some(mp4_path) => serve_file_with_range(&mp4_path, range),
                None => tauri::http::Response::builder()
                    .status(500)
                    .body(b"FFmpeg unavailable for H.264 preview transcode".to_vec())
                    .unwrap(),
            }
        }
        "motion" => {
            let id_str = rest.split('/').next().unwrap_or("");
            let Ok(media_id) = id_str.parse::<i64>() else {
                return tauri::http::Response::builder().status(400).body(Vec::new()).unwrap();
            };
            let Ok(Some(info)) = db.get_media_render_info(media_id) else {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            };
            if info.is_offline || info.is_missing {
                return tauri::http::Response::builder()
                    .status(404)
                    .body(b"Motion clip unavailable while drive is offline".to_vec())
                    .unwrap();
            }
            // Case A: iPhone Live Photo companion MOV
            if let Some(live_path) = info.live_video_path {
                if query.contains("h264=1") {
                    let ff = resolve_ffmpeg_path(db.ffmpeg_override.as_deref());
                    let cache_key = format!("{}_live", info.content_hash);
                    if let Some(mp4) = ensure_h264_preview(
                        &live_path,
                        &db.video_cache_dir,
                        &cache_key,
                        info.is_hdr,
                        ff.as_deref(),
                    ) {
                        return serve_file_with_range(&mp4, range);
                    }
                }
                return serve_file_with_range(&live_path, range);
            }
            // Case B: Samsung Motion Photo embedded MP4 trailer (extracted read-only into cache)
            if let Some(offset) = info.motion_photo_offset {
                if let Some(mp4) = ensure_motion_photo_mp4(
                    &info.source_file,
                    offset,
                    &db.motion_cache_dir,
                    &info.content_hash,
                ) {
                    return serve_file_with_range(&mp4, range);
                }
            }
            tauri::http::Response::builder().status(404).body(Vec::new()).unwrap()
        }
        "tile" => {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() >= 3 {
                let z: u32 = parts[0].parse().unwrap_or(2);
                let x: u32 = parts[1].parse().unwrap_or(0);
                let y_str = parts[2].trim_end_matches(".png").trim_end_matches(".svg");
                let y: u32 = y_str.parse().unwrap_or(0);
                let tile = get_tile(&db.tile_dir, z, x, y);
                return tauri::http::Response::builder()
                    .status(200)
                    .header("Content-Type", tile.content_type)
                    .header("Cache-Control", "public, max-age=86400")
                    .body(tile.bytes)
                    .unwrap();
            }
            tauri::http::Response::builder().status(400).body(Vec::new()).unwrap()
        }
        _ => tauri::http::Response::builder().status(404).body(Vec::new()).unwrap(),
    }
}

#[tauri::command]
fn list_open_with_apps() -> Vec<folio_core::openwith::InstalledApp> {
    folio_core::openwith::list_installed_apps()
}

#[tauri::command]
fn set_media_hidden(state: State<'_, AppState>, media_ids: Vec<i64>, hidden: bool) -> Result<usize, String> {
    state.db.set_media_hidden(&media_ids, hidden).map_err(|e| e.to_string())
}

#[tauri::command]
fn timeline_buckets(
    state: State<'_, AppState>,
    filter: MediaFilter,
) -> Result<Vec<folio_core::models::TimelineBucket>, String> {
    state.db.timeline_buckets(&filter).map_err(|e| e.to_string())
}

#[tauri::command]
fn forget_media_ids(state: State<'_, AppState>, media_ids: Vec<i64>) -> Result<usize, String> {
    state.db.forget_media_ids(&media_ids).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_media_external(state: State<'_, AppState>, media_id: i64, app: Option<String>) -> Result<(), String> {
    let info = state
        .db
        .get_media_render_info(media_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Media not found".to_string())?;
    if info.is_offline || info.is_missing {
        return Err("The file is offline or missing".into());
    }
    folio_core::openwith::open_path(&info.source_file, app.as_deref())
}

#[tauri::command]
fn reveal_media_in_folder(state: State<'_, AppState>, media_id: i64) -> Result<(), String> {
    let info = state
        .db
        .get_media_render_info(media_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Media not found".to_string())?;
    folio_core::openwith::reveal_path(&info.source_file)
}

#[tauri::command]
async fn geocode_search(query: String) -> Result<Vec<folio_core::geocode::GeoHit>, String> {
    tauri::async_runtime::spawn_blocking(move || folio_core::geocode::search(&query))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn geocode_reverse(lat: f64, lon: f64) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || folio_core::geocode::reverse(lat, lon))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_bootstrap(state: State<'_, AppState>) -> Result<BootstrapResponse, String> {
    state.db.bootstrap().map_err(|e| e.to_string())
}

#[tauri::command]
fn query_media(
    state: State<'_, AppState>,
    filter: MediaFilter,
    lite: Option<bool>,
) -> Result<MediaQueryResult, String> {
    state
        .db
        .query_media(&filter, lite.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_media_by_id(state: State<'_, AppState>, id: i64) -> Result<Option<MediaItem>, String> {
    state.db.get_media_by_id(id).map_err(|e| e.to_string())
}

#[tauri::command]
fn add_watched_root(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    label: Option<String>,
) -> Result<WatchedRoot, String> {
    let root = state
        .db
        .add_watched_root(&path, label.as_deref())
        .map_err(|e| e.to_string())?;
    refresh_file_watcher(&app, &state);
    Ok(root)
}

#[tauri::command]
fn remove_watched_root(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<(), String> {
    state.db.remove_watched_root(id).map_err(|e| e.to_string())?;
    refresh_file_watcher(&app, &state);
    Ok(())
}

#[tauri::command]
fn purge_offline_media(
    state: State<'_, AppState>,
    root_id: Option<i64>,
) -> Result<usize, String> {
    state
        .db
        .purge_offline_media(root_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn forget_missing_media(
    state: State<'_, AppState>,
    root_id: Option<i64>,
) -> Result<usize, String> {
    state
        .db
        .forget_missing_media(root_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn start_thumbnail_worker(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    spawn_thumbnail_worker(
        &app,
        Arc::clone(&state.db),
        Arc::clone(&state.thumb_worker_running),
        Arc::clone(&state.face_worker_running),
        Arc::clone(&state.face_worker_paused),
        Arc::clone(&state.face_last_progress),
    );
    Ok(())
}

#[tauri::command]
async fn trigger_rescan(
    app: AppHandle,
    state: State<'_, AppState>,
    root_id: Option<i64>,
) -> Result<RescanResult, String> {
    if state
        .scanning
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("A library scan is already running".to_string());
    }

    let db = Arc::clone(&state.db);
    let scanning_flag = Arc::clone(&state.scanning);
    let app_clone = app.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let res = scan_watched_roots(&db, root_id, &ScanOptions::default(), |progress| {
            let _ = app_clone.emit("scan-progress", progress);
        });
        scanning_flag.store(false, Ordering::SeqCst);
        res
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    let _ = app.emit("scan-complete", &result);
    // Launch non-blocking CPU-1 thumbnail worker pool immediately after scan completes
    spawn_thumbnail_worker(
        &app,
        Arc::clone(&state.db),
        Arc::clone(&state.thumb_worker_running),
        Arc::clone(&state.face_worker_running),
        Arc::clone(&state.face_worker_paused),
        Arc::clone(&state.face_last_progress),
    );
    Ok(result)
}

#[tauri::command]
fn set_media_rating(
    state: State<'_, AppState>,
    media_ids: Vec<i64>,
    rating: i64,
) -> Result<usize, String> {
    state
        .db
        .set_media_rating(&media_ids, rating)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_tag(
    state: State<'_, AppState>,
    name: String,
    parent_id: Option<i64>,
) -> Result<(i64, String), String> {
    state
        .db
        .create_tag(&name, parent_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_tag(state: State<'_, AppState>, id: i64, name: String) -> Result<(), String> {
    state.db.rename_tag(id, &name).map_err(|e| e.to_string())
}

#[tauri::command]
fn merge_tags(
    state: State<'_, AppState>,
    source_tag_id: i64,
    target_tag_id: i64,
) -> Result<(), String> {
    state
        .db
        .merge_tags(source_tag_id, target_tag_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_tag(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.db.delete_tag(id).map_err(|e| e.to_string())
}

#[tauri::command]
fn add_tag_to_media(
    state: State<'_, AppState>,
    media_ids: Vec<i64>,
    tag_id: i64,
) -> Result<(), String> {
    state
        .db
        .add_tag_to_media(&media_ids, tag_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_tag_from_media(
    state: State<'_, AppState>,
    media_ids: Vec<i64>,
    tag_id: i64,
) -> Result<(), String> {
    state
        .db
        .remove_tag_from_media(&media_ids, tag_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn assign_media_gps(
    state: State<'_, AppState>,
    payload: GpsAssignPayload,
) -> Result<usize, String> {
    state
        .db
        .assign_media_gps(&payload)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_face_model_status(state: State<'_, AppState>) -> Result<FaceModelStatus, String> {
    Ok(core_get_face_model_status(&state.db.models_dir))
}

#[tauri::command]
async fn download_face_models(state: State<'_, AppState>) -> Result<FaceModelStatus, String> {
    let models_dir = state.db.models_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        ensure_models_downloaded(&models_dir).map_err(|e| e.to_string())?;
        Ok(core_get_face_model_status(&models_dir))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_face_scan_status(state: State<'_, AppState>) -> Result<Option<FaceScanProgress>, String> {
    Ok(state.face_last_progress.lock().ok().and_then(|g| g.clone()))
}

#[tauri::command]
fn start_face_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    threshold: Option<f64>,
) -> Result<(), String> {
    spawn_face_worker(
        &app,
        Arc::clone(&state.db),
        Arc::clone(&state.face_worker_running),
        Arc::clone(&state.face_worker_paused),
        Arc::clone(&state.face_last_progress),
        threshold.unwrap_or(DEFAULT_MATCH_THRESHOLD),
    );
    Ok(())
}

#[tauri::command]
fn pause_face_scan(state: State<'_, AppState>) -> Result<(), String> {
    state.face_worker_paused.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn resume_face_scan(
    app: AppHandle,
    state: State<'_, AppState>,
    threshold: Option<f64>,
) -> Result<(), String> {
    state.face_worker_paused.store(false, Ordering::SeqCst);
    spawn_face_worker(
        &app,
        Arc::clone(&state.db),
        Arc::clone(&state.face_worker_running),
        Arc::clone(&state.face_worker_paused),
        Arc::clone(&state.face_last_progress),
        threshold.unwrap_or(DEFAULT_MATCH_THRESHOLD),
    );
    Ok(())
}

#[tauri::command]
fn get_face_review_queue(
    state: State<'_, AppState>,
    threshold: f64,
) -> Result<Vec<FaceRegion>, String> {
    state
        .db
        .get_face_review_queue(threshold)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_unknown_face_clusters(state: State<'_, AppState>) -> Result<Vec<FaceCluster>, String> {
    state
        .db
        .get_unknown_face_clusters()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn submit_face_decision(
    state: State<'_, AppState>,
    face_id: i64,
    payload: FaceDecisionPayload,
    threshold: Option<f64>,
) -> Result<(), String> {
    state
        .db
        .submit_face_decision(face_id, &payload, threshold.unwrap_or(DEFAULT_MATCH_THRESHOLD))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn name_face_cluster(
    state: State<'_, AppState>,
    payload: FaceClusterActionPayload,
    threshold: Option<f64>,
) -> Result<usize, String> {
    state
        .db
        .name_face_cluster(&payload, threshold.unwrap_or(DEFAULT_MATCH_THRESHOLD))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn dismiss_face_cluster(state: State<'_, AppState>, cluster_id: i64) -> Result<usize, String> {
    state
        .db
        .dismiss_face_cluster(cluster_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rematch_faces(
    state: State<'_, AppState>,
    threshold: Option<f64>,
) -> Result<(usize, usize), String> {
    rematch_and_cluster_faces(&state.db, threshold.unwrap_or(DEFAULT_MATCH_THRESHOLD))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_person(state: State<'_, AppState>, id: i64, name: String) -> Result<(), String> {
    state.db.rename_person(id, &name).map_err(|e| e.to_string())
}

#[tauri::command]
fn merge_people(
    state: State<'_, AppState>,
    source_person_id: i64,
    target_person_id: i64,
) -> Result<(), String> {
    state
        .db
        .merge_people(source_person_id, target_person_id)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_holder: Arc<Mutex<Option<Arc<FolioDb>>>> = Arc::new(Mutex::new(None));
    let db_for_proto = Arc::clone(&db_holder);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .register_asynchronous_uri_scheme_protocol("folio", move |_ctx, request, responder| {
            let db_opt = db_for_proto.lock().ok().and_then(|g| g.clone());
            let Some(db) = db_opt else {
                responder.respond(tauri::http::Response::builder().status(503).body(Vec::new()).unwrap());
                return;
            };
            // Map tiles may need a network round-trip: never block the UI/protocol thread on them.
            if request.uri().to_string().contains("/tile/") {
                std::thread::spawn(move || responder.respond(handle_folio_protocol(&db, request)));
            } else {
                responder.respond(handle_folio_protocol(&db, request));
            }
        })
        .setup(move |app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve OS app data directory");
            let bundled_exif = find_bundled_exiftool(app.handle());
            let bundled_ffmpeg = find_bundled_ffmpeg(app.handle());

            let db = Arc::new(
                FolioDb::new(data_dir, bundled_exif, bundled_ffmpeg)
                    .expect("Failed to initialize Folio SQLite WAL database"),
            );
            if let Ok(mut guard) = db_holder.lock() {
                *guard = Some(Arc::clone(&db));
            }

            let thumb_flag = Arc::new(AtomicBool::new(false));
            let face_running = Arc::new(AtomicBool::new(false));
            let face_paused = Arc::new(AtomicBool::new(false));
            let face_last_progress = Arc::new(Mutex::new(None));

            // Resume pending thumbnails or pending face scans in the background on startup
            if let Ok(boot) = db.bootstrap() {
                if boot.stats.pending_thumbs_count > 0 {
                    spawn_thumbnail_worker(
                        app.handle(),
                        Arc::clone(&db),
                        Arc::clone(&thumb_flag),
                        Arc::clone(&face_running),
                        Arc::clone(&face_paused),
                        Arc::clone(&face_last_progress),
                    );
                } else if boot.stats.pending_face_scan_count > 0 && boot.face_models.ready {
                    spawn_face_worker(
                        app.handle(),
                        Arc::clone(&db),
                        Arc::clone(&face_running),
                        Arc::clone(&face_paused),
                        Arc::clone(&face_last_progress),
                        DEFAULT_MATCH_THRESHOLD,
                    );
                }
            }

            let state = AppState {
                db,
                scanning: Arc::new(AtomicBool::new(false)),
                thumb_worker_running: thumb_flag,
                face_worker_running: face_running,
                face_worker_paused: face_paused,
                face_last_progress,
                watcher: Mutex::new(None),
            };
            refresh_file_watcher(app.handle(), &state);
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            list_open_with_apps,
            open_media_external,
            reveal_media_in_folder,
            geocode_search,
            geocode_reverse,
            query_media,
            get_media_by_id,
            add_watched_root,
            remove_watched_root,
            purge_offline_media,
            forget_missing_media,
            forget_media_ids,
            set_media_hidden,
            timeline_buckets,
            start_thumbnail_worker,
            trigger_rescan,
            set_media_rating,
            create_tag,
            rename_tag,
            merge_tags,
            delete_tag,
            add_tag_to_media,
            remove_tag_from_media,
            assign_media_gps,
            get_face_model_status,
            download_face_models,
            get_face_scan_status,
            start_face_scan,
            pause_face_scan,
            resume_face_scan,
            get_face_review_queue,
            get_unknown_face_clusters,
            submit_face_decision,
            name_face_cluster,
            dismiss_face_cluster,
            rematch_faces,
            rename_person,
            merge_people,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Folio desktop application");
}
