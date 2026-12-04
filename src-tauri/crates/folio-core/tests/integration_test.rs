use folio_core::db::FolioDb;
use folio_core::hash::fast_file_hash;
use folio_core::models::MediaFilter;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use folio_core::thumbs::{
    ensure_full_preview_2560, ensure_h264_preview, ensure_motion_photo_mp4, resolve_ffmpeg_path,
    run_thumbnail_pool,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("folio_it_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn has_ffmpeg() -> bool {
    resolve_ffmpeg_path(None).is_some()
}

#[test]
fn end_to_end_readonly_exiftool_offline_missing_and_move_relink() {
    if !has_ffmpeg() {
        return;
    }
    let base = temp_dir("e2e");
    let media_root = base.join("drive_photos");
    let sub_a = media_root.join("2025").join("Italy");
    fs::create_dir_all(&sub_a).unwrap();

    // Create two valid JPEGs via ffmpeg
    let jpg_path = sub_a.join("rome_sunset.jpg");
    let jpg2_path = sub_a.join("florence_morning.jpg");
    for (p, color) in [(&jpg_path, "0x2a4b6c"), (&jpg2_path, "0x6c3a2a")] {
        let st = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={}:s=640x480:d=1", color),
                "-frames:v",
                "1",
                p.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(st.success());
    }

    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let has_exiftool = exiftool_env.as_ref().map(|p| p.exists()).unwrap_or(false);
    if has_exiftool {
        let et = exiftool_env.as_ref().unwrap();
        let meta_json_path = base.join("meta.json");
        let meta_json = serde_json::json!([{
            "SourceFile": jpg_path.to_str().unwrap(),
            "EXIF:DateTimeOriginal": "2025:05:14 18:42:11",
            "EXIF:OffsetTimeOriginal": "+02:00",
            "EXIF:Orientation": 6,
            "EXIF:Make": "Fujifilm",
            "EXIF:Model": "X-T5",
            "EXIF:LensModel": "XF23mmF1.4",
            "EXIF:GPSLatitude": 41.8897,
            "EXIF:GPSLatitudeRef": "N",
            "EXIF:GPSLongitude": 12.4694,
            "EXIF:GPSLongitudeRef": "E",
            "XMP:Rating": 5,
            "XMP-lr:HierarchicalSubject": ["Travel|Italy|Rome"],
            "XMP-digiKam:TagsList": ["Events/Summer"],
            "XMP-mwg-rs:RegionInfo": {
                "AppliedToDimensions": { "W": 640, "H": 480, "Unit": "pixel" },
                "RegionList": [{
                    "Name": "Clara",
                    "Type": "Face",
                    "Area": { "X": 0.5, "Y": 0.4, "W": 0.2, "H": 0.3, "Unit": "normalized" }
                }]
            },
            "XMP-MP:RegionInfoMP": {
                "Regions": [{
                    "PersonDisplayName": "David",
                    "Rectangle": "0.10, 0.20, 0.15, 0.25"
                }]
            }
        }]);
        fs::write(&meta_json_path, serde_json::to_string_pretty(&meta_json).unwrap()).unwrap();
        let st = Command::new(et)
            .args([
                "-overwrite_original",
                "-q",
                "-n",
                &format!("-json={}", meta_json_path.to_str().unwrap()),
                jpg_path.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(st.success(), "ExifTool failed writing test metadata");
    }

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
    let rome = q_all.items.iter().find(|i| i.filename == "rome_sunset.jpg").unwrap();
    assert!(rome.thumb_ready);
    assert!(rome.thumb_url.contains("thumb256"));
    assert!(rome.preview_url.contains("thumb1024"));

    // Verify EXIF orientation 6 rotated the 640x480 image to portrait (height > width) in cached thumbnails!
    if has_exiftool {
        assert_eq!(rome.rating, 5);
        assert_eq!(rome.taken_tz_offset.as_deref(), Some("+02:00"));
        assert_eq!(rome.taken_at_utc.as_deref(), Some("2025-05-14T16:42:11Z"));
        assert_eq!(rome.orientation, 6);
        assert_eq!(rome.width, 480);
        assert_eq!(rome.height, 640);
        let thumb_file = format!("{}.jpg", rome.content_hash);
        let t256 = image::open(db.thumb_256_dir.join(&thumb_file)).unwrap();
        assert!(t256.height() > t256.width(), "EXIF orientation 6 must produce portrait thumbnail");
        assert_eq!(t256.height(), 256);

        let full_prev = ensure_full_preview_2560(
            &jpg_path,
            &db.preview_2560_dir,
            &rome.content_hash,
            rome.orientation,
            false,
            None,
        )
        .unwrap();
        let prev_img = image::open(&full_prev).unwrap();
        assert!(prev_img.height() > prev_img.width());

        let tag_paths: Vec<&str> = rome.tags.iter().map(|t| t.full_path.as_str()).collect();
        assert!(tag_paths.contains(&"Travel > Italy > Rome"));
        assert!(tag_paths.contains(&"Events > Summer"));
        assert_eq!(rome.faces.len(), 2);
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
fn phone_formats_live_photo_motion_photo_hevc_and_png_screenshot() {
    if !has_ffmpeg() {
        return;
    }
    let base = temp_dir("phone");
    let media_root = base.join("phone_import");
    fs::create_dir_all(&media_root).unwrap();

    // 1. iPhone Live Photo pair: IMG_1001.JPG + IMG_1001.MOV (same basename + ContentIdentifier)
    let live_still = media_root.join("IMG_1001.JPG");
    let live_mov = media_root.join("IMG_1001.MOV");
    Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=0x336699:s=480x360:d=1", "-frames:v", "1", live_still.to_str().unwrap()])
        .status()
        .unwrap();
    Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=2:size=320x240:rate=15", "-c:v", "libx264", "-pix_fmt", "yuv420p", live_mov.to_str().unwrap()])
        .status()
        .unwrap();

    // 2. Samsung Motion Photo: JPEG + "MotionPhoto_Data" + real appended MP4 trailer
    let motion_jpg = media_root.join("20250515_191000_Motion.jpg");
    let tmp_clip = base.join("trailer.mp4");
    Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=0x885522:s=400x300:d=1", "-frames:v", "1", motion_jpg.to_str().unwrap()])
        .status()
        .unwrap();
    Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=duration=1.5:size=320x240:rate=15", "-c:v", "libx264", "-pix_fmt", "yuv420p", tmp_clip.to_str().unwrap()])
        .status()
        .unwrap();
    {
        let clip_bytes = fs::read(&tmp_clip).unwrap();
        let mut f = OpenOptions::new().append(true).open(&motion_jpg).unwrap();
        f.write_all(b"MotionPhoto_Data").unwrap();
        f.write_all(&clip_bytes).unwrap();
    }

    // 3. Portrait HEVC H.265 MOV with 90-degree QuickTime tkhd rotation matrix + ISO 6709 GPS
    let portrait_mov = media_root.join("IMG_2002_portrait.MOV");
    Command::new("ffmpeg")
        .args([
            "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc=duration=3:size=320x180:rate=15",
            "-c:v", "libx265", "-tag:v", "hvc1", "-pix_fmt", "yuv420p",
            portrait_mov.to_str().unwrap(),
        ])
        .status()
        .unwrap();

    // 4. PNG screenshot with filename timestamp
    let png_shot = media_root.join("Screenshot_20250615-143022.png");
    Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=0x222233:s=360x640:d=1", "-frames:v", "1", png_shot.to_str().unwrap()])
        .status()
        .unwrap();

    // 5. Real HEIC still (libheif via ImageMagick convert when installed)
    let heic_path = media_root.join("IMG_3003.HEIC");
    let has_heic = Command::new("convert")
        .args(["-size", "480x320", "xc:#2a5c8a", heic_path.to_str().unwrap()])
        .status()
        .map(|s| s.success() && heic_path.exists())
        .unwrap_or(false);

    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let has_exiftool = exiftool_env.as_ref().map(|p| p.exists()).unwrap_or(false);
    if has_exiftool {
        let et = exiftool_env.as_ref().unwrap();
        let st = Command::new(et)
            .args([
                "-overwrite_original",
                "-q",
                "-Rotation=90",
                "-Keys:GPSCoordinates=37.7749, -122.4194, 0",
                "-Keys:CreationDate=2025:06:10 18:30:00-07:00",
                portrait_mov.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(st.success(), "ExifTool failed writing QuickTime rotation/GPS");
        if has_heic {
            let st2 = Command::new(et)
                .args([
                    "-overwrite_original",
                    "-q",
                    "-EXIF:DateTimeOriginal=2025:06:12 09:15:00",
                    "-EXIF:OffsetTimeOriginal=+02:00",
                    "-EXIF:Make=Apple",
                    "-EXIF:Model=iPhone 16 Pro",
                    "-EXIF:Orientation#=6",
                    "-EXIF:GPSLatitude=41.9028",
                    "-EXIF:GPSLatitudeRef=N",
                    "-EXIF:GPSLongitude=12.4964",
                    "-EXIF:GPSLongitudeRef=E",
                    heic_path.to_str().unwrap(),
                ])
                .status()
                .unwrap();
            assert!(st2.success(), "ExifTool failed writing HEIC EXIF tags");
        }
    }
    let db = FolioDb::new(base.join("data"), exiftool_env, None).unwrap();
    db.add_watched_root(media_root.to_str().unwrap(), Some("Phone Backup"))
        .unwrap();

    let expected_physical = if has_heic { 6 } else { 5 };
    let expected_visible = if has_heic { 5 } else { 4 };

    let res = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res.added, expected_physical);
    assert_eq!(res.live_photos_paired, 1, "IMG_1001.JPG + IMG_1001.MOV should pair as 1 Live Photo");
    assert_eq!(res.motion_photos_detected, 1, "Samsung Motion Photo trailer should be detected");

    // Library shows visible items (Live Photo companion MOV is merged into still!)
    let boot = db.bootstrap().unwrap();
    assert_eq!(boot.stats.total_media, expected_visible as i64);
    assert_eq!(boot.stats.live_photos_count, 1);
    assert_eq!(boot.stats.motion_photos_count, 1);

    // Run background thumbnail pool
    let pool = run_thumbnail_pool(&db, |_| {}).unwrap();
    assert_eq!(pool.total, expected_visible);
    assert_eq!(pool.succeeded, expected_visible);

    let q = db.query_media(&MediaFilter::default(), false).unwrap();
    assert_eq!(q.total, expected_visible);

    // Verify Live Photo item
    let live = q.items.iter().find(|i| i.filename == "IMG_1001.JPG").unwrap();
    assert!(live.is_live_photo);
    assert!(live.motion_url.is_some());

    // Verify Samsung Motion Photo + read-only MP4 extraction into cache
    let motion = q.items.iter().find(|i| i.filename == "20250515_191000_Motion.jpg").unwrap();
    assert!(motion.is_motion_photo);
    assert_eq!(motion.taken_at, "2025-05-15T19:10:00");
    let render_info = db.get_media_render_info(motion.id).unwrap().unwrap();
    let extracted_mp4 = ensure_motion_photo_mp4(
        &render_info.source_file,
        render_info.motion_photo_offset.unwrap(),
        &db.motion_cache_dir,
        &render_info.content_hash,
    )
    .expect("Samsung Motion Photo MP4 trailer must extract cleanly to cache");
    assert!(fs::metadata(&extracted_mp4).unwrap().len() > 500);

    // Verify Portrait HEVC MOV: thumbnail rotated upright (height > width) + H.264 SDR preview generated
    let mov = q.items.iter().find(|i| i.filename == "IMG_2002_portrait.MOV").unwrap();
    assert_eq!(mov.format, "MOV");
    if has_exiftool {
        assert_eq!(mov.video_rotation, 90);
        assert_eq!(mov.width, 180);
        assert_eq!(mov.height, 320);
        assert_eq!(mov.taken_tz_offset.as_deref(), Some("-07:00"));
        assert!((mov.lat.unwrap() - 37.7749).abs() < 1e-3);
        assert!((mov.lon.unwrap() - (-122.4194)).abs() < 1e-3);
        let mov_thumb = image::open(db.thumb_256_dir.join(format!("{}.jpg", mov.content_hash))).unwrap();
        assert!(
            mov_thumb.height() > mov_thumb.width(),
            "Portrait rotated MOV thumbnail must be upright, got {}x{}",
            mov_thumb.width(),
            mov_thumb.height()
        );
    }
    let ff = resolve_ffmpeg_path(None);
    let h264 = ensure_h264_preview(
        &portrait_mov,
        &db.video_cache_dir,
        &mov.content_hash,
        false,
        ff.as_deref(),
    )
    .expect("H.264 fallback preview should transcode cleanly");
    assert!(fs::metadata(&h264).unwrap().len() > 500);

    // Verify real HEIC photo (256px, 1024px, AND on-demand 2560px preview + EXIF orientation/tz/GPS)
    if has_heic {
        let heic = q.items.iter().find(|i| i.filename == "IMG_3003.HEIC").unwrap();
        assert_eq!(heic.format, "HEIC");
        assert!(heic.thumb_ready);
        let full_prev = ensure_full_preview_2560(
            &heic_path,
            &db.preview_2560_dir,
            &heic.content_hash,
            heic.orientation,
            heic.is_hdr,
            ff.as_deref(),
        )
        .expect("HEIC 2560px JPEG preview must be generated");
        let full_img = image::open(&full_prev).unwrap();
        if has_exiftool {
            assert_eq!(heic.taken_tz_offset.as_deref(), Some("+02:00"));
            assert_eq!(heic.orientation, 6);
            assert!((heic.lat.unwrap() - 41.9028).abs() < 1e-3);
            assert!(
                full_img.height() > full_img.width(),
                "Orientation=6 HEIC 2560px preview should be portrait upright, got {}x{}",
                full_img.width(),
                full_img.height()
            );
        }
    }

    // Verify PNG screenshot filename date fallback
    let png = q.items.iter().find(|i| i.filename == "Screenshot_20250615-143022.png").unwrap();
    assert_eq!(png.format, "PNG");
    assert_eq!(png.taken_at, "2025-06-15T14:30:22");

    let _ = fs::remove_dir_all(&base);
}
