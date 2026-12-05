//! Fast, model-free tests for the face-matching rules: suggestion threshold, persisted
//! rejection memory, and clustering of unknown faces. Embeddings are synthetic unit vectors,
//! so no ONNX models are needed.

use folio_core::db::FolioDb;
use folio_core::faces::{
    embedding_to_blob, rematch_and_cluster_faces, DEFAULT_MATCH_THRESHOLD, EMBEDDING_DIM,
};
use folio_core::models::{FaceDecisionPayload, MediaFilter};
use folio_core::scanner::{scan_watched_roots, ScanOptions};
use rusqlite::params;
use std::fs;
use std::path::PathBuf;

fn unit(weights: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; EMBEDDING_DIM];
    for &(i, x) in weights {
        v[i] = x;
    }
    let n: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter_mut().for_each(|x| *x /= n);
    v
}

/// Returns (db, media_id) for one scanned fixture photo.
fn setup(name: &str) -> (FolioDb, i64) {
    let base = std::env::temp_dir().join(format!("folio_facelogic_{}_{}", name, std::process::id()));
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

fn add_person(db: &FolioDb, name: &str) -> i64 {
    let conn = db.connect().unwrap();
    conn.execute("INSERT INTO people (name) VALUES (?1)", params![name]).unwrap();
    conn.last_insert_rowid()
}

fn add_confirmed(db: &FolioDb, media: i64, person: i64, emb: &[f32]) {
    let conn = db.connect().unwrap();
    conn.execute(
        "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
         VALUES (?1, ?2, 0.1, 0.1, 0.2, 0.2, 'confirmed', 1.0, 0.99, 'xmp_mwg', ?3, datetime('now'))",
        params![media, person, embedding_to_blob(emb)],
    )
    .unwrap();
}

fn add_unknown(db: &FolioDb, media: i64, x: f64, emb: &[f32]) -> i64 {
    let conn = db.connect().unwrap();
    conn.execute(
        "INSERT INTO face_regions (media_id, person_id, x, y, w, h, status, confidence, detection_score, source, embedding_blob, updated_at)
         VALUES (?1, NULL, ?2, 0.6, 0.1, 0.1, 'unassigned', 0.0, 0.9, 'local_onnx', ?3, datetime('now'))",
        params![media, x, embedding_to_blob(emb)],
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn suggestion(db: &FolioDb, face: i64) -> (Option<i64>, String) {
    db.connect()
        .unwrap()
        .query_row(
            "SELECT suggested_person_id, status FROM face_regions WHERE id = ?1",
            params![face],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

#[test]
fn matching_suggests_only_above_threshold() {
    let (db, media) = setup("match");
    let alice = add_person(&db, "Alice");
    add_confirmed(&db, media, alice, &unit(&[(0, 1.0)]));
    let close = add_unknown(&db, media, 0.3, &unit(&[(0, 0.83), (1, 0.55)])); // cos ~0.83
    let far = add_unknown(&db, media, 0.6, &unit(&[(7, 1.0)])); // cos 0

    rematch_and_cluster_faces(&db, DEFAULT_MATCH_THRESHOLD).unwrap();

    assert_eq!(suggestion(&db, close), (Some(alice), "suggested".to_string()));
    let (pid, status) = suggestion(&db, far);
    assert_eq!(pid, None, "orthogonal face must not be matched to Alice");
    assert_ne!(status, "suggested");
}

#[test]
fn rejection_is_remembered_across_rematches() {
    let (db, media) = setup("reject");
    let alice = add_person(&db, "Alice");
    add_confirmed(&db, media, alice, &unit(&[(0, 1.0)]));
    let cand = add_unknown(&db, media, 0.3, &unit(&[(0, 0.9), (1, 0.4)]));

    rematch_and_cluster_faces(&db, DEFAULT_MATCH_THRESHOLD).unwrap();
    assert_eq!(suggestion(&db, cand).0, Some(alice));

    db.submit_face_decision(
        cand,
        &FaceDecisionPayload { action: "reject".to_string(), person_id: None, new_person_name: None },
        DEFAULT_MATCH_THRESHOLD,
    )
    .unwrap();

    for _ in 0..2 {
        rematch_and_cluster_faces(&db, DEFAULT_MATCH_THRESHOLD).unwrap();
        assert_eq!(suggestion(&db, cand).0, None, "rejected person must never be re-suggested");
    }
    let n: i64 = db
        .connect()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM face_rejections WHERE face_id = ?1 AND person_id = ?2",
            params![cand, alice],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn unknown_faces_cluster_by_similarity() {
    let (db, media) = setup("cluster");
    let a = add_unknown(&db, media, 0.1, &unit(&[(2, 0.99), (3, 0.14)]));
    let b = add_unknown(&db, media, 0.4, &unit(&[(2, 0.98), (3, -0.19)]));
    let c = add_unknown(&db, media, 0.7, &unit(&[(9, 1.0)])); // unrelated identity

    rematch_and_cluster_faces(&db, DEFAULT_MATCH_THRESHOLD).unwrap();

    let clusters = db.get_unknown_face_clusters().unwrap();
    let with_a = clusters
        .iter()
        .find(|cl| cl.faces.iter().any(|f| f.id == a))
        .expect("face a must be in a cluster");
    let ids: Vec<i64> = with_a.faces.iter().map(|f| f.id).collect();
    assert!(ids.contains(&b), "similar faces share a cluster");
    assert!(!ids.contains(&c), "dissimilar face must not join the cluster");
}
