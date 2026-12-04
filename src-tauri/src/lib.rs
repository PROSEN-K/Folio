use folio_core::db::FolioDb;
use folio_core::models::*;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use folio_core::tiles::get_or_generate_offline_tile;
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
            std::thread::spawn(move || {
                let res = scan_watched_roots(&db_bg, None, &ScanOptions::default(), |progress| {
                    let _ = app_bg.emit("scan-progress", progress);
                });
                flag_bg.store(false, Ordering::SeqCst);
                if let Ok(summary) = res {
                    let _ = app_bg.emit("scan-complete", summary);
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
        Some("heic") => "image/heic",
        Some("mp4") => "video/mp4",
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

fn handle_folio_protocol(
    db: &FolioDb,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let uri = request.uri();
    let host = uri.host().unwrap_or("");
    let path = uri.path().trim_start_matches('/');

    // Support both folio://thumb/<file> AND folio://localhost/thumb/<file> (or http://folio.localhost/thumb/<file> on Windows)
    let (kind, rest): (&str, &str) = match host {
        "thumb" | "media" | "tile" => (host, path),
        _ => match path.split_once('/') {
            Some((k, r)) => (k, r),
            None => (path, ""),
        },
    };

    match kind {
        "thumb" => {
            let decoded = urlencoding::decode(rest).unwrap_or_else(|_| rest.into());
            let safe_name = Path::new(decoded.as_ref())
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if safe_name.is_empty() {
                return tauri::http::Response::builder().status(404).body(Vec::new()).unwrap();
            }
            let thumb_path = db.thumb_dir.join(safe_name);
            serve_file_with_range(&thumb_path, None)
        }
        "media" => {
            let id_str = rest.split('/').next().unwrap_or("");
            let Ok(media_id) = id_str.parse::<i64>() else {
                return tauri::http::Response::builder().status(400).body(Vec::new()).unwrap();
            };
            let range = request
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok());
            match db.get_media_source_path(media_id) {
                Ok(Some((source_path, _))) => serve_file_with_range(&source_path, range),
                _ => tauri::http::Response::builder().status(404).body(Vec::new()).unwrap(),
            }
        }
        "tile" => {
            let parts: Vec<&str> = rest.split('/').collect();
            if parts.len() >= 3 {
                let z: u32 = parts[0].parse().unwrap_or(2);
                let x: u32 = parts[1].parse().unwrap_or(0);
                let y_str = parts[2]
                    .trim_end_matches(".png")
                    .trim_end_matches(".svg");
                let y: u32 = y_str.parse().unwrap_or(0);
                let svg_bytes = get_or_generate_offline_tile(&db.tile_dir, z, x, y);
                return tauri::http::Response::builder()
                    .status(200)
                    .header("Content-Type", "image/svg+xml")
                    .header("Cache-Control", "public, max-age=86400")
                    .body(svg_bytes)
                    .unwrap();
            }
            tauri::http::Response::builder().status(400).body(Vec::new()).unwrap()
        }
        _ => tauri::http::Response::builder().status(404).body(Vec::new()).unwrap(),
    }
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
fn submit_face_decision(
    state: State<'_, AppState>,
    face_id: i64,
    payload: FaceDecisionPayload,
) -> Result<(), String> {
    state
        .db
        .submit_face_decision(face_id, &payload)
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
        .register_uri_scheme_protocol("folio", move |_ctx, request| {
            let db_opt = db_for_proto.lock().ok().and_then(|g| g.clone());
            match db_opt {
                Some(db) => handle_folio_protocol(&db, request),
                None => tauri::http::Response::builder().status(503).body(Vec::new()).unwrap(),
            }
        })
        .setup(move |app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve OS app data directory");
            let cache_dir = app
                .path()
                .app_cache_dir()
                .expect("Failed to resolve OS app cache directory");
            let bundled_exif = find_bundled_exiftool(app.handle());

            let db = Arc::new(
                FolioDb::new(data_dir, cache_dir, bundled_exif)
                    .expect("Failed to initialize Folio SQLite WAL database"),
            );
            if let Ok(mut guard) = db_holder.lock() {
                *guard = Some(Arc::clone(&db));
            }

            let state = AppState {
                db,
                scanning: Arc::new(AtomicBool::new(false)),
                watcher: Mutex::new(None),
            };
            refresh_file_watcher(app.handle(), &state);
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            query_media,
            get_media_by_id,
            add_watched_root,
            remove_watched_root,
            purge_offline_media,
            trigger_rescan,
            set_media_rating,
            create_tag,
            rename_tag,
            merge_tags,
            delete_tag,
            add_tag_to_media,
            remove_tag_from_media,
            assign_media_gps,
            get_face_review_queue,
            submit_face_decision,
            rename_person,
            merge_people,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Folio desktop application");
}
