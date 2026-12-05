use crate::exiftool::resolve_exiftool_path;
use crate::faces::{
    get_face_model_status, rematch_and_cluster_faces, DEFAULT_MATCH_THRESHOLD, FACE_MODEL_VERSION,
};
use crate::models::*;
use crate::thumbs::{directory_size_kb, resolve_ffmpeg_path};
use crate::tiles::count_cached_osm_tiles;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Validation(String),
}

#[derive(Debug, Clone)]
pub struct MediaRenderInfo {
    pub id: i64,
    pub content_hash: String,
    pub source_file: PathBuf,
    pub format: String,
    pub media_type: String,
    pub orientation: i64,
    pub is_hdr: bool,
    pub is_offline: bool,
    pub is_missing: bool,
    pub thumb_file: String,
    pub live_video_path: Option<PathBuf>,
    pub motion_photo_offset: Option<u64>,
}

pub const SCHEMA_SQL: &str = r#"-- Folio Local SQLite Schema (WAL mode, zero sidecars, strictly read-only media files)
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS watched_roots (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  path TEXT NOT NULL UNIQUE,
  label TEXT NOT NULL,
  is_offline INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  last_scanned_at TEXT
);

CREATE TABLE IF NOT EXISTS folders (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  root_id INTEGER NOT NULL REFERENCES watched_roots(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL,
  name TEXT NOT NULL,
  parent_id INTEGER REFERENCES folders(id) ON DELETE CASCADE,
  UNIQUE(root_id, rel_path)
);

CREATE TABLE IF NOT EXISTS media (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  content_hash TEXT NOT NULL UNIQUE,
  folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL,
  filename TEXT NOT NULL,
  format TEXT NOT NULL CHECK(format IN ('JPG', 'HEIC', 'PNG', 'MP4', 'MOV')),
  media_type TEXT NOT NULL CHECK(media_type IN ('photo', 'video')),
  file_size INTEGER NOT NULL DEFAULT 0,
  mtime_ms INTEGER NOT NULL DEFAULT 0,
  width INTEGER NOT NULL DEFAULT 0,
  height INTEGER NOT NULL DEFAULT 0,
  duration_sec REAL,
  orientation INTEGER NOT NULL DEFAULT 1,
  video_rotation INTEGER NOT NULL DEFAULT 0,
  video_codec TEXT,
  is_hdr INTEGER NOT NULL DEFAULT 0,
  taken_at TEXT NOT NULL,
  taken_at_utc TEXT,
  taken_tz_offset TEXT,
  camera_make TEXT,
  camera_model TEXT,
  lens_model TEXT,
  focal_length TEXT,
  aperture TEXT,
  shutter_speed TEXT,
  iso INTEGER,
  lat REAL,
  lon REAL,
  location_name TEXT,
  gps_source TEXT NOT NULL DEFAULT 'file',
  gps_updated_at TEXT,
  rating INTEGER NOT NULL DEFAULT 0 CHECK(rating BETWEEN 0 AND 5),
  rating_source TEXT NOT NULL DEFAULT 'file',
  rating_updated_at TEXT,
  is_missing INTEGER NOT NULL DEFAULT 0,
  is_offline INTEGER NOT NULL DEFAULT 0,
  thumb_file TEXT NOT NULL DEFAULT '',
  thumb_ready INTEGER NOT NULL DEFAULT 0,
  faces_scanned_model TEXT,
  faces_scanned_at TEXT,
  content_identifier TEXT,
  live_video_path TEXT,
  is_live_companion INTEGER NOT NULL DEFAULT 0,
  motion_photo_offset INTEGER,
  source_file TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS tags (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  parent_id INTEGER REFERENCES tags(id) ON DELETE CASCADE,
  full_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS media_tags (
  media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  source TEXT NOT NULL DEFAULT 'folio',
  updated_at TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (media_id, tag_id)
);

CREATE TABLE IF NOT EXISTS people (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE,
  cover_face_id INTEGER,
  embedding_json TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS face_regions (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
  suggested_person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
  status TEXT NOT NULL CHECK(status IN ('confirmed', 'suggested', 'unassigned', 'rejected')),
  confidence REAL NOT NULL DEFAULT 0,
  detection_score REAL NOT NULL DEFAULT 1.0,
  x REAL NOT NULL,
  y REAL NOT NULL,
  w REAL NOT NULL,
  h REAL NOT NULL,
  embedding_blob BLOB,
  cluster_id INTEGER,
  source TEXT NOT NULL CHECK(source IN ('xmp_mwg', 'ms_photo', 'local_onnx', 'manual')),
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS face_rejections (
  face_id INTEGER NOT NULL REFERENCES face_regions(id) ON DELETE CASCADE,
  person_id INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
  rejected_at TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (face_id, person_id)
);

CREATE TABLE IF NOT EXISTS rescan_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  root_id INTEGER REFERENCES watched_roots(id) ON DELETE CASCADE,
  started_at TEXT NOT NULL,
  finished_at TEXT NOT NULL,
  added_count INTEGER NOT NULL DEFAULT 0,
  moved_count INTEGER NOT NULL DEFAULT 0,
  deleted_count INTEGER NOT NULL DEFAULT 0,
  unchanged_count INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_media_taken_at ON media(taken_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_media_folder ON media(folder_id);
CREATE INDEX IF NOT EXISTS idx_media_hash ON media(content_hash);
CREATE INDEX IF NOT EXISTS idx_media_source ON media(source_file);
CREATE INDEX IF NOT EXISTS idx_media_rating ON media(rating);
CREATE INDEX IF NOT EXISTS idx_media_offline ON media(is_offline);
CREATE INDEX IF NOT EXISTS idx_media_missing ON media(is_missing);
CREATE INDEX IF NOT EXISTS idx_media_thumb_ready ON media(thumb_ready);
CREATE INDEX IF NOT EXISTS idx_media_faces_scanned ON media(faces_scanned_model);
CREATE INDEX IF NOT EXISTS idx_media_content_id ON media(content_identifier);
CREATE INDEX IF NOT EXISTS idx_media_live_comp ON media(is_live_companion);
CREATE INDEX IF NOT EXISTS idx_media_type_fmt ON media(media_type, format);
CREATE INDEX IF NOT EXISTS idx_media_gps ON media(lat, lon) WHERE lat IS NOT NULL AND lon IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_media_tags_tag ON media_tags(tag_id, media_id);
CREATE INDEX IF NOT EXISTS idx_faces_media ON face_regions(media_id);
CREATE INDEX IF NOT EXISTS idx_faces_person ON face_regions(person_id);
CREATE INDEX IF NOT EXISTS idx_faces_status ON face_regions(status, confidence DESC);
CREATE INDEX IF NOT EXISTS idx_faces_cluster ON face_regions(cluster_id) WHERE cluster_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_face_rejections_face ON face_rejections(face_id);
"#;

pub struct FolioDb {
    pub db_path: PathBuf,
    pub cache_dir: PathBuf,
    pub models_dir: PathBuf,
    pub thumb_256_dir: PathBuf,
    pub thumb_1024_dir: PathBuf,
    pub preview_2560_dir: PathBuf,
    pub video_cache_dir: PathBuf,
    pub motion_cache_dir: PathBuf,
    pub tile_dir: PathBuf,
    pub exiftool_override: Option<PathBuf>,
    pub ffmpeg_override: Option<PathBuf>,
}

const MEDIA_SELECT_COLS: &str = "SELECT
    m.id, m.content_hash, m.folder_id, f.rel_path, wr.label, m.rel_path, m.source_file,
    m.filename, m.format, m.media_type, m.file_size, m.width, m.height, m.duration_sec,
    m.orientation, m.video_rotation, m.video_codec, m.is_hdr,
    m.taken_at, m.taken_at_utc, m.taken_tz_offset,
    m.camera_make, m.camera_model, m.lens_model,
    m.focal_length, m.aperture, m.shutter_speed, m.iso,
    m.lat, m.lon, m.location_name,
    m.rating, m.is_offline, m.is_missing, m.thumb_file, m.thumb_ready,
    m.live_video_path, m.motion_photo_offset";

impl FolioDb {
    /// Initialize Folio's SQLite database and hash-keyed caches inside `data_dir`.
    pub fn new(
        data_dir: PathBuf,
        exiftool_override: Option<PathBuf>,
        ffmpeg_override: Option<PathBuf>,
    ) -> Result<Self, DbError> {
        fs::create_dir_all(&data_dir)?;
        let cache_dir = data_dir.join("cache");
        let models_dir = data_dir.join("models");
        let thumb_256_dir = cache_dir.join("thumbs_256");
        let thumb_1024_dir = cache_dir.join("thumbs_1024");
        let preview_2560_dir = cache_dir.join("previews_2560");
        let video_cache_dir = cache_dir.join("videos_h264");
        let motion_cache_dir = cache_dir.join("motion");
        let tile_dir = cache_dir.join("tiles");

        for dir in [
            &cache_dir,
            &models_dir,
            &thumb_256_dir,
            &thumb_1024_dir,
            &preview_2560_dir,
            &video_cache_dir,
            &motion_cache_dir,
            &tile_dir,
        ] {
            fs::create_dir_all(dir)?;
        }

        let db_path = data_dir.join("folio.db");
        let this = Self {
            db_path,
            cache_dir,
            models_dir,
            thumb_256_dir,
            thumb_1024_dir,
            preview_2560_dir,
            video_cache_dir,
            motion_cache_dir,
            tile_dir,
            exiftool_override,
            ffmpeg_override,
        };
        let conn = this.connect()?;
        conn.execute_batch(SCHEMA_SQL)?;
        apply_migrations(&conn);
        Ok(this)
    }

    pub fn connect(&self) -> Result<Connection, DbError> {
        let conn = Connection::open(&self.db_path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
        )?;
        Ok(conn)
    }

    pub fn media_thumb_256_url(thumb_file: &str) -> String {
        if thumb_file.is_empty() {
            String::new()
        } else {
            format!("folio://localhost/thumb256/{}", thumb_file)
        }
    }

    pub fn media_thumb_1024_url(thumb_file: &str) -> String {
        if thumb_file.is_empty() {
            String::new()
        } else {
            format!("folio://localhost/thumb1024/{}", thumb_file)
        }
    }

    pub fn media_full_preview_url(media_id: i64, format: &str, media_type: &str) -> String {
        if media_type == "photo" && format.eq_ignore_ascii_case("HEIC") {
            format!("folio://localhost/preview/{}", media_id)
        } else {
            format!("folio://localhost/media/{}", media_id)
        }
    }

    pub fn media_file_url(media_id: i64) -> String {
        format!("folio://localhost/media/{}", media_id)
    }

    pub fn media_h264_url(media_id: i64) -> String {
        format!("folio://localhost/video-h264/{}", media_id)
    }

    pub fn media_motion_url(media_id: i64) -> String {
        format!("folio://localhost/motion/{}", media_id)
    }

    pub fn bootstrap(&self) -> Result<BootstrapResponse, DbError> {
        let conn = self.connect()?;

        let mut stmt = conn.prepare(
            "SELECT wr.id, wr.path, wr.label, wr.is_offline, wr.created_at, wr.last_scanned_at,
                    (SELECT COUNT(*) FROM media m JOIN folders f ON m.folder_id = f.id
                     WHERE f.root_id = wr.id AND m.is_live_companion = 0) as media_count
             FROM watched_roots wr
             ORDER BY wr.id ASC",
        )?;
        let roots: Vec<WatchedRoot> = stmt
            .query_map([], |row| {
                Ok(WatchedRoot {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    label: row.get(2)?,
                    is_offline: row.get::<_, i64>(3)? != 0,
                    created_at: row.get(4)?,
                    last_scanned_at: row.get(5)?,
                    media_count: row.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;

        let (
            total_media,
            photos_count,
            videos_count,
            has_gps_count,
            no_gps_count,
            offline_count,
            missing_count,
            live_photos_count,
            motion_photos_count,
            pending_thumbs_count,
        ): (i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) = conn.query_row(
            "SELECT
                COUNT(*),
                COALESCE(SUM(CASE WHEN media_type = 'photo' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN media_type = 'video' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN lat IS NOT NULL AND lon IS NOT NULL THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN lat IS NULL OR lon IS NULL THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN is_offline = 1 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN is_missing = 1 AND is_offline = 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN live_video_path IS NOT NULL THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN motion_photo_offset IS NOT NULL THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN thumb_ready = 0 AND is_offline = 0 AND is_missing = 0 THEN 1 ELSE 0 END), 0)
             FROM media
             WHERE is_live_companion = 0 AND is_hidden = 0",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                ))
            },
        )?;

        let pending_face_scan_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM media
             WHERE media_type = 'photo' AND is_live_companion = 0 AND thumb_ready = 1
               AND COALESCE(faces_scanned_model, '') != ?1",
            params![FACE_MODEL_VERSION],
            |r| r.get(0),
        )?;
        let pending_faces_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM face_regions WHERE status IN ('suggested', 'unassigned')",
            [],
            |r| r.get(0),
        )?;
        let unknown_clusters_count: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT cluster_id) FROM face_regions WHERE status = 'unassigned' AND cluster_id IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let hidden_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM media WHERE is_hidden = 1 AND is_live_companion = 0",
            [],
            |r| r.get(0),
        )?;
        let tags_count: i64 = conn.query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))?;
        let people = build_people_list(&conn)?;
        let folders = build_folder_tree(&conn)?;
        let tags = build_tag_tree(&conn)?;

        let mut scan_stmt = conn.prepare(
            "SELECT rl.id, COALESCE(wr.label, 'Archive'), rl.started_at, rl.finished_at,
                    rl.added_count, rl.moved_count, rl.deleted_count, rl.unchanged_count
             FROM rescan_log rl
             LEFT JOIN watched_roots wr ON rl.root_id = wr.id
             ORDER BY rl.id DESC LIMIT 8",
        )?;
        let recent_scans: Vec<RecentScanEntry> = scan_stmt
            .query_map([], |r| {
                Ok(RecentScanEntry {
                    id: r.get(0)?,
                    root_label: r.get(1)?,
                    started_at: r.get(2)?,
                    finished_at: r.get(3)?,
                    added_count: r.get(4)?,
                    moved_count: r.get(5)?,
                    deleted_count: r.get(6)?,
                    unchanged_count: r.get(7)?,
                })
            })?
            .collect::<Result<_, _>>()?;

        let db_size_kb = fs::metadata(&self.db_path).map(|m| m.len() / 1024).unwrap_or(0);
        let thumb_cache_kb = directory_size_kb(&self.thumb_256_dir)
            + directory_size_kb(&self.thumb_1024_dir)
            + directory_size_kb(&self.preview_2560_dir);
        let exif_path = resolve_exiftool_path(self.exiftool_override.as_deref());
        let ff_path = resolve_ffmpeg_path(self.ffmpeg_override.as_deref());
        let face_models = get_face_model_status(&self.models_dir);

        Ok(BootstrapResponse {
            roots,
            folders,
            tags,
            stats: LibraryStats {
                total_media,
                photos_count,
                videos_count,
                has_gps_count,
                no_gps_count,
                offline_count,
                missing_count,
                hidden_count,
                live_photos_count,
                motion_photos_count,
                pending_thumbs_count,
                pending_face_scan_count,
                pending_faces_count,
                unknown_clusters_count,
                people_count: people.len() as i64,
                tags_count,
                cached_tiles_count: count_cached_osm_tiles(&self.tile_dir),
                thumb_cache_kb,
                db_size_kb,
            },
            people,
            recent_scans,
            schema_sql: SCHEMA_SQL.to_string(),
            exiftool_available: exif_path.is_some(),
            exiftool_path: exif_path.map(|p| p.to_string_lossy().to_string()),
            ffmpeg_available: ff_path.is_some(),
            ffmpeg_path: ff_path.map(|p| p.to_string_lossy().to_string()),
            face_models,
        })
    }

    /// Add any absolute path on disk (local drive, external USB volume, or NAS share).
    pub fn add_watched_root(&self, abs_path: &str, label: Option<&str>) -> Result<WatchedRoot, DbError> {
        let trimmed = abs_path.trim();
        if trimmed.is_empty() {
            return Err(DbError::Validation("Folder path is required".into()));
        }
        let path_buf = PathBuf::from(trimmed);
        if !path_buf.is_absolute() {
            return Err(DbError::Validation("Watched root must be an absolute path".into()));
        }
        let normalized = path_buf.to_string_lossy().to_string();
        let default_label = path_buf
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| normalized.clone());
        let final_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or(default_label);

        let is_offline = if path_buf.is_dir() { 0 } else { 1 };
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO watched_roots (path, label, is_offline) VALUES (?1, ?2, ?3)",
            params![normalized, final_label, is_offline],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "INSERT OR IGNORE INTO folders (root_id, rel_path, name, parent_id) VALUES (?1, '', ?2, NULL)",
            params![id, final_label],
        )?;

        Ok(WatchedRoot {
            id,
            path: normalized,
            label: final_label,
            is_offline: is_offline != 0,
            created_at: chrono::Utc::now().to_rfc3339(),
            last_scanned_at: None,
            media_count: 0,
        })
    }

    pub fn remove_watched_root(&self, root_id: i64) -> Result<(), DbError> {
        let conn = self.connect()?;
        conn.execute("DELETE FROM watched_roots WHERE id = ?1", params![root_id])?;
        Ok(())
    }

    /// Explicit user action to delete records belonging to offline drives (never runs automatically).
    pub fn purge_offline_media(&self, root_id: Option<i64>) -> Result<usize, DbError> {
        let conn = self.connect()?;
        let count = if let Some(rid) = root_id {
            conn.execute(
                "DELETE FROM media WHERE is_offline = 1 AND folder_id IN (SELECT id FROM folders WHERE root_id = ?1)",
                params![rid],
            )?
        } else {
            conn.execute("DELETE FROM media WHERE is_offline = 1", [])?
        };
        Ok(count)
    }

    /// Explicit user action to forget files that disappeared from an ONLINE drive.
    /// Never removes records from offline drives.
    pub fn forget_missing_media(&self, root_id: Option<i64>) -> Result<usize, DbError> {
        let conn = self.connect()?;
        let count = if let Some(rid) = root_id {
            conn.execute(
                "DELETE FROM media
                 WHERE is_missing = 1 AND is_offline = 0
                   AND folder_id IN (SELECT id FROM folders WHERE root_id = ?1)",
                params![rid],
            )?
        } else {
            conn.execute(
                "DELETE FROM media WHERE is_missing = 1 AND is_offline = 0",
                [],
            )?
        };
        Ok(count)
    }

    /// Explicit user action: drop the index entries of the given items, but only those that are
    /// flagged missing on an online drive. Files on disk are never touched.
    pub fn forget_media_ids(&self, ids: &[i64]) -> Result<usize, DbError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let mut n = 0;
        for chunk in ids.chunks(500) {
            let ph = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "DELETE FROM media WHERE is_missing = 1 AND is_offline = 0 AND id IN ({})",
                ph
            );
            n += tx.execute(&sql, rusqlite::params_from_iter(chunk.iter()))?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Hide or unhide items (DB only; files are never touched).
    pub fn set_media_hidden(&self, ids: &[i64], hidden: bool) -> Result<usize, DbError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let mut n = 0;
        for chunk in ids.chunks(500) {
            let ph = vec!["?"; chunk.len()].join(",");
            let sql = format!("UPDATE media SET is_hidden = ?, updated_at = datetime('now') WHERE id IN ({})", ph);
            let mut vals: Vec<i64> = vec![if hidden { 1 } else { 0 }];
            vals.extend_from_slice(chunk);
            n += tx.execute(&sql, rusqlite::params_from_iter(vals.iter()))?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Month buckets for the timeline ruler, in the grid's current order. Only meaningful for
    /// date sorts; returns an empty list for other sorts.
    pub fn timeline_buckets(&self, filter: &MediaFilter) -> Result<Vec<TimelineBucket>, DbError> {
        let asc = filter.sort_by == "taken_asc";
        if !(asc || filter.sort_by == "taken_desc" || filter.sort_by.is_empty()) {
            return Ok(Vec::new());
        }
        let conn = self.connect()?;
        let (where_sql, values) = build_media_where(&conn, filter)?;
        let sql = format!(
            "SELECT substr(m.taken_at, 1, 7) AS ym, COUNT(*)
             FROM media m
             JOIN folders f ON m.folder_id = f.id
             JOIN watched_roots wr ON f.root_id = wr.id
             {} GROUP BY ym ORDER BY ym {}",
            where_sql,
            if asc { "ASC" } else { "DESC" }
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as usize))
        })?;
        let mut out = Vec::new();
        let mut offset = 0usize;
        for row in rows {
            let (ym, count) = row?;
            out.push(TimelineBucket { ym, count, offset });
            offset += count;
        }
        Ok(out)
    }

    /// SQLite-paged media query (LIMIT/OFFSET) so the grid never loads 50k rows into memory at once.
    pub fn query_media(&self, filter: &MediaFilter, lite: bool) -> Result<MediaQueryResult, DbError> {
        let t0 = Instant::now();
        let conn = self.connect()?;

        let (where_sql, values) = build_media_where(&conn, filter)?;

        // First query exact total matching rows (fast indexed COUNT in SQLite)
        let count_sql = format!(
            "SELECT COUNT(*) FROM media m
             JOIN folders f ON m.folder_id = f.id
             JOIN watched_roots wr ON f.root_id = wr.id
             {}",
            where_sql
        );
        let total: usize = conn.query_row(
            &count_sql,
            rusqlite::params_from_iter(values.iter()),
            |r| Ok(r.get::<_, i64>(0)? as usize),
        )?;

        let order_sql = match filter.sort_by.as_str() {
            "taken_asc" => "ORDER BY m.taken_at ASC, m.id ASC",
            "rating_desc" => "ORDER BY m.rating DESC, m.taken_at DESC",
            "name_asc" => "ORDER BY m.filename ASC",
            _ => "ORDER BY m.taken_at DESC, m.id DESC",
        };

        let offset = filter.offset.unwrap_or(0);
        let mut page_values = values;
        let limit_sql = if let Some(lim) = filter.limit {
            page_values.push(rusqlite::types::Value::Integer(lim as i64));
            page_values.push(rusqlite::types::Value::Integer(offset as i64));
            "LIMIT ? OFFSET ?"
        } else {
            ""
        };

        let sql = format!(
            "{}
             FROM media m
             JOIN folders f ON m.folder_id = f.id
             JOIN watched_roots wr ON f.root_id = wr.id
             {} {} {}",
            MEDIA_SELECT_COLS, where_sql, order_sql, limit_sql
        );

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(page_values.iter()), map_media_row)?;
        let mut items: Vec<MediaItem> = rows.collect::<Result<_, _>>()?;

        if !lite && items.len() <= 400 && !items.is_empty() {
            hydrate_tags_and_faces(&conn, &mut items)?;
        }

        Ok(MediaQueryResult {
            items,
            total,
            offset,
            query_ms: t0.elapsed().as_millis() as u64,
        })
    }

    pub fn get_media_by_id(&self, media_id: i64) -> Result<Option<MediaItem>, DbError> {
        let conn = self.connect()?;
        let sql = format!(
            "{}
             FROM media m
             JOIN folders f ON m.folder_id = f.id
             JOIN watched_roots wr ON f.root_id = wr.id
             WHERE m.id = ?1",
            MEDIA_SELECT_COLS
        );
        let row = conn
            .query_row(&sql, params![media_id], map_media_row)
            .optional()?;

        if let Some(item) = row {
            let mut list = vec![item];
            hydrate_tags_and_faces(&conn, &mut list)?;
            return Ok(list.into_iter().next());
        }
        Ok(None)
    }

    pub fn get_media_render_info(&self, media_id: i64) -> Result<Option<MediaRenderInfo>, DbError> {
        let conn = self.connect()?;
        let row = conn
            .query_row(
                "SELECT id, content_hash, source_file, format, media_type, orientation, is_hdr,
                        is_offline, is_missing, thumb_file, live_video_path, motion_photo_offset
                 FROM media WHERE id = ?1",
                params![media_id],
                |r| {
                    let live_path: Option<String> = r.get(10)?;
                    let motion_off: Option<i64> = r.get(11)?;
                    Ok(MediaRenderInfo {
                        id: r.get(0)?,
                        content_hash: r.get(1)?,
                        source_file: PathBuf::from(r.get::<_, String>(2)?),
                        format: r.get(3)?,
                        media_type: r.get(4)?,
                        orientation: r.get(5)?,
                        is_hdr: r.get::<_, i64>(6)? != 0,
                        is_offline: r.get::<_, i64>(7)? != 0,
                        is_missing: r.get::<_, i64>(8)? != 0,
                        thumb_file: r.get(9)?,
                        live_video_path: live_path.map(PathBuf::from),
                        motion_photo_offset: motion_off.and_then(|v| u64::try_from(v).ok()),
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn set_media_rating(&self, media_ids: &[i64], rating: i64) -> Result<usize, DbError> {
        if !(0..=5).contains(&rating) {
            return Err(DbError::Validation("Rating must be between 0 and 5".into()));
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let mut updated = 0;
        {
            let mut stmt = tx.prepare(
                "UPDATE media
                 SET rating = ?1, rating_source = 'folio', rating_updated_at = datetime('now'),
                     updated_at = datetime('now')
                 WHERE id = ?2",
            )?;
            for id in media_ids {
                updated += stmt.execute(params![rating, id])?;
            }
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn create_tag(&self, name: &str, parent_id: Option<i64>) -> Result<(i64, String), DbError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DbError::Validation("Tag name is required".into()));
        }
        let conn = self.connect()?;
        let full_path = if let Some(pid) = parent_id {
            let parent_path: String = conn.query_row(
                "SELECT full_path FROM tags WHERE id = ?1",
                params![pid],
                |r| r.get(0),
            )?;
            format!("{} > {}", parent_path, trimmed)
        } else {
            trimmed.to_string()
        };
        conn.execute(
            "INSERT INTO tags (name, parent_id, full_path) VALUES (?1, ?2, ?3)",
            params![trimmed, parent_id, full_path],
        )?;
        Ok((conn.last_insert_rowid(), full_path))
    }

    pub fn rename_tag(&self, id: i64, name: &str) -> Result<(), DbError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DbError::Validation("Tag name is required".into()));
        }
        let mut conn = self.connect()?;
        conn.execute("UPDATE tags SET name = ?1 WHERE id = ?2", params![trimmed, id])?;
        rebuild_tag_full_paths(&mut conn)?;
        Ok(())
    }

    pub fn merge_tags(&self, source_tag_id: i64, target_tag_id: i64) -> Result<(), DbError> {
        if source_tag_id == target_tag_id {
            return Err(DbError::Validation("Select two distinct tags to merge".into()));
        }
        let mut conn = self.connect()?;
        let descendants = get_descendant_tag_ids(&conn, source_tag_id)?;
        if descendants.contains(&target_tag_id) {
            return Err(DbError::Validation("Cannot merge a parent tag into its own child".into()));
        }
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO media_tags (media_id, tag_id, source)
             SELECT media_id, ?1, source FROM media_tags WHERE tag_id = ?2",
            params![target_tag_id, source_tag_id],
        )?;
        tx.execute(
            "UPDATE tags SET parent_id = ?1 WHERE parent_id = ?2",
            params![target_tag_id, source_tag_id],
        )?;
        tx.execute("DELETE FROM tags WHERE id = ?1", params![source_tag_id])?;
        tx.commit()?;
        rebuild_tag_full_paths(&mut conn)?;
        Ok(())
    }

    pub fn delete_tag(&self, id: i64) -> Result<(), DbError> {
        let conn = self.connect()?;
        conn.execute("DELETE FROM tags WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn add_tag_to_media(&self, media_ids: &[i64], tag_id: i64) -> Result<(), DbError> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO media_tags (media_id, tag_id, source, updated_at)
                 VALUES (?1, ?2, 'folio', datetime('now'))
                 ON CONFLICT(media_id, tag_id) DO UPDATE SET source = 'folio', updated_at = datetime('now')",
            )?;
            for mid in media_ids {
                stmt.execute(params![mid, tag_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_tag_from_media(&self, media_ids: &[i64], tag_id: i64) -> Result<(), DbError> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM media_tags WHERE media_id = ?1 AND tag_id = ?2")?;
            for mid in media_ids {
                stmt.execute(params![mid, tag_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn assign_media_gps(&self, payload: &GpsAssignPayload) -> Result<usize, DbError> {
        if payload.media_ids.is_empty() {
            return Err(DbError::Validation("No media IDs provided".into()));
        }
        let mut conn = self.connect()?;
        let (lat, lon, loc): (Option<f64>, Option<f64>, Option<String>) = if payload.clear == Some(true) {
            (None, None, None)
        } else if let Some(src_id) = payload.copy_from_media_id {
            let (s_lat, s_lon, s_loc): (Option<f64>, Option<f64>, Option<String>) = conn.query_row(
                "SELECT lat, lon, location_name FROM media WHERE id = ?1",
                params![src_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if s_lat.is_none() || s_lon.is_none() {
                return Err(DbError::Validation("Source photo does not have GPS coordinates".into()));
            }
            (s_lat, s_lon, s_loc)
        } else {
            let la = payload.lat.ok_or_else(|| DbError::Validation("Latitude required".into()))?;
            let lo = payload.lon.ok_or_else(|| DbError::Validation("Longitude required".into()))?;
            if !(-90.0..=90.0).contains(&la) || !(-180.0..=180.0).contains(&lo) {
                return Err(DbError::Validation("Coordinates out of bounds".into()));
            }
            let name = payload
                .location_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("{:.4}°, {:.4}°", la, lo));
            (Some(la), Some(lo), Some(name))
        };

        let tx = conn.transaction()?;
        let mut updated = 0;
        {
            let mut stmt = tx.prepare(
                "UPDATE media
                 SET lat = ?1, lon = ?2, location_name = ?3,
                     gps_source = 'folio', gps_updated_at = datetime('now'),
                     updated_at = datetime('now')
                 WHERE id = ?4",
            )?;
            for id in &payload.media_ids {
                updated += stmt.execute(params![lat, lon, loc, id])?;
            }
        }
        tx.commit()?;
        Ok(updated)
    }

    pub fn get_face_review_queue(&self, threshold: f64) -> Result<Vec<FaceRegion>, DbError> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT fr.id, fr.media_id, fr.person_id, p.name, fr.suggested_person_id, sp.name,
                    fr.status, fr.confidence, fr.detection_score, fr.cluster_id,
                    fr.x, fr.y, fr.w, fr.h, fr.source,
                    m.filename, m.thumb_file, m.taken_at
             FROM face_regions fr
             JOIN media m ON fr.media_id = m.id
             LEFT JOIN people p ON fr.person_id = p.id
             LEFT JOIN people sp ON fr.suggested_person_id = sp.id
             WHERE (fr.status = 'suggested' AND fr.confidence >= ?1)
                OR (fr.status = 'unassigned' AND fr.embedding_blob IS NULL)
             ORDER BY fr.confidence DESC, fr.id ASC
             LIMIT 300",
        )?;
        let rows = stmt
            .query_map(params![threshold], |r| {
                let media_id: i64 = r.get(1)?;
                let thumb_file: String = r.get(16)?;
                Ok(FaceRegion {
                    id: r.get(0)?,
                    media_id,
                    person_id: r.get(2)?,
                    person_name: r.get(3)?,
                    suggested_person_id: r.get(4)?,
                    suggested_person_name: r.get(5)?,
                    status: r.get(6)?,
                    confidence: r.get(7)?,
                    detection_score: r.get(8)?,
                    cluster_id: r.get(9)?,
                    x: r.get(10)?,
                    y: r.get(11)?,
                    w: r.get(12)?,
                    h: r.get(13)?,
                    source: r.get(14)?,
                    media_filename: r.get(15)?,
                    media_thumb_url: Some(Self::media_thumb_1024_url(&thumb_file)),
                    media_url: Some(Self::media_file_url(media_id)),
                    media_taken_at: r.get(17)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    pub fn get_unknown_face_clusters(&self) -> Result<Vec<FaceCluster>, DbError> {
        let conn = self.connect()?;
        let mut stmt = conn.prepare(
            "SELECT fr.id, fr.media_id, fr.person_id, p.name, fr.suggested_person_id, sp.name,
                    fr.status, fr.confidence, fr.detection_score, fr.cluster_id,
                    fr.x, fr.y, fr.w, fr.h, fr.source,
                    m.filename, m.thumb_file, m.taken_at
             FROM face_regions fr
             JOIN media m ON fr.media_id = m.id
             LEFT JOIN people p ON fr.person_id = p.id
             LEFT JOIN people sp ON fr.suggested_person_id = sp.id
             WHERE fr.status = 'unassigned' AND fr.cluster_id IS NOT NULL
             ORDER BY fr.cluster_id ASC, fr.detection_score DESC, fr.id ASC
             LIMIT 1200",
        )?;
        let rows: Vec<FaceRegion> = stmt
            .query_map([], |r| {
                let media_id: i64 = r.get(1)?;
                let thumb_file: String = r.get(16)?;
                Ok(FaceRegion {
                    id: r.get(0)?,
                    media_id,
                    person_id: r.get(2)?,
                    person_name: r.get(3)?,
                    suggested_person_id: r.get(4)?,
                    suggested_person_name: r.get(5)?,
                    status: r.get(6)?,
                    confidence: r.get(7)?,
                    detection_score: r.get(8)?,
                    cluster_id: r.get(9)?,
                    x: r.get(10)?,
                    y: r.get(11)?,
                    w: r.get(12)?,
                    h: r.get(13)?,
                    source: r.get(14)?,
                    media_filename: r.get(15)?,
                    media_thumb_url: Some(Self::media_thumb_1024_url(&thumb_file)),
                    media_url: Some(Self::media_file_url(media_id)),
                    media_taken_at: r.get(17)?,
                })
            })?
            .collect::<Result<_, _>>()?;

        let mut by_cluster: BTreeMap<i64, Vec<FaceRegion>> = BTreeMap::new();
        for f in rows {
            if let Some(cid) = f.cluster_id {
                by_cluster.entry(cid).or_default().push(f);
            }
        }
        let mut clusters: Vec<FaceCluster> = by_cluster
            .into_iter()
            .map(|(cid, faces)| FaceCluster {
                cluster_id: cid,
                face_count: faces.len(),
                faces,
            })
            .collect();
        clusters.sort_by(|a, b| {
            b.face_count
                .cmp(&a.face_count)
                .then_with(|| a.cluster_id.cmp(&b.cluster_id))
        });
        Ok(clusters)
    }

    pub fn submit_face_decision(
        &self,
        face_id: i64,
        payload: &FaceDecisionPayload,
        match_threshold: f64,
    ) -> Result<(), DbError> {
        let conn = self.connect()?;
        match payload.action.as_str() {
            "confirm" => {
                let target_pid = match payload.person_id {
                    Some(pid) => pid,
                    None => conn
                        .query_row(
                            "SELECT suggested_person_id FROM face_regions WHERE id = ?1",
                            params![face_id],
                            |r| r.get::<_, Option<i64>>(0),
                        )?
                        .ok_or_else(|| DbError::Validation("No person selected".into()))?,
                };
                conn.execute(
                    "UPDATE face_regions
                     SET person_id = ?1, suggested_person_id = ?1, status = 'confirmed',
                         confidence = 1.0, cluster_id = NULL, updated_at = datetime('now')
                     WHERE id = ?2",
                    params![target_pid, face_id],
                )?;
                conn.execute(
                    "UPDATE people SET cover_face_id = COALESCE(cover_face_id, ?1) WHERE id = ?2",
                    params![face_id, target_pid],
                )?;
                drop(conn);
                let _ = rematch_and_cluster_faces(self, match_threshold);
            }
            "assign_new" => {
                let name = payload
                    .new_person_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| DbError::Validation("Person name required".into()))?;
                let pid = ensure_person(&conn, name, Some(face_id))?;
                conn.execute(
                    "UPDATE face_regions
                     SET person_id = ?1, suggested_person_id = ?1, status = 'confirmed',
                         confidence = 1.0, cluster_id = NULL, updated_at = datetime('now')
                     WHERE id = ?2",
                    params![pid, face_id],
                )?;
                drop(conn);
                let _ = rematch_and_cluster_faces(self, match_threshold);
            }
            "reject" => {
                // Record per-person rejection so this face is NEVER suggested for that person again!
                let rejected_pid: Option<i64> = payload.person_id.or_else(|| {
                    conn.query_row(
                        "SELECT suggested_person_id FROM face_regions WHERE id = ?1",
                        params![face_id],
                        |r| r.get::<_, Option<i64>>(0),
                    )
                    .ok()
                    .flatten()
                });
                if let Some(pid) = rejected_pid {
                    conn.execute(
                        "INSERT OR IGNORE INTO face_rejections (face_id, person_id) VALUES (?1, ?2)",
                        params![face_id, pid],
                    )?;
                    conn.execute(
                        "UPDATE face_regions
                         SET status = 'unassigned', suggested_person_id = NULL, confidence = 0.0,
                             updated_at = datetime('now')
                         WHERE id = ?1",
                        params![face_id],
                    )?;
                    drop(conn);
                    let _ = rematch_and_cluster_faces(self, match_threshold);
                } else {
                    conn.execute(
                        "UPDATE face_regions
                         SET status = 'rejected', suggested_person_id = NULL, cluster_id = NULL,
                             updated_at = datetime('now')
                         WHERE id = ?1",
                        params![face_id],
                    )?;
                }
            }
            "dismiss" => {
                conn.execute(
                    "UPDATE face_regions
                     SET status = 'rejected', suggested_person_id = NULL, cluster_id = NULL,
                         updated_at = datetime('now')
                     WHERE id = ?1",
                    params![face_id],
                )?;
            }
            _ => return Err(DbError::Validation("Unknown face action".into())),
        }
        Ok(())
    }

    pub fn name_face_cluster(
        &self,
        payload: &FaceClusterActionPayload,
        match_threshold: f64,
    ) -> Result<usize, DbError> {
        let conn = self.connect()?;
        let first_face_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM face_regions WHERE status = 'unassigned' AND cluster_id = ?1 ORDER BY detection_score DESC LIMIT 1",
                params![payload.cluster_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(cover_fid) = first_face_id else {
            return Ok(0);
        };

        let target_pid = if let Some(pid) = payload.person_id {
            pid
        } else {
            let name = payload
                .new_person_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| DbError::Validation("Person name or existing person required".into()))?;
            ensure_person(&conn, name, Some(cover_fid))?
        };

        let updated = conn.execute(
            "UPDATE face_regions
             SET person_id = ?1, suggested_person_id = ?1, status = 'confirmed',
                 confidence = 1.0, cluster_id = NULL, updated_at = datetime('now')
             WHERE status = 'unassigned' AND cluster_id = ?2",
            params![target_pid, payload.cluster_id],
        )?;
        conn.execute(
            "UPDATE people SET cover_face_id = COALESCE(cover_face_id, ?1) WHERE id = ?2",
            params![cover_fid, target_pid],
        )?;
        drop(conn);
        let _ = rematch_and_cluster_faces(self, match_threshold);
        Ok(updated)
    }

    pub fn dismiss_face_cluster(&self, cluster_id: i64) -> Result<usize, DbError> {
        let conn = self.connect()?;
        let updated = conn.execute(
            "UPDATE face_regions
             SET status = 'rejected', suggested_person_id = NULL, cluster_id = NULL,
                 updated_at = datetime('now')
             WHERE status = 'unassigned' AND cluster_id = ?1",
            params![cluster_id],
        )?;
        Ok(updated)
    }

    pub fn rename_person(&self, id: i64, name: &str) -> Result<(), DbError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DbError::Validation("Person name required".into()));
        }
        let conn = self.connect()?;
        conn.execute("UPDATE people SET name = ?1 WHERE id = ?2", params![trimmed, id])?;
        Ok(())
    }

    pub fn merge_people(&self, source_id: i64, target_id: i64) -> Result<(), DbError> {
        if source_id == target_id {
            return Err(DbError::Validation("Select two distinct people".into()));
        }
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE face_regions SET person_id = ?1, updated_at = datetime('now') WHERE person_id = ?2",
            params![target_id, source_id],
        )?;
        tx.execute(
            "UPDATE face_regions SET suggested_person_id = ?1, updated_at = datetime('now') WHERE suggested_person_id = ?2",
            params![target_id, source_id],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO face_rejections (face_id, person_id, rejected_at)
             SELECT face_id, ?1, rejected_at FROM face_rejections WHERE person_id = ?2",
            params![target_id, source_id],
        )?;
        tx.execute("DELETE FROM people WHERE id = ?1", params![source_id])?;
        tx.commit()?;
        drop(conn);
        let _ = rematch_and_cluster_faces(self, DEFAULT_MATCH_THRESHOLD);
        Ok(())
    }
}

/// Builds the shared `WHERE` clause (and bound values) for a media filter.
fn build_media_where(conn: &Connection, filter: &MediaFilter) -> Result<(String, Vec<rusqlite::types::Value>), DbError> {
        let mut clauses: Vec<String> = vec!["m.is_live_companion = 0".to_string()];
        let mut values: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(fid) = filter.folder_id {
            let ids = get_descendant_folder_ids(conn, fid)?;
            if !ids.is_empty() {
                let ph = vec!["?"; ids.len()].join(",");
                clauses.push(format!("m.folder_id IN ({})", ph));
                for id in ids {
                    values.push(rusqlite::types::Value::Integer(id));
                }
            }
        }

        if let Some(tid) = filter.tag_id {
            let ids = get_descendant_tag_ids(conn, tid)?;
            if !ids.is_empty() {
                let ph = vec!["?"; ids.len()].join(",");
                clauses.push(format!(
                    "EXISTS (SELECT 1 FROM media_tags mt WHERE mt.media_id = m.id AND mt.tag_id IN ({}))",
                    ph
                ));
                for id in ids {
                    values.push(rusqlite::types::Value::Integer(id));
                }
            }
        }

        if let Some(pid) = filter.person_id {
            clauses.push(
                "EXISTS (SELECT 1 FROM face_regions fr WHERE fr.media_id = m.id AND fr.person_id = ? AND fr.status = 'confirmed')".to_string(),
            );
            values.push(rusqlite::types::Value::Integer(pid));
        }

        if filter.min_rating > 0 && filter.min_rating <= 5 {
            clauses.push("m.rating >= ?".to_string());
            values.push(rusqlite::types::Value::Integer(filter.min_rating));
        }

        if filter.media_type == "photo" || filter.media_type == "video" {
            clauses.push("m.media_type = ?".to_string());
            values.push(rusqlite::types::Value::Text(filter.media_type.clone()));
        }

        if matches!(filter.format.as_str(), "JPG" | "HEIC" | "PNG" | "MP4" | "MOV") {
            clauses.push("m.format = ?".to_string());
            values.push(rusqlite::types::Value::Text(filter.format.clone()));
        }

        if filter.gps == "has_gps" {
            clauses.push("m.lat IS NOT NULL AND m.lon IS NOT NULL".to_string());
        } else if filter.gps == "no_gps" {
            clauses.push("(m.lat IS NULL OR m.lon IS NULL)".to_string());
        }

        if filter.missing_only {
            clauses.push("(m.is_missing = 1 AND m.is_offline = 0)".to_string());
        }

        if !filter.date_from.trim().is_empty() {
            clauses.push("m.taken_at >= ?".to_string());
            values.push(rusqlite::types::Value::Text(filter.date_from.trim().to_string()));
        }
        if !filter.date_to.trim().is_empty() {
            clauses.push("m.taken_at <= ?".to_string());
            values.push(rusqlite::types::Value::Text(format!("{}T23:59:59", filter.date_to.trim())));
        }

        if !filter.q.trim().is_empty() {
            let like = format!("%{}%", filter.q.trim());
            clauses.push(
                "(m.filename LIKE ? OR m.rel_path LIKE ? OR COALESCE(m.camera_model, '') LIKE ? OR COALESCE(m.location_name, '') LIKE ? OR EXISTS (SELECT 1 FROM media_tags mt JOIN tags t ON mt.tag_id = t.id WHERE mt.media_id = m.id AND t.full_path LIKE ?) OR EXISTS (SELECT 1 FROM face_regions fr JOIN people p ON fr.person_id = p.id WHERE fr.media_id = m.id AND fr.status = 'confirmed' AND p.name LIKE ?))".to_string(),
            );
            for _ in 0..6 {
                values.push(rusqlite::types::Value::Text(like.clone()));
            }
        }


        if filter.hidden_only {
            clauses.push("m.is_hidden = 1".to_string());
        } else {
            clauses.push("m.is_hidden = 0".to_string());
        }
        Ok((format!("WHERE {}", clauses.join(" AND ")), values))
}

fn apply_migrations(conn: &Connection) {
    let alters = [
        "ALTER TABLE watched_roots ADD COLUMN is_offline INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE media ADD COLUMN is_offline INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE media ADD COLUMN video_rotation INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE media ADD COLUMN video_codec TEXT",
        "ALTER TABLE media ADD COLUMN is_hdr INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE media ADD COLUMN taken_at_utc TEXT",
        "ALTER TABLE media ADD COLUMN taken_tz_offset TEXT",
        "ALTER TABLE media ADD COLUMN thumb_ready INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE media ADD COLUMN content_identifier TEXT",
        "ALTER TABLE media ADD COLUMN live_video_path TEXT",
        "ALTER TABLE media ADD COLUMN is_live_companion INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE media ADD COLUMN motion_photo_offset INTEGER",
        "ALTER TABLE media ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0",
        // Step 3 face scanning + Step 5 metadata provenance
        "ALTER TABLE media ADD COLUMN gps_source TEXT NOT NULL DEFAULT 'file'",
        "ALTER TABLE media ADD COLUMN gps_updated_at TEXT",
        "ALTER TABLE media ADD COLUMN rating_source TEXT NOT NULL DEFAULT 'file'",
        "ALTER TABLE media ADD COLUMN rating_updated_at TEXT",
        "ALTER TABLE media ADD COLUMN faces_scanned_model TEXT",
        "ALTER TABLE media ADD COLUMN faces_scanned_at TEXT",
        "ALTER TABLE media_tags ADD COLUMN updated_at TEXT NOT NULL DEFAULT (datetime('now'))",
        "ALTER TABLE face_regions ADD COLUMN detection_score REAL NOT NULL DEFAULT 1.0",
        "ALTER TABLE face_regions ADD COLUMN embedding_blob BLOB",
        "ALTER TABLE face_regions ADD COLUMN cluster_id INTEGER",
        "ALTER TABLE face_regions ADD COLUMN updated_at TEXT NOT NULL DEFAULT (datetime('now'))",
    ];
    for stmt in alters {
        let _ = conn.execute(stmt, []);
    }
    let _ = conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS face_rejections (
           face_id INTEGER NOT NULL REFERENCES face_regions(id) ON DELETE CASCADE,
           person_id INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
           rejected_at TEXT NOT NULL DEFAULT (datetime('now')),
           PRIMARY KEY (face_id, person_id)
         );
         CREATE INDEX IF NOT EXISTS idx_media_hidden ON media(is_hidden);
         CREATE INDEX IF NOT EXISTS idx_media_faces_scanned ON media(faces_scanned_model);
         CREATE INDEX IF NOT EXISTS idx_faces_cluster ON face_regions(cluster_id) WHERE cluster_id IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_face_rejections_face ON face_rejections(face_id);",
    );
}

fn map_media_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaItem> {
    let id: i64 = row.get(0)?;
    let folder_rel: String = row.get(3)?;
    let root_label: String = row.get(4)?;
    let format: String = row.get(8)?;
    let media_type: String = row.get(9)?;
    let thumb_file: String = row.get(34)?;
    let thumb_ready: bool = row.get::<_, i64>(35)? != 0;
    let live_video_path: Option<String> = row.get(36)?;
    let motion_photo_offset: Option<i64> = row.get(37)?;
    let is_live_photo = live_video_path.is_some();
    let is_motion_photo = motion_photo_offset.is_some();
    let motion_url = if is_live_photo || is_motion_photo {
        Some(FolioDb::media_motion_url(id))
    } else {
        None
    };

    Ok(MediaItem {
        id,
        content_hash: row.get(1)?,
        folder_id: row.get(2)?,
        folder_path: if folder_rel.is_empty() {
            root_label.clone()
        } else {
            folder_rel
        },
        root_label,
        rel_path: row.get(5)?,
        source_file: row.get(6)?,
        filename: row.get(7)?,
        format: format.clone(),
        media_type: media_type.clone(),
        file_size: row.get(10)?,
        width: row.get(11)?,
        height: row.get(12)?,
        duration_sec: row.get(13)?,
        orientation: row.get(14)?,
        video_rotation: row.get(15)?,
        video_codec: row.get(16)?,
        is_hdr: row.get::<_, i64>(17)? != 0,
        taken_at: row.get(18)?,
        taken_at_utc: row.get(19)?,
        taken_tz_offset: row.get(20)?,
        camera_make: row.get(21)?,
        camera_model: row.get(22)?,
        lens_model: row.get(23)?,
        focal_length: row.get(24)?,
        aperture: row.get(25)?,
        shutter_speed: row.get(26)?,
        iso: row.get(27)?,
        lat: row.get(28)?,
        lon: row.get(29)?,
        location_name: row.get(30)?,
        rating: row.get(31)?,
        is_offline: row.get::<_, i64>(32)? != 0,
        is_missing: row.get::<_, i64>(33)? != 0,
        thumb_ready,
        is_live_photo,
        is_motion_photo,
        thumb_url: FolioDb::media_thumb_256_url(&thumb_file),
        preview_url: FolioDb::media_thumb_1024_url(&thumb_file),
        full_preview_url: FolioDb::media_full_preview_url(id, &format, &media_type),
        media_url: FolioDb::media_file_url(id),
        h264_url: FolioDb::media_h264_url(id),
        motion_url,
        tags: Vec::new(),
        faces: Vec::new(),
    })
}

pub fn ensure_folder_hierarchy(conn: &Connection, root_id: i64, root_label: &str, rel_dir: &str) -> Result<i64, DbError> {
    let normalized = rel_dir.trim_matches('/').replace('\\', "/");
    let root_folder_id: i64 = match conn
        .query_row(
            "SELECT id FROM folders WHERE root_id = ?1 AND rel_path = ''",
            params![root_id],
            |r| r.get(0),
        )
        .optional()?
    {
        Some(id) => id,
        None => {
            conn.execute(
                "INSERT INTO folders (root_id, rel_path, name, parent_id) VALUES (?1, '', ?2, NULL)",
                params![root_id, root_label],
            )?;
            conn.last_insert_rowid()
        }
    };

    if normalized.is_empty() || normalized == "." {
        return Ok(root_folder_id);
    }

    let mut parent_id = root_folder_id;
    let mut running = String::new();
    for part in normalized.split('/').filter(|p| !p.is_empty()) {
        if !running.is_empty() {
            running.push('/');
        }
        running.push_str(part);
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM folders WHERE root_id = ?1 AND rel_path = ?2",
                params![root_id, running],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            parent_id = id;
        } else {
            conn.execute(
                "INSERT INTO folders (root_id, rel_path, name, parent_id) VALUES (?1, ?2, ?3, ?4)",
                params![root_id, running, part, parent_id],
            )?;
            parent_id = conn.last_insert_rowid();
        }
    }
    Ok(parent_id)
}

pub fn ensure_tag_hierarchy(conn: &Connection, full_path: &str) -> Result<i64, DbError> {
    let parts: Vec<&str> = full_path.split('>').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let mut parent_id: Option<i64> = None;
    let mut running = String::new();
    let mut last_id = 0;

    for part in parts {
        if !running.is_empty() {
            running.push_str(" > ");
        }
        running.push_str(part);
        let existing: Option<i64> = conn
            .query_row("SELECT id FROM tags WHERE full_path = ?1", params![running], |r| r.get(0))
            .optional()?;
        if let Some(id) = existing {
            parent_id = Some(id);
            last_id = id;
        } else {
            conn.execute(
                "INSERT INTO tags (name, parent_id, full_path) VALUES (?1, ?2, ?3)",
                params![part, parent_id, running],
            )?;
            let id = conn.last_insert_rowid();
            parent_id = Some(id);
            last_id = id;
        }
    }
    Ok(last_id)
}

pub fn ensure_person(conn: &Connection, name: &str, cover_face_id: Option<i64>) -> Result<i64, DbError> {
    if let Some(id) = conn
        .query_row("SELECT id FROM people WHERE name = ?1", params![name], |r| r.get(0))
        .optional()?
    {
        if let Some(cf) = cover_face_id {
            conn.execute(
                "UPDATE people SET cover_face_id = COALESCE(cover_face_id, ?1) WHERE id = ?2",
                params![cf, id],
            )?;
        }
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO people (name, cover_face_id) VALUES (?1, ?2)",
        params![name, cover_face_id],
    )?;
    Ok(conn.last_insert_rowid())
}

fn get_descendant_folder_ids(conn: &Connection, folder_id: i64) -> Result<Vec<i64>, DbError> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE sub(id) AS (
           SELECT id FROM folders WHERE id = ?1
           UNION ALL
           SELECT f.id FROM folders f JOIN sub s ON f.parent_id = s.id
         )
         SELECT id FROM sub",
    )?;
    let rows = stmt
        .query_map(params![folder_id], |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    Ok(rows)
}

fn get_descendant_tag_ids(conn: &Connection, tag_id: i64) -> Result<Vec<i64>, DbError> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE sub(id) AS (
           SELECT id FROM tags WHERE id = ?1
           UNION ALL
           SELECT t.id FROM tags t JOIN sub s ON t.parent_id = s.id
         )
         SELECT id FROM sub",
    )?;
    let rows = stmt
        .query_map(params![tag_id], |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    Ok(rows)
}

fn rebuild_tag_full_paths(conn: &mut Connection) -> Result<(), DbError> {
    let all: Vec<(i64, String, Option<i64>)> = {
        let mut stmt = conn.prepare("SELECT id, name, parent_id FROM tags")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let by_id: HashMap<i64, (String, Option<i64>)> =
        all.iter().map(|(id, n, p)| (*id, (n.clone(), *p))).collect();
    let tx = conn.transaction()?;
    {
        let mut upd = tx.prepare("UPDATE tags SET full_path = ?1 WHERE id = ?2")?;
        for (id, name, parent_id) in &all {
            let mut parts = vec![name.clone()];
            let mut cur = *parent_id;
            let mut depth = 0;
            while let Some(pid) = cur {
                if depth > 32 {
                    break;
                }
                depth += 1;
                if let Some((pname, next_p)) = by_id.get(&pid) {
                    parts.push(pname.clone());
                    cur = *next_p;
                } else {
                    break;
                }
            }
            parts.reverse();
            upd.execute(params![parts.join(" > "), id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn hydrate_tags_and_faces(conn: &Connection, items: &mut [MediaItem]) -> Result<(), DbError> {
    let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
    let ph = vec!["?"; ids.len()].join(",");
    let sql_vals: Vec<rusqlite::types::Value> =
        ids.iter().map(|id| rusqlite::types::Value::Integer(*id)).collect();

    let tag_sql = format!(
        "SELECT mt.media_id, t.id, t.name, t.full_path
         FROM media_tags mt JOIN tags t ON mt.tag_id = t.id
         WHERE mt.media_id IN ({}) ORDER BY t.full_path ASC",
        ph
    );
    let mut tags_by_media: HashMap<i64, Vec<MediaTagRef>> = HashMap::new();
    {
        let mut stmt = conn.prepare(&tag_sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(sql_vals.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                MediaTagRef {
                    id: r.get(1)?,
                    name: r.get(2)?,
                    full_path: r.get(3)?,
                },
            ))
        })?;
        for row in rows {
            let (mid, tag) = row?;
            tags_by_media.entry(mid).or_default().push(tag);
        }
    }

    let face_sql = format!(
        "SELECT fr.id, fr.media_id, fr.person_id, p.name, fr.suggested_person_id, sp.name,
                fr.status, fr.confidence, fr.detection_score, fr.cluster_id,
                fr.x, fr.y, fr.w, fr.h, fr.source
         FROM face_regions fr
         LEFT JOIN people p ON fr.person_id = p.id
         LEFT JOIN people sp ON fr.suggested_person_id = sp.id
         WHERE fr.media_id IN ({}) AND fr.status != 'rejected'",
        ph
    );
    let mut faces_by_media: HashMap<i64, Vec<FaceRegion>> = HashMap::new();
    {
        let mut stmt = conn.prepare(&face_sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(sql_vals.iter()), |r| {
            let mid: i64 = r.get(1)?;
            Ok((
                mid,
                FaceRegion {
                    id: r.get(0)?,
                    media_id: mid,
                    person_id: r.get(2)?,
                    person_name: r.get(3)?,
                    suggested_person_id: r.get(4)?,
                    suggested_person_name: r.get(5)?,
                    status: r.get(6)?,
                    confidence: r.get(7)?,
                    detection_score: r.get(8)?,
                    cluster_id: r.get(9)?,
                    x: r.get(10)?,
                    y: r.get(11)?,
                    w: r.get(12)?,
                    h: r.get(13)?,
                    source: r.get(14)?,
                    media_filename: None,
                    media_thumb_url: None,
                    media_url: None,
                    media_taken_at: None,
                },
            ))
        })?;
        for row in rows {
            let (mid, face) = row?;
            faces_by_media.entry(mid).or_default().push(face);
        }
    }

    for item in items.iter_mut() {
        if let Some(t) = tags_by_media.remove(&item.id) {
            item.tags = t;
        }
        if let Some(f) = faces_by_media.remove(&item.id) {
            item.faces = f;
        }
    }
    Ok(())
}

fn build_folder_tree(conn: &Connection) -> Result<Vec<FolderNode>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.root_id, f.rel_path, f.name, f.parent_id, wr.is_offline,
                (SELECT COUNT(*) FROM media m WHERE m.folder_id = f.id AND m.is_live_companion = 0) as direct_count
         FROM folders f
         JOIN watched_roots wr ON f.root_id = wr.id
         ORDER BY f.root_id ASC, f.rel_path ASC",
    )?;
    let flat: Vec<FolderNode> = stmt
        .query_map([], |r| {
            Ok(FolderNode {
                id: r.get(0)?,
                root_id: r.get(1)?,
                rel_path: r.get(2)?,
                name: r.get(3)?,
                parent_id: r.get(4)?,
                is_offline: r.get::<_, i64>(5)? != 0,
                media_count: r.get(6)?,
                children: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut children_map: HashMap<Option<i64>, Vec<FolderNode>> = HashMap::new();
    for node in flat {
        children_map.entry(node.parent_id).or_default().push(node);
    }

    fn attach(parent: Option<i64>, map: &mut HashMap<Option<i64>, Vec<FolderNode>>) -> Vec<FolderNode> {
        let mut list = map.remove(&parent).unwrap_or_default();
        for node in &mut list {
            node.children = attach(Some(node.id), map);
            let child_sum: i64 = node.children.iter().map(|c| c.media_count).sum();
            node.media_count += child_sum;
        }
        list
    }

    Ok(attach(None, &mut children_map))
}

fn build_tag_tree(conn: &Connection) -> Result<Vec<TagNode>, DbError> {
    let mut stmt = conn.prepare("SELECT id, name, parent_id, full_path FROM tags ORDER BY full_path ASC")?;
    let flat: Vec<TagNode> = stmt
        .query_map([], |r| {
            Ok(TagNode {
                id: r.get(0)?,
                name: r.get(1)?,
                parent_id: r.get(2)?,
                full_path: r.get(3)?,
                media_count: 0,
                children: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut children_map: HashMap<Option<i64>, Vec<TagNode>> = HashMap::new();
    for mut node in flat {
        let ids = get_descendant_tag_ids(conn, node.id)?;
        let ph = vec!["?"; ids.len()].join(",");
        let vals: Vec<rusqlite::types::Value> =
            ids.into_iter().map(rusqlite::types::Value::Integer).collect();
        let sql = format!(
            "SELECT COUNT(DISTINCT mt.media_id)
             FROM media_tags mt
             JOIN media m ON mt.media_id = m.id
             WHERE mt.tag_id IN ({}) AND m.is_live_companion = 0",
            ph
        );
        node.media_count = conn.query_row(&sql, rusqlite::params_from_iter(vals.iter()), |r| r.get(0))?;
        children_map.entry(node.parent_id).or_default().push(node);
    }

    fn attach(parent: Option<i64>, map: &mut HashMap<Option<i64>, Vec<TagNode>>) -> Vec<TagNode> {
        let mut list = map.remove(&parent).unwrap_or_default();
        for node in &mut list {
            node.children = attach(Some(node.id), map);
        }
        list
    }

    Ok(attach(None, &mut children_map))
}

fn build_people_list(conn: &Connection) -> Result<Vec<PersonItem>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, p.cover_face_id,
                (SELECT COUNT(DISTINCT fr.media_id) FROM face_regions fr WHERE fr.person_id = p.id AND fr.status = 'confirmed') as media_count
         FROM people p
         ORDER BY media_count DESC, p.name ASC",
    )?;
    let rows: Vec<(i64, String, Option<i64>, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;

    let mut out = Vec::with_capacity(rows.len());
    for (id, name, cover_face_id, media_count) in rows {
        let face = conn
            .query_row(
                "SELECT fr.id, fr.media_id, fr.x, fr.y, fr.w, fr.h, m.thumb_file
                 FROM face_regions fr
                 JOIN media m ON fr.media_id = m.id
                 WHERE fr.person_id = ?1 AND fr.status = 'confirmed'
                 ORDER BY CASE WHEN fr.id = ?2 THEN 0 ELSE 1 END, fr.id ASC
                 LIMIT 1",
                params![id, cover_face_id.unwrap_or(-1)],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        FaceBox {
                            x: r.get(2)?,
                            y: r.get(3)?,
                            w: r.get(4)?,
                            h: r.get(5)?,
                        },
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?;

        out.push(PersonItem {
            id,
            name,
            cover_face_id: face.as_ref().map(|f| f.0),
            cover_media_id: face.as_ref().map(|f| f.1),
            cover_thumb_url: face.as_ref().map(|f| FolioDb::media_thumb_256_url(&f.3)),
            cover_box: face.map(|f| f.2),
            media_count,
        });
    }
    Ok(out)
}
