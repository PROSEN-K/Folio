use folio_core::db::FolioDb;
use folio_core::hash::fast_file_hash;
use folio_core::models::MediaFilter;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("folio_it_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn end_to_end_readonly_exiftool_offline_and_move_relink() {
    let base = temp_dir("e2e");
    let media_root = base.join("drive_photos");
    let sub_a = media_root.join("2025").join("Italy");
    fs::create_dir_all(&sub_a).unwrap();

    // Create a genuine valid JPEG via ffmpeg (or minimal valid JPEG fallback)
    let jpg_path = sub_a.join("rome_sunset.jpg");
    let ff = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x2a4b6c:s=320x240:d=1",
            "-frames:v",
            "1",
            jpg_path.to_str().unwrap(),
        ])
        .status();
    if ff.map(|s| !s.success()).unwrap_or(true) {
        // Skip full external-tool test if ffmpeg is unavailable
        let _ = fs::remove_dir_all(&base);
        return;
    }

    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let has_exiftool = exiftool_env.as_ref().map(|p| p.exists()).unwrap_or(false);
    if has_exiftool {
        let et = exiftool_env.as_ref().unwrap();
        let meta_json_path = base.join("meta.json");
        let meta_json = serde_json::json!([{
            "SourceFile": jpg_path.to_str().unwrap(),
            "EXIF:DateTimeOriginal": "2025:05:14 18:42:11",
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
                "AppliedToDimensions": { "W": 320, "H": 240, "Unit": "pixel" },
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

    // Record mtime & fast hash before scanning to verify STRICT read-only guarantee
    let mtime_before = fs::metadata(&jpg_path).unwrap().modified().unwrap();
    let (hash_before, size_before) = fast_file_hash(&jpg_path).unwrap();

    let db = FolioDb::new(base.join("data"), base.join("cache"), exiftool_env).unwrap();

    // Library starts completely empty
    let empty_boot = db.bootstrap().unwrap();
    assert_eq!(empty_boot.stats.total_media, 0);
    assert!(empty_boot.roots.is_empty());

    // Add watched root (any absolute path)
    let root = db
        .add_watched_root(media_root.to_str().unwrap(), Some("External SSD"))
        .unwrap();
    assert!(!root.is_offline);

    // 1. First scan
    let res1 = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res1.added, 1);
    assert_eq!(res1.unchanged, 0);

    // Verify strictly read-only: original file untouched
    let mtime_after = fs::metadata(&jpg_path).unwrap().modified().unwrap();
    let (hash_after, size_after) = fast_file_hash(&jpg_path).unwrap();
    assert_eq!(mtime_before, mtime_after);
    assert_eq!(hash_before, hash_after);
    assert_eq!(size_before, size_after);

    // Verify metadata imported via ExifTool
    let q1 = db.query_media(&MediaFilter::default(), false).unwrap();
    assert_eq!(q1.total, 1);
    let item = &q1.items[0];
    assert!(!item.thumb_url.is_empty(), "Cached thumbnail should be generated");
    if has_exiftool {
        assert_eq!(item.rating, 5);
        assert_eq!(item.camera_model.as_deref(), Some("X-T5"));
        assert_eq!(item.lens_model.as_deref(), Some("XF23mmF1.4"));
        assert!((item.lat.unwrap() - 41.8897).abs() < 1e-4);
        assert!((item.lon.unwrap() - 12.4694).abs() < 1e-4);
        let tag_paths: Vec<&str> = item.tags.iter().map(|t| t.full_path.as_str()).collect();
        assert!(tag_paths.contains(&"Travel > Italy > Rome"), "got tags: {:?}", tag_paths);
        assert!(tag_paths.contains(&"Events > Summer"), "got tags: {:?}", tag_paths);
        assert_eq!(item.faces.len(), 2, "expected MWG-RS + MS Photo faces");
        let names: Vec<Option<&str>> = item.faces.iter().map(|f| f.person_name.as_deref()).collect();
        assert!(names.contains(&Some("Clara")));
        assert!(names.contains(&Some("David")));
    }

    // Add a user tag in SQLite (must survive offline unmount AND file move!)
    let (user_tag_id, _) = db.create_tag("Favorites", None).unwrap();
    db.add_tag_to_media(&[item.id], user_tag_id).unwrap();

    // 2. Incremental rescan (unchanged file skipped)
    let res2 = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res2.added, 0);
    assert_eq!(res2.unchanged, 1);

    // 3. Simulate offline drive (disconnect/rename root)
    let disconnected_path = base.join("drive_photos_disconnected");
    fs::rename(&media_root, &disconnected_path).unwrap();

    let res_offline = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res_offline.offline, 1);
    assert_eq!(res_offline.deleted, 0);

    let boot_offline = db.bootstrap().unwrap();
    assert!(boot_offline.roots[0].is_offline);
    assert_eq!(boot_offline.stats.offline_count, 1);
    assert_eq!(boot_offline.stats.total_media, 1); // NOT deleted!

    // Still browsable & taggable while offline
    let (offline_tag_id, _) = db.create_tag("TaggedOffline", None).unwrap();
    db.add_tag_to_media(&[item.id], offline_tag_id).unwrap();

    // 4. Reconnect drive, MOVE + RENAME file to a different subfolder -> must re-link by xxHash3!
    fs::rename(&disconnected_path, &media_root).unwrap();
    let sub_b = media_root.join("2025").join("MovedFolder");
    fs::create_dir_all(&sub_b).unwrap();
    let moved_path = sub_b.join("rome_renamed.jpg");
    fs::rename(&jpg_path, &moved_path).unwrap();

    let res_move = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(res_move.moved, 1);
    assert_eq!(res_move.added, 0);
    assert_eq!(res_move.deleted, 0);

    let q_after_move = db.query_media(&MediaFilter::default(), false).unwrap();
    assert_eq!(q_after_move.total, 1);
    let moved_item = &q_after_move.items[0];
    assert_eq!(moved_item.id, item.id);
    assert_eq!(moved_item.filename, "rome_renamed.jpg");
    assert!(!moved_item.is_offline);
    let moved_tags: Vec<&str> = moved_item.tags.iter().map(|t| t.full_path.as_str()).collect();
    assert!(moved_tags.contains(&"Favorites"));
    assert!(moved_tags.contains(&"TaggedOffline"));

    let _ = fs::remove_dir_all(&base);
}
