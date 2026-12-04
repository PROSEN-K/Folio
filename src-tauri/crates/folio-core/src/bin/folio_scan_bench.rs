use folio_core::db::FolioDb;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("Usage: folio-scan-bench <folder_to_index> <data_dir> <cache_dir> [--no-thumbs]");
        std::process::exit(1);
    }

    let target_folder = PathBuf::from(&args[1]);
    let data_dir = PathBuf::from(&args[2]);
    let cache_dir = PathBuf::from(&args[3]);
    let generate_thumbnails = !args.iter().any(|a| a == "--no-thumbs");

    let db = FolioDb::new(data_dir, cache_dir.clone(), None).expect("Failed to open SQLite WAL DB");
    let boot0 = db.bootstrap().expect("Bootstrap query failed");
    println!(
        "Folio Core Benchmark | ExifTool={} | generate_thumbnails={}",
        boot0.exiftool_path.as_deref().unwrap_or("NOT FOUND"),
        generate_thumbnails
    );

    let abs_target = std::fs::canonicalize(&target_folder).expect("Target folder must exist");
    let root = db
        .add_watched_root(&abs_target.to_string_lossy(), Some("Real 5000+ Archive"))
        .expect("Failed to register watched root");

    println!("=== PASS 1: Initial Full Index (Real Files + ExifTool -stay_open) ===");
    let opts = ScanOptions { generate_thumbnails };
    let mut next_print = 1000usize;
    let res1 = scan_watched_roots(&db, Some(root.id), &opts, |p| {
        if p.done || (p.phase == "indexing" && p.scanned >= next_print) {
            if p.scanned >= next_print {
                next_print += 1000;
            }
            println!(
                "  [progress] phase={} scanned={}/{} added={} moved={} unchanged={} offline={}",
                p.phase, p.scanned, p.total, p.added, p.moved, p.unchanged, p.offline
            );
        }
    })
    .expect("Initial scan failed");

    let boot = db.bootstrap().expect("Bootstrap query failed");
    let thumb_count = std::fs::read_dir(&db.thumb_dir)
        .map(|rd| rd.filter_map(Result::ok).count())
        .unwrap_or(0);
    println!(
        "PASS 1 RESULT: total_media={} photos={} videos={} thumbs_cached={} db_size_kb={} elapsed_ms={} ({:.1} files/sec)",
        boot.stats.total_media,
        boot.stats.photos_count,
        boot.stats.videos_count,
        thumb_count,
        boot.stats.db_size_kb,
        res1.duration_ms,
        (boot.stats.total_media as f64) / (res1.duration_ms.max(1) as f64 / 1000.0)
    );
    println!(
        "IMPORTED METADATA: tag_assignments={} unique_tags={} rated_files={} named_faces={} unique_people={} with_gps={}",
        res1.imported_tags,
        boot.stats.tags_count,
        res1.imported_ratings,
        res1.imported_faces,
        boot.stats.people_count,
        boot.stats.has_gps_count
    );

    println!("\n=== PASS 2: Incremental Rescan (Unchanged Files) ===");
    let res2 = scan_watched_roots(&db, Some(root.id), &opts, |_| {}).expect("Rescan failed");
    println!(
        "PASS 2 RESULT: unchanged={} added={} moved={} offline={} elapsed_ms={}",
        res2.unchanged, res2.added, res2.moved, res2.offline, res2.duration_ms
    );
}
