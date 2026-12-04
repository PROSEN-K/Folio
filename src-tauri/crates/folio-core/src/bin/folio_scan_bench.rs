use folio_core::db::FolioDb;
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use folio_core::thumbs::{directory_size_kb, run_thumbnail_pool};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: folio-scan-bench <folder_to_index> <data_dir> [--no-thumbs]");
        std::process::exit(1);
    }

    let target_folder = PathBuf::from(&args[1]);
    let data_dir = PathBuf::from(&args[2]);
    let run_thumbs = !args.iter().any(|a| a == "--no-thumbs");

    let db = FolioDb::new(data_dir, None, None).expect("Failed to open SQLite WAL DB");
    let boot0 = db.bootstrap().expect("Bootstrap query failed");
    println!(
        "Folio Core Benchmark | ExifTool={} | FFmpeg={} | run_thumbs={}",
        boot0.exiftool_path.as_deref().unwrap_or("NOT FOUND"),
        boot0.ffmpeg_path.as_deref().unwrap_or("NOT FOUND"),
        run_thumbs
    );

    let abs_target = std::fs::canonicalize(&target_folder).expect("Target folder must exist");
    let root = db
        .add_watched_root(&abs_target.to_string_lossy(), Some("Real 5000+ Archive"))
        .expect("Failed to register watched root");

    println!("=== PASS 1: Initial Full Index (Non-Blocking Scan + ExifTool -stay_open) ===");
    let opts = ScanOptions {
        generate_thumbnails_inline: false,
    };
    let mut next_print = 1000usize;
    let res1 = scan_watched_roots(&db, Some(root.id), &opts, |p| {
        if p.done || (p.phase == "indexing" && p.scanned >= next_print) {
            if p.scanned >= next_print {
                next_print += 1000;
            }
            println!(
                "  [scan] phase={} scanned={}/{} added={} moved={} unchanged={} offline={}",
                p.phase, p.scanned, p.total, p.added, p.moved, p.unchanged, p.offline
            );
        }
    })
    .expect("Initial scan failed");

    println!(
        "PASS 1 SCAN RESULT: added={} live_paired={} motion_detected={} elapsed_ms={} ({:.1} files/sec)",
        res1.added,
        res1.live_photos_paired,
        res1.motion_photos_detected,
        res1.duration_ms,
        (res1.added as f64) / (res1.duration_ms.max(1) as f64 / 1000.0)
    );

    if run_thumbs {
        println!("\n=== PASS 1B: Background Thumbnail Worker Pool (CPU-1 threads, 256px + 1024px) ===");
        let pool_res = run_thumbnail_pool(&db, |tp| {
            if tp.done || (tp.completed > 0 && tp.completed % 1000 == 0) {
                println!(
                    "  [thumbs] completed={}/{} succeeded={} failed={}",
                    tp.completed, tp.total, tp.succeeded, tp.failed
                );
            }
        })
        .expect("Thumbnail worker pool failed");
        println!(
            "THUMBNAIL POOL RESULT: total={} succeeded={} failed={} heic_thumbs={} elapsed_ms={} ({:.1} items/sec)",
            pool_res.total,
            pool_res.succeeded,
            pool_res.failed,
            pool_res.heic_succeeded,
            pool_res.elapsed_ms,
            (pool_res.succeeded as f64) / (pool_res.elapsed_ms.max(1) as f64 / 1000.0)
        );
    }

    let boot = db.bootstrap().expect("Bootstrap query failed");
    let count_256 = std::fs::read_dir(&db.thumb_256_dir)
        .map(|rd| rd.filter_map(Result::ok).count())
        .unwrap_or(0);
    let count_1024 = std::fs::read_dir(&db.thumb_1024_dir)
        .map(|rd| rd.filter_map(Result::ok).count())
        .unwrap_or(0);
    let cache_256_kb = directory_size_kb(&db.thumb_256_dir);
    let cache_1024_kb = directory_size_kb(&db.thumb_1024_dir);

    println!(
        "LIBRARY STATS: total_media={} photos={} videos={} live_photos={} motion_photos={}",
        boot.stats.total_media,
        boot.stats.photos_count,
        boot.stats.videos_count,
        boot.stats.live_photos_count,
        boot.stats.motion_photos_count
    );
    println!(
        "STORAGE STATS: db_size_kb={} thumb_256_count={} ({} KB) thumb_1024_count={} ({} KB) total_thumb_cache_kb={}",
        boot.stats.db_size_kb,
        count_256,
        cache_256_kb,
        count_1024,
        cache_1024_kb,
        boot.stats.thumb_cache_kb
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
        "PASS 2 RESULT: unchanged={} added={} moved={} missing={} offline={} elapsed_ms={}",
        res2.unchanged, res2.added, res2.moved, res2.missing, res2.offline, res2.duration_ms
    );
}
