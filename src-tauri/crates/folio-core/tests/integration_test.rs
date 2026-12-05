use folio_core::db::FolioDb;
use folio_core::exiftool::resolve_exiftool_path;
use folio_core::hash::fast_file_hash;
use folio_core::models::MediaFilter;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use folio_core::thumbs::{
    ensure_full_preview_2560, ensure_h264_preview, ensure_motion_photo_mp4, resolve_ffmpeg_path,
    run_thumbnail_pool,
};
use std::fs;
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("folio_it_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn copy_fixture(name: &str, dest: &Path) {
    let src = fixtures_dir().join(name);
    let meta = fs::metadata(&src).unwrap_or_else(|e| {
        panic!("Missing committed test fixture {}: {}", src.display(), e)
    });
    assert!(
        meta.len() > 0,
        "Committed test fixture {} must be non-empty",
        src.display()
    );
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(&src, dest).unwrap();
}

#[test]
fn end_to_end_readonly_exiftool_offline_missing_and_move_relink() {
    let base = temp_dir("e2e");
    let media_root = base.join("drive_photos");
    let sub_a = media_root.join("2025").join("Italy");
    fs::create_dir_all(&sub_a).unwrap();

    // Copy committed real fixtures (zero external generator dependencies!)
    let jpg_path = sub_a.join("portrait_tagged.jpg");
    let jpg2_path = sub_a.join("florence_morning.jpg");
    copy_fixture("portrait_tagged.jpg", &jpg_path);
    copy_fixture("IMG_1001.JPG", &jpg2_path);

    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let has_exiftool = resolve_exiftool_path(exiftool_env.as_deref()).is_some();

    let mtime_before = fs::metadata(&jpg_path).unwrap().modified().unwrap();
    let (hash_before, size_before) = fast_file_hash(&jpg_path).unwrap();

    let db = FolioDb::new(base.join("data"), exiftool_env, None).unwrap();

    // Library starts completely empty
    let empty_boot = db.bootstrap().unwrap();
    assert_eq!(empty_boot.stats.total_media, 0);
    assert!(empty_boot.roots.is_empty());

    let root = db
        .add_watched_root(media_root.to_str().unwrap(), Some("External SSD"))
        .unwrap();
    assert!(!root.is_offline);

    // 1. Non-blocking scan (thumbnails deferred to background pool)
    let res1 = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res1.added, 2);
    assert_eq!(res1.unchanged, 0);

    // Verify strictly read-only: original file untouched
    let mtime_after = fs::metadata(&jpg_path).unwrap().modified().unwrap();
    let (hash_after, size_after) = fast_file_hash(&jpg_path).unwrap();
    assert_eq!(mtime_before, mtime_after);
    assert_eq!(hash_before, hash_after);
    assert_eq!(size_before, size_after);

    // 2. Run background thumbnail worker pool -> generates BOTH 256px and 1024px caches inside data_dir/cache
    let pool_res = run_thumbnail_pool(&db, |_| {}).unwrap();
    assert_eq!(pool_res.total, 2);
    assert_eq!(pool_res.succeeded, 2);

    // Verify SQLite LIMIT/OFFSET paging returns accurate total + slice
    let mut page_filter = MediaFilter::default();
    page_filter.limit = Some(1);
    page_filter.offset = Some(0);
    let p0 = db.query_media(&page_filter, false).unwrap();
    assert_eq!(p0.total, 2);
    assert_eq!(p0.items.len(), 1);
    assert_eq!(p0.offset, 0);
    page_filter.offset = Some(1);
    let p1 = db.query_media(&page_filter, false).unwrap();
    assert_eq!(p1.total, 2);
    assert_eq!(p1.items.len(), 1);
    assert_ne!(p0.items[0].id, p1.items[0].id);

    let q_all = db.query_media(&MediaFilter::default(), false).unwrap();
    let rome = q_all
        .items
        .iter()
        .find(|i| i.filename == "portrait_tagged.jpg")
        .unwrap();
    assert!(rome.thumb_ready);
    assert!(rome.thumb_url.contains("thumb256"));
    assert!(rome.preview_url.contains("thumb1024"));

    if has_exiftool {
        assert_eq!(rome.rating, 5);
        assert_eq!(rome.taken_tz_offset.as_deref(), Some("+02:00"));
        assert_eq!(rome.taken_at_utc.as_deref(), Some("2025-05-10T12:30:00Z"));
        let tag_paths: Vec<&str> = rome.tags.iter().map(|t| t.full_path.as_str()).collect();
        assert!(tag_paths.contains(&"Travel > Italy > Rome"));
        assert!(tag_paths.contains(&"Family > Summer"));
        assert_eq!(rome.faces.len(), 2, "Should import both MWG-RS and MS-Photo faces");
        let face_names: Vec<&str> = rome
            .faces
            .iter()
            .filter_map(|f| f.person_name.as_deref())
            .collect();
        assert!(face_names.contains(&"Elena"));
        assert!(face_names.contains(&"Marco"));
    }

    let (user_tag_id, _) = db.create_tag("Favorites", None).unwrap();
    db.add_tag_to_media(&[rome.id], user_tag_id).unwrap();

    // 3. Delete one file while drive is ONLINE -> marked MISSING (is_missing=1, is_offline=0), NOT auto-deleted!
    fs::remove_file(&jpg2_path).unwrap();
    let res_missing = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res_missing.missing, 1);
    assert_eq!(res_missing.offline, 0);
    assert_eq!(res_missing.deleted, 0);

    let boot_missing = db.bootstrap().unwrap();
    assert_eq!(boot_missing.stats.missing_count, 1);
    assert_eq!(boot_missing.stats.offline_count, 0);

    let mut mf = MediaFilter::default();
    mf.missing_only = true;
    let missing_q = db.query_media(&mf, true).unwrap();
    assert_eq!(missing_q.total, 1);
    assert_eq!(missing_q.items[0].filename, "florence_morning.jpg");
    assert!(missing_q.items[0].is_missing);
    assert!(!missing_q.items[0].is_offline);

    // Explicit user action: forget missing files -> deletes ONLY missing file
    let forgotten = db.forget_missing_media(None).unwrap();
    assert_eq!(forgotten, 1);
    assert_eq!(db.bootstrap().unwrap().stats.total_media, 1);

    // 4. Simulate offline drive (disconnect root)
    let disconnected_path = base.join("drive_photos_disconnected");
    fs::rename(&media_root, &disconnected_path).unwrap();
    let res_offline = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res_offline.offline, 1);
    assert_eq!(res_offline.missing, 0);
    assert_eq!(db.bootstrap().unwrap().stats.offline_count, 1);
    assert_eq!(db.bootstrap().unwrap().stats.missing_count, 0);

    // forget_missing_media MUST NOT remove offline drive records!
    assert_eq!(db.forget_missing_media(None).unwrap(), 0);
    assert_eq!(db.bootstrap().unwrap().stats.total_media, 1);

    // Still taggable while offline
    let (offline_tag_id, _) = db.create_tag("TaggedOffline", None).unwrap();
    db.add_tag_to_media(&[rome.id], offline_tag_id).unwrap();

    // 5. Reconnect drive, MOVE + RENAME file -> re-linked by xxHash3!
    fs::rename(&disconnected_path, &media_root).unwrap();
    let sub_b = media_root.join("2025").join("MovedFolder");
    fs::create_dir_all(&sub_b).unwrap();
    let moved_path = sub_b.join("rome_renamed.jpg");
    fs::rename(&jpg_path, &moved_path).unwrap();

    let res_move = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res_move.moved, 1);
    assert_eq!(res_move.added, 0);
    let moved_item = db.get_media_by_id(rome.id).unwrap().unwrap();
    assert_eq!(moved_item.filename, "rome_renamed.jpg");
    assert!(!moved_item.is_offline);
    assert!(!moved_item.is_missing);
    let moved_tags: Vec<&str> = moved_item.tags.iter().map(|t| t.full_path.as_str()).collect();
    assert!(moved_tags.contains(&"Favorites"));
    assert!(moved_tags.contains(&"TaggedOffline"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn step3_face_blobs_rejection_persistence_clusters_and_provenance() {
    use folio_core::faces::{
        blob_to_embedding, embedding_to_blob, get_face_model_status, rematch_and_cluster_faces,
        run_face_pipeline, DEFAULT_MATCH_THRESHOLD, EMBEDDING_BLOB_BYTES, EMBEDDING_DIM,
        FACE_MODEL_VERSION,
    };
    use folio_core::models::{FaceClusterActionPayload, FaceDecisionPayload, GpsAssignPayload};
    use rusqlite::params;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let base = temp_dir("step3_faces");
    let media_root = base.join("photos");
    fs::create_dir_all(&media_root).unwrap();
    copy_fixture("portrait_tagged.jpg", &media_root.join("portrait_tagged.jpg"));
    copy_fixture("IMG_1001.JPG", &media_root.join("IMG_1001.JPG"));

    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let has_exiftool = resolve_exiftool_path(exiftool_env.as_deref()).is_some();
    let db = FolioDb::new(base.join("data"), exiftool_env, None).unwrap();
    db.add_watched_root(media_root.to_str().unwrap(), Some("Faces Test"))
        .unwrap();

    scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    run_thumbnail_pool(&db, |_| {}).unwrap();

    let q = db.query_media(&MediaFilter::default(), false).unwrap();
    let portrait = q
        .items
        .iter()
        .find(|m| m.filename == "portrait_tagged.jpg")
        .unwrap();
    let other = q
        .items
        .iter()
        .find(|m| m.filename == "IMG_1001.JPG")
        .unwrap();

    // 1. Verify Step 5 provenance tracking (file vs folio + updated_at)
    if has_exiftool {
        let conn = db.connect().unwrap();
        let (rating_src, gps_src): (String, String) = conn
            .query_row(
                "SELECT rating_source, gps_source FROM media WHERE id = ?1",
                params![portrait.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(rating_src, "file");
        assert_eq!(gps_src, "file");
    }

    db.set_media_rating(&[portrait.id], 4).unwrap();
    db.assign_media_gps(&GpsAssignPayload {
        media_ids: vec![other.id],
        lat: Some(48.8566),
        lon: Some(2.3522),
        location_name: Some("Paris, France".to_string()),
        copy_from_media_id: None,
        clear: None,
    })
    .unwrap();
    let (folio_tag_id, _) = db.create_tag("FolioCurated", None).unwrap();
    db.add_tag_to_media(&[other.id], folio_tag_id).unwrap();

    {
        let conn = db.connect().unwrap();
        let (r_src, r_upd): (String, Option<String>) = conn
            .query_row(
                "SELECT rating_source, rating_updated_at FROM media WHERE id = ?1",
                params![portrait.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(r_src, "folio");
        assert!(r_upd.is_some());

        let (g_src, g_upd): (String, Option<String>) = conn
            .query_row(
                "SELECT gps_source, gps_updated_at FROM media WHERE id = ?1",
                params![other.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(g_src, "folio");
        assert!(g_upd.is_some());

        let (t_src, t_upd): (String, Option<String>) = conn
            .query_row(
                "SELECT source, updated_at FROM media_tags WHERE media_id = ?1 AND tag_id = ?2",
                params![other.id, folio_tag_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(t_src, "folio");
        assert!(t_upd.is_some());
    }

    // 2. Helper to build normalized 128-dim unit vectors
    fn make_unit_vec(weights: &[(usize, f32)]) -> Vec<f32> {
        let mut v = vec![0.0f32; EMBEDDING_DIM];
        for &(idx, val) in weights {
            v[idx] = val;
        }
        let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        for x in &mut v {
            *x /= norm;
        }
        v
    }

    let emb_alice = make_unit_vec(&[(0, 1.0)]);
    let emb_bob = make_unit_vec(&[(1, 1.0)]);
    // Candidate 1: closer to Alice (cos ~0.83) than Bob (cos ~0.55)
    let emb_cand_ab = make_unit_vec(&[(0, 0.83), (1, 0.55)]);
    // Unknown cluster pair: both close to axis 2 (orthogonal to Alice & Bob)
    let emb_unk1 = make_unit_vec(&[(2, 0.99), (3, 0.14)]);
    let emb_unk2 = make_unit_vec(&[(2, 0.98), (3, -0.19)]);

    let blob_alice = embedding_to_blob(&emb_alice);
    assert_eq!(blob_alice.len(), EMBEDDING_BLOB_BYTES);
    assert_eq!(blob_to_embedding(&blob_alice).unwrap().len(), EMBEDDING_DIM);

    // Seed confirmed examples + detected candidates in SQLite
    let (alice_id, bob_id, cand_face_id, unk1_id, unk2_id) = {
        let conn = db.connect().unwrap();
        conn.execute("INSERT INTO people (name) VALUES ('Alice')", [])
            .unwrap();
        let alice_id = conn.last_insert_rowid();
        conn.execute("INSERT INTO people (name) VALUES ('Bob')", [])
            .unwrap();
        let bob_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
             VALUES (?1, ?2, 0.1, 0.1, 0.2, 0.2, 'confirmed', 1.0, 0.99, 'xmp_mwg', ?3, datetime('now'))",
            params![portrait.id, alice_id, blob_alice],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
             VALUES (?1, ?2, 0.5, 0.1, 0.2, 0.2, 'confirmed', 1.0, 0.99, 'ms_photo', ?3, datetime('now'))",
            params![portrait.id, bob_id, embedding_to_blob(&emb_bob)],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
             VALUES (?1, NULL, 0.1, 0.5, 0.2, 0.2, 'unassigned', 0.0, 0.95, 'local_onnx', ?2, datetime('now'))",
            params![other.id, embedding_to_blob(&emb_cand_ab)],
        )
        .unwrap();
        let cand_face_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
             VALUES (?1, NULL, 0.4, 0.5, 0.2, 0.2, 'unassigned', 0.0, 0.94, 'local_onnx', ?2, datetime('now'))",
            params![other.id, embedding_to_blob(&emb_unk1)],
        )
        .unwrap();
        let unk1_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
             VALUES (?1, NULL, 0.7, 0.5, 0.2, 0.2, 'unassigned', 0.0, 0.92, 'local_onnx', ?2, datetime('now'))",
            params![portrait.id, embedding_to_blob(&emb_unk2)],
        )
        .unwrap();
        let unk2_id = conn.last_insert_rowid();

        (alice_id, bob_id, cand_face_id, unk1_id, unk2_id)
    };

    // 3. Run rematch & clustering
    let (sugg1, clust1) = rematch_and_cluster_faces(&db, DEFAULT_MATCH_THRESHOLD).unwrap();
    assert_eq!(sugg1, 1);
    assert_eq!(clust1, 1);

    // Candidate 1 should be suggested as Alice (cos ~0.83)
    {
        let conn = db.connect().unwrap();
        let (pid, status): (Option<i64>, String) = conn
            .query_row(
                "SELECT suggested_person_id, status FROM face_regions WHERE id = ?1",
                params![cand_face_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(pid, Some(alice_id));
        assert_eq!(status, "suggested");

        // Verify embedding_blob is stored as real SQLite BLOB of 512 bytes (not TEXT/JSON)
        let (blob_type, blob_len): (String, i64) = conn
            .query_row(
                "SELECT typeof(embedding_blob), length(embedding_blob) FROM face_regions WHERE id = ?1",
                params![cand_face_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(blob_type, "blob");
        assert_eq!(blob_len as usize, EMBEDDING_BLOB_BYTES);
    }

    // 4. Reject Alice on candidate 1 -> persisted in face_rejections, NEVER re-suggested, falls back to Bob!
    db.submit_face_decision(
        cand_face_id,
        &FaceDecisionPayload {
            action: "reject".to_string(),
            person_id: None,
            new_person_name: None,
        },
        DEFAULT_MATCH_THRESHOLD,
    )
    .unwrap();

    // Run rematch again explicitly to verify rejection persists
    rematch_and_cluster_faces(&db, DEFAULT_MATCH_THRESHOLD).unwrap();
    {
        let conn = db.connect().unwrap();
        let rej_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM face_rejections WHERE face_id = ?1 AND person_id = ?2",
                params![cand_face_id, alice_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rej_count, 1, "Rejection must be persisted in face_rejections");

        let (pid, status): (Option<i64>, String) = conn
            .query_row(
                "SELECT suggested_person_id, status FROM face_regions WHERE id = ?1",
                params![cand_face_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(pid, Some(bob_id), "Should suggest next-best non-rejected person (Bob)");
        assert_eq!(status, "suggested");
    }

    // 5. Unknown faces #1 and #2 should be grouped into a single unknown cluster -> name cluster at once
    let clusters = db.get_unknown_face_clusters().unwrap();
    assert_eq!(clusters.len(), 1);
    assert_eq!(clusters[0].face_count, 2);
    let cluster_id = clusters[0].cluster_id;
    let cluster_face_ids: Vec<i64> = clusters[0].faces.iter().map(|f| f.id).collect();
    assert!(cluster_face_ids.contains(&unk1_id));
    assert!(cluster_face_ids.contains(&unk2_id));

    let updated_count = db
        .name_face_cluster(
            &FaceClusterActionPayload {
                cluster_id,
                person_id: None,
                new_person_name: Some("Carol".to_string()),
            },
            DEFAULT_MATCH_THRESHOLD,
        )
        .unwrap();
    assert_eq!(updated_count, 2);
    assert!(db.get_unknown_face_clusters().unwrap().is_empty());

    let boot_after = db.bootstrap().unwrap();
    let carol = boot_after.people.iter().find(|p| p.name == "Carol").unwrap();
    assert_eq!(carol.media_count, 2);

    // 6. If ONNX models are available locally via FOLIO_MODELS_DIR (CI & local), run real YuNet+SFace pipeline
    if get_face_model_status(&db.models_dir).ready {
        let pause = Arc::new(AtomicBool::new(false));
        let p1 = run_face_pipeline(&db, pause.clone(), DEFAULT_MATCH_THRESHOLD, |_| {}).unwrap();
        assert_eq!(p1.total, 2, "Both photos should be scanned by YuNet+SFace");
        assert_eq!(p1.scanned, 2);

        // Verify faces_scanned_model is set on both photos
        {
            let conn = db.connect().unwrap();
            let scanned_cnt: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM media WHERE faces_scanned_model = ?1",
                    params![FACE_MODEL_VERSION],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(scanned_cnt, 2);
        }

        // Rescanning must skip already-scanned photos!
        let p2 = run_face_pipeline(&db, pause, DEFAULT_MATCH_THRESHOLD, |_| {}).unwrap();
        assert_eq!(p2.total, 0, "Already-scanned photos must never be re-scanned");
    }

    let _ = fs::remove_dir_all(&base);
}


#[test]
fn phone_formats_live_photo_motion_photo_hevc_and_png_screenshot() {
    let base = temp_dir("phone");
    let media_root = base.join("phone_import");
    fs::create_dir_all(&media_root).unwrap();

    // Copy all 6 committed phone-format fixtures (identical across macOS, Windows, Linux!)
    for name in [
        "IMG_1001.JPG",
        "IMG_1001.MOV",
        "20250515_191000_Motion.jpg",
        "IMG_2002_portrait.MOV",
        "Screenshot_20250615-143022.png",
        "IMG_3003.HEIC",
    ] {
        copy_fixture(name, &media_root.join(name));
    }

    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let ffmpeg_env = std::env::var("FOLIO_FFMPEG_PATH").ok().map(PathBuf::from);
    let has_exiftool = resolve_exiftool_path(exiftool_env.as_deref()).is_some();
    let resolved_ffmpeg = resolve_ffmpeg_path(ffmpeg_env.as_deref());
    let has_ffmpeg = resolved_ffmpeg.is_some();

    let db = FolioDb::new(base.join("data"), exiftool_env, ffmpeg_env).unwrap();
    db.add_watched_root(media_root.to_str().unwrap(), Some("Phone Backup"))
        .unwrap();

    let res = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res.added, 6, "All 6 physical phone fixtures should be scanned");
    assert_eq!(
        res.live_photos_paired, 1,
        "IMG_1001.JPG + IMG_1001.MOV must pair as 1 Live Photo"
    );
    assert_eq!(
        res.motion_photos_detected, 1,
        "Samsung Motion Photo trailer must be detected"
    );

    // 5 visible items (Live Photo companion MOV merged into still)
    let boot = db.bootstrap().unwrap();
    assert_eq!(boot.stats.total_media, 5);
    assert_eq!(boot.stats.live_photos_count, 1);
    assert_eq!(boot.stats.motion_photos_count, 1);

    // Run background thumbnail pool
    let pool = run_thumbnail_pool(&db, |_| {}).unwrap();
    assert_eq!(pool.total, 5);
    // At minimum JPG (Live), JPG (Motion), PNG must always succeed via pure Rust image crate!
    assert!(
        pool.succeeded >= 3,
        "At least JPG/PNG thumbnails must succeed even without external tools; got {}",
        pool.succeeded
    );

    let q = db.query_media(&MediaFilter::default(), false).unwrap();
    assert_eq!(q.total, 5);

    // 1. Live Photo
    let live = q.items.iter().find(|i| i.filename == "IMG_1001.JPG").unwrap();
    assert!(live.is_live_photo);
    assert!(live.motion_url.is_some());
    assert!(live.thumb_ready);

    // 2. Samsung Motion Photo + read-only MP4 trailer extraction into cache
    let motion = q
        .items
        .iter()
        .find(|i| i.filename == "20250515_191000_Motion.jpg")
        .unwrap();
    assert!(motion.is_motion_photo);
    assert_eq!(motion.taken_at, "2025-05-15T19:10:00");
    assert!(motion.thumb_ready);
    let render_info = db.get_media_render_info(motion.id).unwrap().unwrap();
    let extracted_mp4 = ensure_motion_photo_mp4(
        &render_info.source_file,
        render_info.motion_photo_offset.unwrap(),
        &db.motion_cache_dir,
        &render_info.content_hash,
    )
    .expect("Samsung Motion Photo MP4 trailer must extract cleanly to cache");
    assert!(fs::metadata(&extracted_mp4).unwrap().len() > 200);

    // 3. Portrait HEVC MOV (QuickTime Rotation=90 + TZ + ISO 6709 GPS)
    let mov = q
        .items
        .iter()
        .find(|i| i.filename == "IMG_2002_portrait.MOV")
        .unwrap();
    assert_eq!(mov.format, "MOV");
    if has_exiftool {
        assert_eq!(mov.video_rotation, 90);
        assert_eq!(mov.width, 96);
        assert_eq!(mov.height, 160);
        assert_eq!(mov.taken_tz_offset.as_deref(), Some("-07:00"));
        assert!((mov.lat.unwrap() - 37.7749).abs() < 1e-3);
        assert!((mov.lon.unwrap() - (-122.4194)).abs() < 1e-3);
    }
    if has_ffmpeg {
        assert!(mov.thumb_ready, "MOV thumbnail should succeed when FFmpeg is present");
        let mov_thumb =
            image::open(db.thumb_256_dir.join(format!("{}.jpg", mov.content_hash))).unwrap();
        assert!(
            mov_thumb.height() > mov_thumb.width(),
            "Portrait rotated MOV thumbnail must be upright, got {}x{}",
            mov_thumb.width(),
            mov_thumb.height()
        );
        let h264 = ensure_h264_preview(
            &media_root.join("IMG_2002_portrait.MOV"),
            &db.video_cache_dir,
            &mov.content_hash,
            false,
            resolved_ffmpeg.as_deref(),
        )
        .expect("H.264 fallback preview should transcode cleanly when FFmpeg is present");
        assert!(fs::metadata(&h264).unwrap().len() > 200);
    }

    // 4. Real HEIC still (EXIF Orientation=6, +02:00 TZ, GPS)
    let heic = q.items.iter().find(|i| i.filename == "IMG_3003.HEIC").unwrap();
    assert_eq!(heic.format, "HEIC");
    if has_exiftool {
        assert_eq!(heic.taken_tz_offset.as_deref(), Some("+02:00"));
        assert_eq!(heic.orientation, 6);
        assert!((heic.lat.unwrap() - 41.9028).abs() < 1e-3);
        assert!((heic.lon.unwrap() - 12.4964).abs() < 1e-3);
    }
    // On macOS (sips), Windows CI (WIC or bundled LGPL FFmpeg 7+), and Linux with libheif/convert,
    // verify real HEIC decoding produces upright portrait 256px, 1024px, and 2560px JPEGs!
    if heic.thumb_ready {
        let full_prev = ensure_full_preview_2560(
            &media_root.join("IMG_3003.HEIC"),
            &db.preview_2560_dir,
            &heic.content_hash,
            heic.orientation,
            heic.is_hdr,
            resolved_ffmpeg.as_deref(),
        )
        .expect("HEIC 2560px JPEG preview must be generated when HEIC decoder is present");
        let full_img = image::open(&full_prev).unwrap();
        if has_exiftool {
            assert!(
                full_img.height() > full_img.width(),
                "Orientation=6 HEIC 2560px preview must be portrait upright, got {}x{}",
                full_img.width(),
                full_img.height()
            );
        }
    }

    // 5. PNG screenshot filename date fallback
    let png = q
        .items
        .iter()
        .find(|i| i.filename == "Screenshot_20250615-143022.png")
        .unwrap();
    assert_eq!(png.format, "PNG");
    assert_eq!(png.taken_at, "2025-06-15T14:30:22");
    assert!(png.thumb_ready);

    let _ = fs::remove_dir_all(&base);
}
