use crate::db::{ensure_folder_hierarchy, ensure_person, ensure_tag_hierarchy, DbError, FolioDb};
use crate::exiftool::{resolve_exiftool_path, ExifToolWorker, ImportedMetadata};
use crate::hash::fast_file_hash;
use crate::models::{RescanResult, ScanProgress};
use crate::thumbs::ensure_thumbnail;
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use rusqlite::{params, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};
use walkdir::WalkDir;

const EXIFTOOL_BATCH_SIZE: usize = 120;

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub generate_thumbnails: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            generate_thumbnails: true,
        }
    }
}

struct DiscoveredFile {
    abs_path: PathBuf,
    abs_str: String,
    rel_path: String,
    rel_dir: String,
    filename: String,
    format: &'static str,
    media_type: &'static str,
    file_size: i64,
    mtime_ms: i64,
}

struct ExistingRow {
    id: i64,
    file_size: i64,
    mtime_ms: i64,
    is_offline: bool,
}

fn classify_extension(path: &Path) -> Option<(&'static str, &'static str)> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Some(("JPG", "photo")),
        "heic" => Some(("HEIC", "photo")),
        "mp4" => Some(("MP4", "video")),
        _ => None,
    }
}

fn mtime_to_iso(mtime_ms: i64) -> String {
    let secs = mtime_ms / 1000;
    DateTime::<Utc>::from_timestamp(secs, 0)
        .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S").to_string())
        .unwrap_or_else(|| "1970-01-01T00:00:00".to_string())
}

/// Incremental, strictly read-only scanner with offline-drive retention (home-gallery pattern),
/// fast xxHash3 move re-linking, and persistent ExifTool batch metadata import.
pub fn scan_watched_roots<F>(
    db: &FolioDb,
    target_root_id: Option<i64>,
    opts: &ScanOptions,
    mut on_progress: F,
) -> Result<RescanResult, DbError>
where
    F: FnMut(ScanProgress),
{
    let t0 = Instant::now();
    let started_at = Utc::now().to_rfc3339();

    let roots: Vec<(i64, String, String)> = {
        let conn = db.connect()?;
        if let Some(rid) = target_root_id {
            let mut stmt = conn.prepare("SELECT id, path, label FROM watched_roots WHERE id = ?1")?;
            let rows = stmt
                .query_map(params![rid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        } else {
            let mut stmt = conn.prepare("SELECT id, path, label FROM watched_roots ORDER BY id ASC")?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        }
    };

    let mut total_added = 0usize;
    let mut total_updated = 0usize;
    let mut total_moved = 0usize;
    let mut total_offline = 0usize;
    let mut total_unchanged = 0usize;
    let mut total_imported_tags = 0usize;
    let mut total_imported_ratings = 0usize;
    let mut total_imported_faces = 0usize;

    // Spawn persistent ExifTool worker lazily only if there are new/changed files
    let exiftool_bin = resolve_exiftool_path(db.exiftool_override.as_deref());
    let mut exif_worker: Option<ExifToolWorker> = None;

    for (root_id, root_path_str, root_label) in roots {
        let root_path = PathBuf::from(&root_path_str);

        // 1. Offline drive check (home-gallery pattern): unreachable drive -> mark offline, NEVER delete!
        if fs::read_dir(&root_path).is_err() {
            let conn = db.connect()?;
            conn.execute("UPDATE watched_roots SET is_offline = 1 WHERE id = ?1", params![root_id])?;
            let marked = conn.execute(
                "UPDATE media SET is_offline = 1, updated_at = datetime('now')
                 WHERE folder_id IN (SELECT id FROM folders WHERE root_id = ?1)",
                params![root_id],
            )?;
            total_offline += marked;
            on_progress(ScanProgress {
                root_id,
                root_label: root_label.clone(),
                phase: "offline".to_string(),
                scanned: 0,
                total: 0,
                added: total_added,
                moved: total_moved,
                unchanged: total_unchanged,
                offline: total_offline,
                current_file: format!("Drive offline: {}", root_path_str),
                done: true,
            });
            continue;
        }

        // Root is reachable: mark online
        {
            let conn = db.connect()?;
            conn.execute("UPDATE watched_roots SET is_offline = 0 WHERE id = ?1", params![root_id])?;
        }

        // 2. Discover candidate media files on disk (strictly read-only walk)
        on_progress(ScanProgress {
            root_id,
            root_label: root_label.clone(),
            phase: "discovering".to_string(),
            scanned: 0,
            total: 0,
            added: total_added,
            moved: total_moved,
            unchanged: total_unchanged,
            offline: total_offline,
            current_file: root_path_str.clone(),
            done: false,
        });

        let mut discovered: Vec<DiscoveredFile> = Vec::new();
        for entry in WalkDir::new(&root_path).follow_links(false).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            if p.file_name().and_then(|n| n.to_str()).map(|s| s.starts_with('.')).unwrap_or(false) {
                continue;
            }
            let Some((format, media_type)) = classify_extension(p) else {
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let rel = p.strip_prefix(&root_path).unwrap_or(p);
            let rel_path = rel.to_string_lossy().replace('\\', "/");
            let rel_dir = rel
                .parent()
                .map(|d| d.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let filename = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| rel_path.clone());

            discovered.push(DiscoveredFile {
                abs_path: p.to_path_buf(),
                abs_str: p.to_string_lossy().to_string(),
                rel_path,
                rel_dir,
                filename,
                format,
                media_type,
                file_size: meta.len() as i64,
                mtime_ms,
            });
        }

        let total_files = discovered.len();

        // 3. Load existing indexed entries for incremental comparison & global hash map for move re-linking
        let (existing_by_source, all_ids_by_hash): (HashMap<String, ExistingRow>, HashMap<String, i64>) = {
            let conn = db.connect()?;
            let mut by_src = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT m.id, m.source_file, m.file_size, m.mtime_ms, m.is_offline
                     FROM media m
                     JOIN folders f ON m.folder_id = f.id
                     WHERE f.root_id = ?1",
                )?;
                let rows = stmt.query_map(params![root_id], |r| {
                    Ok((
                        r.get::<_, String>(1)?,
                        ExistingRow {
                            id: r.get(0)?,
                            file_size: r.get(2)?,
                            mtime_ms: r.get(3)?,
                            is_offline: r.get::<_, i64>(4)? != 0,
                        },
                    ))
                })?;
                for row in rows {
                    let (src, er) = row?;
                    by_src.insert(src, er);
                }
            }

            let mut by_hash = HashMap::new();
            {
                let mut stmt = conn.prepare("SELECT id, content_hash FROM media")?;
                let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (id, h) = row?;
                    by_hash.insert(h, id);
                }
            }
            (by_src, by_hash)
        };

        let mut seen_media_ids: HashSet<i64> = HashSet::with_capacity(total_files);
        let mut needs_hash: Vec<DiscoveredFile> = Vec::new();
        let mut restored_online_ids: Vec<i64> = Vec::new();

        for file in discovered {
            if let Some(ex) = existing_by_source.get(&file.abs_str) {
                if ex.file_size == file.file_size && ex.mtime_ms == file.mtime_ms {
                    seen_media_ids.insert(ex.id);
                    if ex.is_offline {
                        restored_online_ids.push(ex.id);
                    }
                    total_unchanged += 1;
                    continue;
                }
            }
            needs_hash.push(file);
        }

        // Bring back any unchanged files that were previously marked offline (drive reconnected!)
        if !restored_online_ids.is_empty() {
            let mut conn = db.connect()?;
            let tx = conn.transaction()?;
            {
                let mut upd = tx.prepare("UPDATE media SET is_offline = 0 WHERE id = ?1")?;
                for id in restored_online_ids {
                    upd.execute(params![id])?;
                }
            }
            tx.commit()?;
        }

        // 4. Hash changed/new files in parallel with rayon + xxhash-rust (strictly read-only!)
        on_progress(ScanProgress {
            root_id,
            root_label: root_label.clone(),
            phase: "hashing".to_string(),
            scanned: total_unchanged,
            total: total_files,
            added: total_added,
            moved: total_moved,
            unchanged: total_unchanged,
            offline: total_offline,
            current_file: format!("Hashing {} new/changed files...", needs_hash.len()),
            done: false,
        });

        let hashed: Vec<(DiscoveredFile, String)> = needs_hash
            .into_par_iter()
            .filter_map(|f| {
                let (h, _) = fast_file_hash(&f.abs_path).ok()?;
                Some((f, h))
            })
            .collect();

        // Separate moved/re-linked files (hash already in DB) vs genuinely new files
        let mut to_import: Vec<(DiscoveredFile, String)> = Vec::new();
        let mut moved_batch: Vec<(i64, DiscoveredFile)> = Vec::new();
        let mut hash_map = all_ids_by_hash;

        for (file, hash) in hashed {
            if let Some(&existing_id) = hash_map.get(&hash) {
                seen_media_ids.insert(existing_id);
                moved_batch.push((existing_id, file));
            } else {
                // Track hash so duplicate copies inside the same scan don't collide UNIQUE(content_hash)
                hash_map.insert(hash.clone(), -1);
                to_import.push((file, hash));
            }
        }

        // Apply moved / renamed re-links preserving all metadata, tags, ratings, GPS, and faces!
        if !moved_batch.is_empty() {
            let mut conn = db.connect()?;
            let tx = conn.transaction()?;
            for (existing_id, file) in moved_batch {
                let folder_id = ensure_folder_hierarchy(&tx, root_id, &root_label, &file.rel_dir)?;
                tx.execute(
                    "UPDATE media
                     SET folder_id = ?1, rel_path = ?2, filename = ?3, source_file = ?4,
                         file_size = ?5, mtime_ms = ?6, is_offline = 0, is_missing = 0, updated_at = datetime('now')
                     WHERE id = ?7",
                    params![
                        folder_id,
                        file.rel_path,
                        file.filename,
                        file.abs_str,
                        file.file_size,
                        file.mtime_ms,
                        existing_id
                    ],
                )?;
                total_moved += 1;
            }
            tx.commit()?;
        }

        // 5. Batch-import genuinely new files via persistent ExifTool (-stay_open -json -G -n -struct)
        if !to_import.is_empty() {
            if exif_worker.is_none() {
                if let Some(ref bin) = exiftool_bin {
                    exif_worker = ExifToolWorker::spawn(bin).ok();
                }
            }

            let mut processed_new = 0usize;
            for chunk in to_import.chunks(EXIFTOOL_BATCH_SIZE) {
                let batch_paths: Vec<PathBuf> = chunk.iter().map(|(f, _)| f.abs_path.clone()).collect();
                let mut meta_by_source: HashMap<String, ImportedMetadata> = HashMap::new();

                if let Some(ref mut worker) = exif_worker {
                    if let Ok(records) = worker.read_batch(&batch_paths) {
                        for rec in records {
                            meta_by_source.insert(rec.source_file.clone(), rec);
                        }
                    }
                }

                // Generate thumbnails in parallel for this batch (if enabled)
                let thumb_files: Vec<String> = if opts.generate_thumbnails {
                    chunk
                        .par_iter()
                        .map(|(file, hash)| {
                            let orient = meta_by_source
                                .get(&file.abs_str)
                                .map(|m| m.orientation)
                                .unwrap_or(1);
                            ensure_thumbnail(
                                &file.abs_path,
                                &db.thumb_dir,
                                hash,
                                file.media_type,
                                file.format,
                                orient,
                            )
                            .unwrap_or_default()
                        })
                        .collect()
                } else {
                    vec![String::new(); chunk.len()]
                };

                // Insert entire chunk in a single atomic SQLite transaction
                let mut conn = db.connect()?;
                let tx = conn.transaction()?;
                for ((file, hash), thumb_file) in chunk.iter().zip(thumb_files.into_iter()) {
                    let meta = meta_by_source.remove(&file.abs_str).unwrap_or_default();
                    let folder_id = ensure_folder_hierarchy(&tx, root_id, &root_label, &file.rel_dir)?;
                    let taken_at = meta.taken_at.unwrap_or_else(|| mtime_to_iso(file.mtime_ms));

                    // If same source_file existed with a modified hash, update it in place
                    let existing_at_path: Option<i64> = tx
                        .query_row(
                            "SELECT id FROM media WHERE source_file = ?1",
                            params![file.abs_str],
                            |r| r.get(0),
                        )
                        .optional()?;

                    let media_id = if let Some(eid) = existing_at_path {
                        tx.execute(
                            "UPDATE media SET
                                content_hash = ?1, folder_id = ?2, rel_path = ?3, filename = ?4,
                                file_size = ?5, mtime_ms = ?6, width = ?7, height = ?8, duration_sec = ?9,
                                orientation = ?10, taken_at = ?11, camera_make = ?12, camera_model = ?13,
                                lens_model = ?14, focal_length = ?15, aperture = ?16, shutter_speed = ?17,
                                iso = ?18, lat = COALESCE(?19, lat), lon = COALESCE(?20, lon),
                                location_name = COALESCE(?21, location_name), rating = MAX(rating, ?22),
                                is_offline = 0, is_missing = 0, thumb_file = ?23, updated_at = datetime('now')
                             WHERE id = ?24",
                            params![
                                hash,
                                folder_id,
                                file.rel_path,
                                file.filename,
                                file.file_size,
                                file.mtime_ms,
                                meta.width,
                                meta.height,
                                meta.duration_sec,
                                meta.orientation,
                                taken_at,
                                meta.camera_make,
                                meta.camera_model,
                                meta.lens_model,
                                meta.focal_length,
                                meta.aperture,
                                meta.shutter_speed,
                                meta.iso,
                                meta.lat,
                                meta.lon,
                                meta.location_name,
                                meta.rating,
                                thumb_file,
                                eid
                            ],
                        )?;
                        total_updated += 1;
                        eid
                    } else {
                        tx.execute(
                            "INSERT INTO media (
                                content_hash, folder_id, rel_path, filename, format, media_type,
                                file_size, mtime_ms, width, height, duration_sec, orientation,
                                taken_at, camera_make, camera_model, lens_model, focal_length,
                                aperture, shutter_speed, iso, lat, lon, location_name, rating,
                                is_missing, is_offline, thumb_file, source_file
                             ) VALUES (
                                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                                ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24,
                                0, 0, ?25, ?26
                             )",
                            params![
                                hash,
                                folder_id,
                                file.rel_path,
                                file.filename,
                                file.format,
                                file.media_type,
                                file.file_size,
                                file.mtime_ms,
                                meta.width,
                                meta.height,
                                meta.duration_sec,
                                meta.orientation,
                                taken_at,
                                meta.camera_make,
                                meta.camera_model,
                                meta.lens_model,
                                meta.focal_length,
                                meta.aperture,
                                meta.shutter_speed,
                                meta.iso,
                                meta.lat,
                                meta.lon,
                                meta.location_name,
                                meta.rating,
                                thumb_file,
                                file.abs_str
                            ],
                        )?;
                        total_added += 1;
                        tx.last_insert_rowid()
                    };

                    seen_media_ids.insert(media_id);

                    if meta.rating > 0 {
                        total_imported_ratings += 1;
                    }

                    // Import hierarchical & flat tags
                    for tag_path in &meta.tag_paths {
                        let tag_id = ensure_tag_hierarchy(&tx, tag_path)?;
                        let inserted = tx.execute(
                            "INSERT OR IGNORE INTO media_tags (media_id, tag_id, source) VALUES (?1, ?2, 'exiftool')",
                            params![media_id, tag_id],
                        )?;
                        if inserted > 0 {
                            total_imported_tags += 1;
                        }
                    }

                    // Import MWG-RS & Microsoft Photo face regions
                    for face in &meta.faces {
                        let (person_id, status, confidence) = if let Some(ref pname) = face.name {
                            let pid = ensure_person(&tx, pname, None)?;
                            (Some(pid), "confirmed", 1.0_f64)
                        } else {
                            (None, "unassigned", 0.0_f64)
                        };
                        tx.execute(
                            "INSERT INTO face_regions (
                                media_id, person_id, suggested_person_id, status, confidence,
                                x, y, w, h, source
                             ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                            params![
                                media_id,
                                person_id,
                                status,
                                confidence,
                                face.x,
                                face.y,
                                face.w,
                                face.h,
                                face.source
                            ],
                        )?;
                        let face_id = tx.last_insert_rowid();
                        if let Some(pid) = person_id {
                            tx.execute(
                                "UPDATE people SET cover_face_id = COALESCE(cover_face_id, ?1) WHERE id = ?2",
                                params![face_id, pid],
                            )?;
                            total_imported_faces += 1;
                        }
                    }
                }
                tx.commit()?;

                processed_new += chunk.len();
                let last_name = chunk
                    .last()
                    .map(|(f, _)| f.filename.clone())
                    .unwrap_or_default();
                on_progress(ScanProgress {
                    root_id,
                    root_label: root_label.clone(),
                    phase: "indexing".to_string(),
                    scanned: (total_unchanged + total_moved + processed_new).min(total_files),
                    total: total_files,
                    added: total_added,
                    moved: total_moved,
                    unchanged: total_unchanged,
                    offline: total_offline,
                    current_file: last_name,
                    done: false,
                });
            }
        }

        // 6. Files previously in this reachable root that were not found -> mark OFFLINE (keep metadata + preview!)
        {
            let mut conn = db.connect()?;
            let tx = conn.transaction()?;
            for existing in existing_by_source.values() {
                if !seen_media_ids.contains(&existing.id) && !existing.is_offline {
                    tx.execute(
                        "UPDATE media SET is_offline = 1, is_missing = 1, updated_at = datetime('now') WHERE id = ?1",
                        params![existing.id],
                    )?;
                    total_offline += 1;
                }
            }
            let finished_at = Utc::now().to_rfc3339();
            tx.execute(
                "UPDATE watched_roots SET last_scanned_at = ?1 WHERE id = ?2",
                params![finished_at, root_id],
            )?;
            tx.execute(
                "INSERT INTO rescan_log (root_id, started_at, finished_at, added_count, moved_count, deleted_count, unchanged_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![
                    root_id,
                    started_at,
                    finished_at,
                    total_added as i64,
                    total_moved as i64,
                    total_unchanged as i64
                ],
            )?;
            tx.commit()?;
        }

        on_progress(ScanProgress {
            root_id,
            root_label: root_label.clone(),
            phase: "complete".to_string(),
            scanned: total_files,
            total: total_files,
            added: total_added,
            moved: total_moved,
            unchanged: total_unchanged,
            offline: total_offline,
            current_file: String::new(),
            done: true,
        });
    }

    Ok(RescanResult {
        added: total_added,
        updated: total_updated,
        moved: total_moved,
        offline: total_offline,
        deleted: 0,
        unchanged: total_unchanged,
        imported_tags: total_imported_tags,
        imported_ratings: total_imported_ratings,
        imported_faces: total_imported_faces,
        duration_ms: t0.elapsed().as_millis() as u64,
        scanned_at: Utc::now().to_rfc3339(),
    })
}
