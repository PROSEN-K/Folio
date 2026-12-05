//! Hidden items and timeline buckets.

use folio_core::db::FolioDb;
use folio_core::models::MediaFilter;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use std::fs;
use std::path::PathBuf;

fn setup(name: &str) -> (FolioDb, i64) {
    let base = std::env::temp_dir().join(format!("folio_hide_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let photos = base.join("photos");
    fs::create_dir_all(&photos).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("IMG_1001.JPG");
    fs::copy(&fixture, photos.join("IMG_1001.JPG")).unwrap();
    let db = FolioDb::new(base.join("data"), None, None).unwrap();
    db.add_watched_root(photos.to_str().unwrap(), Some("t")).unwrap();
    scan_watched_roots(&db, None, &ScanOptions::default(), |_| {}).unwrap();
    let id = db.query_media(&MediaFilter::default(), false).unwrap().items[0].id;
    (db, id)
}

/// Clone the scanned row into extra rows with chosen capture dates.
fn add_rows(db: &FolioDb, template_id: i64, dates: &[&str]) {
    let conn = db.connect().unwrap();
    for (i, d) in dates.iter().enumerate() {
        conn.execute(
            "INSERT INTO media (content_hash, folder_id, rel_path, filename, format, media_type, taken_at, source_file)
             SELECT 'extra_hash_' || ?1, folder_id, 'x' || ?1 || '.jpg', 'x' || ?1 || '.jpg', 'JPG', 'photo', ?2, source_file || '.' || ?1
             FROM media WHERE id = ?3",
            rusqlite::params![i as i64, d, template_id],
        )
        .unwrap();
    }
    conn.execute("UPDATE media SET taken_at = '2020-01-05T10:00:00' WHERE id = ?1", [template_id])
        .unwrap();
}

#[test]
fn hidden_items_are_excluded_and_only_shown_in_hidden_view() {
    let (db, id) = setup("hide");
    assert_eq!(db.bootstrap().unwrap().stats.total_media, 1);

    assert_eq!(db.set_media_hidden(&[id], true).unwrap(), 1);
    assert_eq!(db.query_media(&MediaFilter::default(), true).unwrap().total, 0);
    let mut hidden = MediaFilter::default();
    hidden.hidden_only = true;
    assert_eq!(db.query_media(&hidden, true).unwrap().total, 1);
    let stats = db.bootstrap().unwrap().stats;
    assert_eq!(stats.total_media, 0);
    assert_eq!(stats.hidden_count, 1);
    assert!(db.timeline_buckets(&MediaFilter::default()).unwrap().is_empty());

    db.set_media_hidden(&[id], false).unwrap();
    assert_eq!(db.query_media(&MediaFilter::default(), true).unwrap().total, 1);
    assert_eq!(db.bootstrap().unwrap().stats.hidden_count, 0);
}

#[test]
fn timeline_buckets_follow_grid_order_with_offsets() {
    let (db, id) = setup("timeline");
    add_rows(&db, id, &["2021-03-02T09:00:00", "2021-03-20T09:00:00", "2022-07-01T09:00:00"]);

    // Default sort: newest first -> 2022-07 (1), 2021-03 (2), 2020-01 (1)
    let b = db.timeline_buckets(&MediaFilter::default()).unwrap();
    let got: Vec<(String, usize, usize)> = b.iter().map(|x| (x.ym.clone(), x.count, x.offset)).collect();
    assert_eq!(
        got,
        vec![
            ("2022-07".to_string(), 1, 0),
            ("2021-03".to_string(), 2, 1),
            ("2020-01".to_string(), 1, 3)
        ]
    );

    // The bucket offset really is the grid index of its first item.
    let mut f = MediaFilter::default();
    f.limit = Some(1);
    f.offset = Some(3);
    assert!(db.query_media(&f, true).unwrap().items[0].taken_at.starts_with("2020-01"));

    // Ascending order flips offsets; non-date sorts hide the ruler.
    let mut asc = MediaFilter::default();
    asc.sort_by = "taken_asc".into();
    assert_eq!(db.timeline_buckets(&asc).unwrap()[0].ym, "2020-01");
    let mut by_name = MediaFilter::default();
    by_name.sort_by = "name_asc".into();
    assert!(db.timeline_buckets(&by_name).unwrap().is_empty());
}
