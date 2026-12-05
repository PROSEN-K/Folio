//! Benchmark binary for Folio's offline YuNet + SFace ONNX face detection & recognition pipeline.
//!
//! Usage:
//!   folio-face-bench <folder_to_index> <data_dir> [--threshold 0.40] [--ground-truth <json>]
//!
//! Ground-truth JSON format (optional): map of `filename -> expected_person_name` (or array of names)
//! so the benchmark reports exact precision / correct vs wrong suggestions on real photos!

use folio_core::db::FolioDb;
use folio_core::faces::{run_face_pipeline, DEFAULT_MATCH_THRESHOLD};
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use folio_core::thumbs::run_thumbnail_pool;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!(
            "Usage: {} <folder_to_index> <data_dir> [--threshold 0.40] [--ground-truth <json>]",
            args[0]
        );
        std::process::exit(1);
    }
    let folder = PathBuf::from(&args[1]);
    let data_dir = PathBuf::from(&args[2]);
    let mut threshold = DEFAULT_MATCH_THRESHOLD;
    let mut gt_path: Option<PathBuf> = None;

    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--threshold" if i + 1 < args.len() => {
                threshold = args[i + 1].parse().unwrap_or(DEFAULT_MATCH_THRESHOLD);
                i += 2;
            }
            "--ground-truth" if i + 1 < args.len() => {
                gt_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }

    let _ = fs::remove_dir_all(&data_dir);
    let exiftool_env = std::env::var("FOLIO_EXIFTOOL_PATH").ok().map(PathBuf::from);
    let ffmpeg_env = std::env::var("FOLIO_FFMPEG_PATH").ok().map(PathBuf::from);
    let db = FolioDb::new(data_dir.clone(), exiftool_env, ffmpeg_env)
        .expect("Failed to initialize FolioDb");
    db.add_watched_root(folder.to_str().unwrap(), Some("FamilyPhotos"))
        .expect("Failed to add watched root");

    println!("=== PASS 1: Scan + ExifTool Seed Import ===");
    let t_scan = Instant::now();
    let scan_res = scan_watched_roots(&db, None, &ScanOptions::default(), |_| {})
        .expect("Scan failed");
    println!(
        "SCAN: added={} imported_faces={} elapsed_ms={}",
        scan_res.added,
        scan_res.imported_faces,
        t_scan.elapsed().as_millis()
    );

    println!("=== PASS 2: Generate 256px + 1024px Orientation-Corrected Previews ===");
    let t_th = Instant::now();
    let th_res = run_thumbnail_pool(&db, |_| {}).expect("Thumbnail pool failed");
    println!(
        "THUMBS: total={} succeeded={} failed={} elapsed_ms={}",
        th_res.total,
        th_res.succeeded,
        th_res.failed,
        t_th.elapsed().as_millis()
    );

    println!(
        "=== PASS 3: Offline Face Detection (YuNet) + Alignment + SFace Embeddings (threshold={:.2}) ===",
        threshold
    );
    let t_face = Instant::now();
    let pause_flag = Arc::new(AtomicBool::new(false));
    let mut last_logged = 0usize;
    let face_res = run_face_pipeline(&db, pause_flag, threshold, |prog| {
        if prog.phase == "scanning" && (prog.scanned >= last_logged + 50 || prog.scanned == prog.total) {
            last_logged = prog.scanned;
            println!(
                "  [faces] scanned={}/{} faces_found={} seeded={} speed={:.1} photos/sec",
                prog.scanned, prog.total, prog.faces_found, prog.seeded_embeddings, prog.photos_per_sec
            );
        }
    })
    .expect("Face pipeline failed");
    let face_elapsed_sec = t_face.elapsed().as_secs_f64().max(0.001);
    let actual_pps = face_res.scanned as f64 / face_elapsed_sec;

    let boot = db.bootstrap().expect("Bootstrap failed");
    let clusters = db.get_unknown_face_clusters().expect("Clusters failed");
    let multi_clusters = clusters.iter().filter(|c| c.face_count >= 2).count();
    let db_bytes = fs::metadata(&db.db_path).map(|m| m.len()).unwrap_or(0);

    println!(
        "FACE SCAN RESULT: photos_scanned={} elapsed_sec={:.2} photos_per_sec={:.2} seeded_imported={} new_faces_found={} suggestions_made={} unknown_clusters={} (multi_face_clusters={})",
        face_res.scanned,
        face_elapsed_sec,
        actual_pps,
        face_res.seeded_embeddings,
        face_res.faces_found,
        face_res.suggestions_made,
        face_res.unknown_clusters,
        multi_clusters
    );
    println!(
        "DB SIZE AFTER FACE SCAN: {} bytes ({:.2} KB / {:.2} MB) | people={} pending_review={}",
        db_bytes,
        db_bytes as f64 / 1024.0,
        db_bytes as f64 / (1024.0 * 1024.0),
        boot.stats.people_count,
        boot.stats.pending_faces_count
    );

    if let Some(gt_file) = gt_path {
        let raw = fs::read_to_string(&gt_file).expect("Failed reading ground truth JSON");
        let gt: HashMap<String, String> =
            serde_json::from_str(&raw).expect("Invalid ground truth JSON");
        let queue = db
            .get_face_review_queue(threshold)
            .expect("Failed loading review queue");
        let mut correct = 0usize;
        let mut wrong = 0usize;
        let mut wrong_examples: Vec<String> = Vec::new();
        for f in &queue {
            if f.status != "suggested" {
                continue;
            }
            let Some(fname) = f.media_filename.as_deref() else {
                continue;
            };
            let Some(expected) = gt.get(fname) else {
                continue;
            };
            let suggested = f.suggested_person_name.as_deref().unwrap_or("");
            if suggested == expected {
                correct += 1;
            } else {
                wrong += 1;
                if wrong_examples.len() < 10 {
                    wrong_examples.push(format!(
                        "{}: expected={}, suggested={} (sim={:.3})",
                        fname, expected, suggested, f.confidence
                    ));
                }
            }
        }
        let total_sugg = correct + wrong;
        let precision = if total_sugg > 0 {
            (correct as f64 / total_sugg as f64) * 100.0
        } else {
            0.0
        };
        println!(
            "GROUND-TRUTH REVIEW ACCURACY: total_suggestions={} correct={} wrong={} precision={:.1}%",
            total_sugg, correct, wrong, precision
        );
        for ex in wrong_examples {
            println!("  [wrong] {}", ex);
        }
    }

    // Verify re-running face pipeline skips already-scanned photos (0 scanned!)
    let t_rescan = Instant::now();
    let rescan = run_face_pipeline(&db, Arc::new(AtomicBool::new(false)), threshold, |_| {})
        .expect("Second face scan failed");
    println!(
        "RESCAN SKIP CHECK: scanned={} elapsed_ms={}",
        rescan.scanned,
        t_rescan.elapsed().as_millis()
    );
}
