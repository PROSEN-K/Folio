//! Strictly offline face detection (YuNet, MIT) and face recognition (SFace, Apache-2.0)
//! from the OpenCV Model Zoo, executed locally on CPU via ONNX Runtime (`ort`, MIT/Apache-2.0).
//!
//! - Zero non-commercial weights (no InsightFace / ArcFace / SCRFD).
//! - Runs strictly on cached orientation-corrected 1024px previews, never touching original files.
//! - Never overwrites imported XMP-MWG / Microsoft Photo face regions (IoU > 0.5 keeps imported).
//! - Stores 128-dim L2-normalized embeddings as 512-byte little-endian BLOBs in SQLite.

use crate::db::{DbError, FolioDb};
use crate::models::{FaceModelStatus, FaceScanProgress};
use image::{imageops::FilterType, DynamicImage, GenericImageView, RgbImage};
use ort::session::Session;
use ort::value::Tensor;
use rayon::prelude::*;
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use thiserror::Error;

pub const FACE_MODEL_VERSION: &str = "yunet-2023mar+sface-2021dec";

pub const YUNET_FILENAME: &str = "face_detection_yunet_2023mar.onnx";
pub const YUNET_URL: &str =
    "https://github.com/opencv/opencv_zoo/raw/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx";
pub const YUNET_SHA256: &str = "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4";

pub const SFACE_FILENAME: &str = "face_recognition_sface_2021dec.onnx";
pub const SFACE_URL: &str =
    "https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx";
pub const SFACE_SHA256: &str = "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79";

/// YuNet OpenCV Model Zoo 2023mar exported fixed input shape [1, 3, 640, 640].
pub const YUNET_INPUT_SIZE: usize = 640;
pub const YUNET_SCORE_THRESHOLD: f32 = 0.65;
pub const YUNET_NMS_IOU_THRESHOLD: f32 = 0.30;
pub const IMPORTED_OVERLAP_IOU_THRESHOLD: f64 = 0.50;

/// OpenCV SFace official cosine similarity threshold is 0.363; 0.40 gives strong precision
/// while letting the user tune the threshold slider in Face Review.
pub const DEFAULT_MATCH_THRESHOLD: f64 = 0.40;
pub const UNKNOWN_CLUSTER_THRESHOLD: f64 = 0.42;
pub const EMBEDDING_DIM: usize = 128;
pub const EMBEDDING_BLOB_BYTES: usize = EMBEDDING_DIM * 4;

/// Canonical 5-point ArcFace/SFace landmarks inside 112x112 aligned face crop:
/// [right_eye, left_eye, nose_tip, right_mouth, left_mouth]
const SFACE_REF_LANDMARKS: [(f64, f64); 5] = [
    (38.2946, 51.6963),
    (73.5318, 51.5014),
    (56.0252, 71.7366),
    (41.5493, 92.3655),
    (70.7299, 92.2041),
];

#[derive(Debug, Error)]
pub enum FaceError {
    #[error("Database error: {0}")]
    Db(#[from] DbError),
    #[error("SQLite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ONNX Runtime error: {0}")]
    Ort(String),
    #[error("Model download error: {0}")]
    Download(String),
    #[error("Checksum mismatch for {file}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        file: String,
        expected: String,
        actual: String,
    },
}

#[derive(Debug, Clone)]
pub struct DetectedFace {
    /// Normalised 0..1 bounding box in preview image coordinates
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub score: f32,
    /// 5 facial landmarks in preview pixel coordinates
    pub landmarks_px: [(f64, f64); 5],
}

static ORT_INIT: OnceLock<()> = OnceLock::new();

fn ensure_ort_initialized() -> Result<(), FaceError> {
    ORT_INIT.get_or_init(|| {
        let _ = ort::init()
            .with_name("folio-faces")
            .with_telemetry(false)
            .commit();
    });
    Ok(())
}

/// Resolve the directory holding ONNX models. Honors `FOLIO_MODELS_DIR` override (used in CI / benches),
/// otherwise uses `<app_data_dir>/models`.
pub fn resolve_models_dir(default_dir: &Path) -> PathBuf {
    if let Ok(env_dir) = std::env::var("FOLIO_MODELS_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    default_dir.to_path_buf()
}

pub fn sha256_file_hex(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    Ok(hex)
}

fn verify_model_file(path: &Path, expected_sha256: &str) -> bool {
    if !path.is_file() {
        return false;
    }
    sha256_file_hex(path)
        .map(|actual| actual.eq_ignore_ascii_case(expected_sha256))
        .unwrap_or(false)
}

pub fn get_face_model_status(models_dir: &Path) -> FaceModelStatus {
    let dir = resolve_models_dir(models_dir);
    let yunet_path = dir.join(YUNET_FILENAME);
    let sface_path = dir.join(SFACE_FILENAME);
    // Fast size + existence check first; verify checksum if file exists
    let yunet_ready = yunet_path.is_file()
        && fs::metadata(&yunet_path).map(|m| m.len() > 100_000).unwrap_or(false)
        && verify_model_file(&yunet_path, YUNET_SHA256);
    let sface_ready = sface_path.is_file()
        && fs::metadata(&sface_path)
            .map(|m| m.len() > 10_000_000)
            .unwrap_or(false)
        && verify_model_file(&sface_path, SFACE_SHA256);

    FaceModelStatus {
        ready: yunet_ready && sface_ready,
        model_version: FACE_MODEL_VERSION.to_string(),
        models_dir: dir.to_string_lossy().to_string(),
        yunet_ready,
        sface_ready,
        yunet_license: "MIT (OpenCV Model Zoo)".to_string(),
        sface_license: "Apache-2.0 (OpenCV Model Zoo)".to_string(),
    }
}

fn download_verified_model(dest: &Path, url: &str, expected_sha256: &str) -> Result<(), FaceError> {
    if verify_model_file(dest, expected_sha256) {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp = dest.with_extension(format!("onnx.download.{}.tmp", std::process::id()));
    let response = ureq::get(url)
        .call()
        .map_err(|e| FaceError::Download(format!("Failed downloading {}: {}", url, e)))?;

    let mut reader = response.into_body().into_reader();
    let mut out = File::create(&tmp)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
    }
    out.flush()?;
    drop(out);

    let digest = hasher.finalize();
    let mut actual = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut actual, "{:02x}", b);
    }

    if !actual.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&tmp);
        return Err(FaceError::ChecksumMismatch {
            file: dest
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            expected: expected_sha256.to_string(),
            actual,
        });
    }

    fs::rename(&tmp, dest)?;
    Ok(())
}

/// Ensure YuNet and SFace models exist inside `models_dir` and pass SHA-256 verification.
/// Downloads from OpenCV Model Zoo on first run if absent.
pub fn ensure_models_downloaded(models_dir: &Path) -> Result<(PathBuf, PathBuf), FaceError> {
    let dir = resolve_models_dir(models_dir);
    fs::create_dir_all(&dir)?;
    let yunet_path = dir.join(YUNET_FILENAME);
    let sface_path = dir.join(SFACE_FILENAME);
    download_verified_model(&yunet_path, YUNET_URL, YUNET_SHA256)?;
    download_verified_model(&sface_path, SFACE_URL, SFACE_SHA256)?;
    Ok((yunet_path, sface_path))
}

/// Encode 128-dim `f32` embedding into compact 512-byte little-endian BLOB for SQLite.
pub fn embedding_to_blob(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &v in vec {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Decode little-endian `f32` BLOB from SQLite.
pub fn blob_to_embedding(blob: &[u8]) -> Option<Vec<f32>> {
    if blob.is_empty() || blob.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(blob.len() / 4);
    for chunk in blob.chunks_exact(4) {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Some(out)
}

pub fn l2_normalize(vec: &mut [f32]) {
    let norm_sq: f32 = vec.iter().map(|v| v * v).sum();
    if norm_sq > 1e-12 {
        let inv = 1.0 / norm_sq.sqrt();
        for v in vec.iter_mut() {
            *v *= inv;
        }
    }
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xf = x as f64;
        let yf = y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    let denom = (na * nb).sqrt();
    if denom < 1e-12 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

/// Imported (XMP-MWG / MS-Photo) and user-confirmed faces always win: a new detection whose box
/// overlaps any existing face with IoU strictly greater than 0.5 is discarded, never inserted.
pub fn overlaps_existing_face(
    det: (f64, f64, f64, f64),
    existing: impl IntoIterator<Item = (f64, f64, f64, f64)>,
) -> bool {
    existing
        .into_iter()
        .any(|ex| box_iou(det, ex) > IMPORTED_OVERLAP_IOU_THRESHOLD)
}

pub fn box_iou(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> f64 {
    let ax1 = a.0;
    let ay1 = a.1;
    let ax2 = a.0 + a.2.max(0.0);
    let ay2 = a.1 + a.3.max(0.0);

    let bx1 = b.0;
    let by1 = b.1;
    let bx2 = b.0 + b.2.max(0.0);
    let by2 = b.1 + b.3.max(0.0);

    let ix1 = ax1.max(bx1);
    let iy1 = ay1.max(by1);
    let ix2 = ax2.min(bx2);
    let iy2 = ay2.min(by2);

    let iw = (ix2 - ix1).max(0.0);
    let ih = (iy2 - iy1).max(0.0);
    let inter = iw * ih;
    if inter <= 0.0 {
        return 0.0;
    }
    let area_a = (ax2 - ax1).max(0.0) * (ay2 - ay1).max(0.0);
    let area_b = (bx2 - bx1).max(0.0) * (by2 - by1).max(0.0);
    let union = area_a + area_b - inter;
    if union <= 1e-12 {
        0.0
    } else {
        inter / union
    }
}

pub struct FaceWorkerEngine {
    yunet: Session,
    sface: Session,
}

impl FaceWorkerEngine {
    pub fn load(yunet_path: &Path, sface_path: &Path, intra_threads: usize) -> Result<Self, FaceError> {
        ensure_ort_initialized()?;
        let yunet = Session::builder()
            .map_err(|e| FaceError::Ort(e.to_string()))?
            .with_intra_threads(intra_threads.max(1))
            .map_err(|e| FaceError::Ort(e.to_string()))?
            .commit_from_file(yunet_path)
            .map_err(|e| FaceError::Ort(e.to_string()))?;
        let sface = Session::builder()
            .map_err(|e| FaceError::Ort(e.to_string()))?
            .with_intra_threads(intra_threads.max(1))
            .map_err(|e| FaceError::Ort(e.to_string()))?
            .commit_from_file(sface_path)
            .map_err(|e| FaceError::Ort(e.to_string()))?;
        Ok(Self { yunet, sface })
    }

    /// Run YuNet detection on an already-oriented RGB preview image.
    pub fn detect_faces(&mut self, img: &DynamicImage) -> Result<Vec<DetectedFace>, FaceError> {
        let (orig_w, orig_h) = img.dimensions();
        if orig_w == 0 || orig_h == 0 {
            return Ok(Vec::new());
        }

        let input_sz = YUNET_INPUT_SIZE;
        let scale = (input_sz as f64 / orig_w.max(orig_h) as f64).min(1.0);
        let resized_w = ((orig_w as f64 * scale).round() as u32).clamp(1, input_sz as u32);
        let resized_h = ((orig_h as f64 * scale).round() as u32).clamp(1, input_sz as u32);
        let actual_scale_x = resized_w as f64 / orig_w as f64;
        let actual_scale_y = resized_h as f64 / orig_h as f64;

        let rgb = if resized_w == orig_w && resized_h == orig_h {
            img.to_rgb8()
        } else {
            img.resize_exact(resized_w, resized_h, FilterType::Triangle)
                .to_rgb8()
        };

        // YuNet expects NCHW [1, 3, H, W] float32 in BGR order (0..255), top-left letterboxed
        let plane = input_sz * input_sz;
        let mut input_data = vec![0.0f32; 3 * plane];
        let raw = rgb.as_raw();
        let rw = resized_w as usize;
        let rh = resized_h as usize;
        for y in 0..rh {
            let src_row = y * rw * 3;
            let dst_row = y * input_sz;
            for x in 0..rw {
                let s = src_row + x * 3;
                let d = dst_row + x;
                // BGR order
                input_data[d] = raw[s + 2] as f32;
                input_data[plane + d] = raw[s + 1] as f32;
                input_data[2 * plane + d] = raw[s] as f32;
            }
        }

        let input_tensor = Tensor::from_array(([1usize, 3, input_sz, input_sz], input_data))
            .map_err(|e| FaceError::Ort(e.to_string()))?;
        let outputs = self
            .yunet
            .run(ort::inputs!["input" => input_tensor])
            .map_err(|e| FaceError::Ort(e.to_string()))?;

        let mut candidates: Vec<DetectedFace> = Vec::new();
        for stride in [8usize, 16, 32] {
            let cols = input_sz / stride;
            let rows = input_sz / stride;

            let cls_name = format!("cls_{}", stride);
            let obj_name = format!("obj_{}", stride);
            let bbox_name = format!("bbox_{}", stride);
            let kps_name = format!("kps_{}", stride);

            let (_, cls) = outputs
                .get(cls_name.as_str())
                .ok_or_else(|| FaceError::Ort(format!("Missing YuNet output {}", cls_name)))?
                .try_extract_tensor::<f32>()
                .map_err(|e| FaceError::Ort(e.to_string()))?;
            let (_, obj) = outputs
                .get(obj_name.as_str())
                .ok_or_else(|| FaceError::Ort(format!("Missing YuNet output {}", obj_name)))?
                .try_extract_tensor::<f32>()
                .map_err(|e| FaceError::Ort(e.to_string()))?;
            let (_, bbox) = outputs
                .get(bbox_name.as_str())
                .ok_or_else(|| FaceError::Ort(format!("Missing YuNet output {}", bbox_name)))?
                .try_extract_tensor::<f32>()
                .map_err(|e| FaceError::Ort(e.to_string()))?;
            let (_, kps) = outputs
                .get(kps_name.as_str())
                .ok_or_else(|| FaceError::Ort(format!("Missing YuNet output {}", kps_name)))?
                .try_extract_tensor::<f32>()
                .map_err(|e| FaceError::Ort(e.to_string()))?;

            let s_f = stride as f64;
            let total_cells = rows * cols;
            for idx in 0..total_cells {
                let c_score = cls.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
                let o_score = obj.get(idx).copied().unwrap_or(0.0).clamp(0.0, 1.0);
                let score = (c_score * o_score).sqrt();
                if score < YUNET_SCORE_THRESHOLD {
                    continue;
                }

                let row = (idx / cols) as f64;
                let col = (idx % cols) as f64;

                let b_base = idx * 4;
                let cx = (col + bbox[b_base] as f64) * s_f;
                let cy = (row + bbox[b_base + 1] as f64) * s_f;
                let bw = (bbox[b_base + 2] as f64).exp() * s_f;
                let bh = (bbox[b_base + 3] as f64).exp() * s_f;

                let x1_px = ((cx - bw * 0.5) / actual_scale_x).clamp(0.0, orig_w as f64);
                let y1_px = ((cy - bh * 0.5) / actual_scale_y).clamp(0.0, orig_h as f64);
                let x2_px = ((cx + bw * 0.5) / actual_scale_x).clamp(0.0, orig_w as f64);
                let y2_px = ((cy + bh * 0.5) / actual_scale_y).clamp(0.0, orig_h as f64);
                let w_px = x2_px - x1_px;
                let h_px = y2_px - y1_px;
                if w_px < 12.0 || h_px < 12.0 {
                    continue;
                }

                let k_base = idx * 10;
                let mut landmarks_px = [(0.0f64, 0.0f64); 5];
                for k in 0..5 {
                    let lx = ((col + kps[k_base + k * 2] as f64) * s_f) / actual_scale_x;
                    let ly = ((row + kps[k_base + k * 2 + 1] as f64) * s_f) / actual_scale_y;
                    landmarks_px[k] = (lx, ly);
                }

                candidates.push(DetectedFace {
                    x: (x1_px / orig_w as f64).clamp(0.0, 1.0),
                    y: (y1_px / orig_h as f64).clamp(0.0, 1.0),
                    w: (w_px / orig_w as f64).clamp(0.0, 1.0),
                    h: (h_px / orig_h as f64).clamp(0.0, 1.0),
                    score,
                    landmarks_px,
                });
            }
        }

        // Greedy Non-Maximum Suppression (highest score first)
        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut kept: Vec<DetectedFace> = Vec::new();
        for cand in candidates {
            let suppressed = kept.iter().any(|k| {
                box_iou((cand.x, cand.y, cand.w, cand.h), (k.x, k.y, k.w, k.h))
                    > YUNET_NMS_IOU_THRESHOLD as f64
            });
            if !suppressed {
                kept.push(cand);
            }
        }
        Ok(kept)
    }

    /// Compute 128-dim L2-normalized SFace embedding from a 5-point aligned 112x112 crop.
    pub fn embed_aligned(
        &mut self,
        rgb: &RgbImage,
        landmarks_px: &[(f64, f64); 5],
    ) -> Result<Vec<f32>, FaceError> {
        let tensor_data = warp_align_112_bgr(rgb, landmarks_px);
        self.run_sface_tensor(tensor_data)
    }

    /// Fallback SFace embedding from a normalised bounding box (used when seeding an imported
    /// XMP/MS-Photo box that did not overlap a YuNet detection).
    pub fn embed_from_box(
        &mut self,
        rgb: &RgbImage,
        norm_box: (f64, f64, f64, f64),
    ) -> Result<Vec<f32>, FaceError> {
        let w = rgb.width() as f64;
        let h = rgb.height() as f64;
        let cx = (norm_box.0 + norm_box.2 * 0.5) * w;
        let cy = (norm_box.1 + norm_box.3 * 0.5) * h;
        let side = (norm_box.2 * w).max(norm_box.3 * h) * 1.15;
        let x1 = (cx - side * 0.5).floor().clamp(0.0, (w - 1.0).max(0.0)) as u32;
        let y1 = (cy - side * 0.5).floor().clamp(0.0, (h - 1.0).max(0.0)) as u32;
        let cw = (side.ceil() as u32).clamp(1, rgb.width().saturating_sub(x1).max(1));
        let ch = (side.ceil() as u32).clamp(1, rgb.height().saturating_sub(y1).max(1));

        let crop = image::imageops::crop_imm(rgb, x1, y1, cw, ch).to_image();
        let resized = image::imageops::resize(&crop, 112, 112, FilterType::Triangle);
        let plane = 112 * 112;
        let mut data = vec![0.0f32; 3 * plane];
        let raw = resized.as_raw();
        for i in 0..plane {
            let s = i * 3;
            data[i] = raw[s + 2] as f32;
            data[plane + i] = raw[s + 1] as f32;
            data[2 * plane + i] = raw[s] as f32;
        }
        self.run_sface_tensor(data)
    }

    fn run_sface_tensor(&mut self, data: Vec<f32>) -> Result<Vec<f32>, FaceError> {
        let input_tensor = Tensor::from_array(([1usize, 3, 112, 112], data))
            .map_err(|e| FaceError::Ort(e.to_string()))?;
        let outputs = self
            .sface
            .run(ort::inputs!["data" => input_tensor])
            .map_err(|e| FaceError::Ort(e.to_string()))?;
        let mut emb = if let Some(v) = outputs.get("fc1") {
            v.try_extract_tensor::<f32>()
                .map_err(|e| FaceError::Ort(e.to_string()))?
                .1
                .to_vec()
        } else if let Some((_, v)) = outputs.iter().next() {
            v.try_extract_tensor::<f32>()
                .map_err(|e| FaceError::Ort(e.to_string()))?
                .1
                .to_vec()
        } else {
            return Err(FaceError::Ort("Missing SFace output tensor".to_string()));
        };
        l2_normalize(&mut emb);
        Ok(emb)
    }
}

/// Closed-form 2D similarity transform (Umeyama without reflection) aligning 5 facial landmarks
/// to SFace's canonical 112x112 coordinates, returning NCHW [1, 3, 112, 112] BGR float32 data.
fn warp_align_112_bgr(rgb: &RgbImage, src_pts: &[(f64, f64); 5]) -> Vec<f32> {
    let mut mean_sx = 0.0;
    let mut mean_sy = 0.0;
    let mut mean_dx = 0.0;
    let mut mean_dy = 0.0;
    for i in 0..5 {
        mean_sx += src_pts[i].0;
        mean_sy += src_pts[i].1;
        mean_dx += SFACE_REF_LANDMARKS[i].0;
        mean_dy += SFACE_REF_LANDMARKS[i].1;
    }
    mean_sx /= 5.0;
    mean_sy /= 5.0;
    mean_dx /= 5.0;
    mean_dy /= 5.0;

    let mut denom = 0.0;
    let mut num_a = 0.0;
    let mut num_b = 0.0;
    for i in 0..5 {
        let sx = src_pts[i].0 - mean_sx;
        let sy = src_pts[i].1 - mean_sy;
        let dx = SFACE_REF_LANDMARKS[i].0 - mean_dx;
        let dy = SFACE_REF_LANDMARKS[i].1 - mean_dy;
        denom += sx * sx + sy * sy;
        num_a += sx * dx + sy * dy;
        num_b += sx * dy - sy * dx;
    }

    let (a, b, tx, ty) = if denom > 1e-9 {
        let a = num_a / denom;
        let b = num_b / denom;
        let tx = mean_dx - (a * mean_sx - b * mean_sy);
        let ty = mean_dy - (b * mean_sx + a * mean_sy);
        (a, b, tx, ty)
    } else {
        (1.0, 0.0, 0.0, 0.0)
    };

    let det = (a * a + b * b).max(1e-9);
    let w = rgb.width() as i32;
    let h = rgb.height() as i32;
    let raw = rgb.as_raw();
    let stride = (w as usize) * 3;
    let plane = 112 * 112;
    let mut out = vec![0.0f32; 3 * plane];

    for dy in 0..112usize {
        let uy = dy as f64 - ty;
        let dst_row = dy * 112;
        for dx in 0..112usize {
            let ux = dx as f64 - tx;
            let sx = (a * ux + b * uy) / det;
            let sy = (-b * ux + a * uy) / det;

            let x0 = sx.floor() as i32;
            let y0 = sy.floor() as i32;
            if x0 < -1 || y0 < -1 || x0 >= w || y0 >= h {
                continue;
            }
            let fx = (sx - x0 as f64) as f32;
            let fy = (sy - y0 as f64) as f32;

            let cx0 = x0.clamp(0, w - 1) as usize;
            let cy0 = y0.clamp(0, h - 1) as usize;
            let cx1 = (x0 + 1).clamp(0, w - 1) as usize;
            let cy1 = (y0 + 1).clamp(0, h - 1) as usize;

            let p00 = cy0 * stride + cx0 * 3;
            let p10 = cy0 * stride + cx1 * 3;
            let p01 = cy1 * stride + cx0 * 3;
            let p11 = cy1 * stride + cx1 * 3;

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let r = raw[p00] as f32 * w00
                + raw[p10] as f32 * w10
                + raw[p01] as f32 * w01
                + raw[p11] as f32 * w11;
            let g = raw[p00 + 1] as f32 * w00
                + raw[p10 + 1] as f32 * w10
                + raw[p01 + 1] as f32 * w01
                + raw[p11 + 1] as f32 * w11;
            let bl = raw[p00 + 2] as f32 * w00
                + raw[p10 + 2] as f32 * w10
                + raw[p01 + 2] as f32 * w01
                + raw[p11 + 2] as f32 * w11;

            let d = dst_row + dx;
            // BGR order for SFace
            out[d] = bl;
            out[plane + d] = g;
            out[2 * plane + d] = r;
        }
    }
    out
}

#[derive(Debug, Clone)]
struct ExistingFaceRow {
    id: i64,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    has_embedding: bool,
}

#[derive(Debug, Clone)]
struct PhotoWorkItem {
    media_id: i64,
    preview_path: PathBuf,
    existing_faces: Vec<ExistingFaceRow>,
}

#[derive(Debug)]
struct PhotoFaceOutcome {
    media_id: i64,
    seeded_updates: Vec<(i64, Vec<u8>)>,
    new_faces: Vec<(f64, f64, f64, f64, f32, Vec<u8>)>,
}

/// Match every unassigned/suggested face against ALL known confirmed example embeddings per person
/// using nearest-example cosine similarity (NOT just a single centroid average), strictly excluding
/// any `(face_id, person_id)` pair stored in `face_rejections`.
/// Returns `(suggestions_made, unknown_clusters_count)`.
pub fn rematch_and_cluster_faces(db: &FolioDb, threshold: f64) -> Result<(usize, usize), FaceError> {
    let mut conn = db.connect()?;

    // 1. Load all confirmed example embeddings per person
    let mut examples_by_person: HashMap<i64, Vec<Vec<f32>>> = HashMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT person_id, embedding_blob
             FROM face_regions
             WHERE status = 'confirmed' AND person_id IS NOT NULL AND embedding_blob IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        for row in rows {
            let (pid, blob) = row?;
            if let Some(emb) = blob_to_embedding(&blob) {
                examples_by_person.entry(pid).or_default().push(emb);
            }
        }
    }

    // 2. Load all explicit per-person rejections
    let mut rejected_pairs: HashSet<(i64, i64)> = HashSet::new();
    {
        let mut stmt = conn.prepare("SELECT face_id, person_id FROM face_rejections")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            rejected_pairs.insert(row?);
        }
    }

    // 3. Load candidate unassigned / suggested faces with embeddings
    let mut candidates: Vec<(i64, Vec<f32>)> = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, embedding_blob
             FROM face_regions
             WHERE status IN ('unassigned', 'suggested') AND embedding_blob IS NOT NULL
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        for row in rows {
            let (fid, blob) = row?;
            if let Some(emb) = blob_to_embedding(&blob) {
                candidates.push((fid, emb));
            }
        }
    }

    let mut suggested_updates: Vec<(i64, i64, f64)> = Vec::new();
    let mut unknown_faces: Vec<(i64, Vec<f32>)> = Vec::new();

    for (face_id, emb) in candidates {
        let mut best_person: Option<i64> = None;
        let mut best_score = -1.0f64;

        for (&pid, person_embs) in &examples_by_person {
            if rejected_pairs.contains(&(face_id, pid)) {
                continue;
            }
            // Nearest-example similarity across all confirmed examples of this person
            let mut max_sim = -1.0f64;
            for ex in person_embs {
                let s = cosine_similarity(&emb, ex);
                if s > max_sim {
                    max_sim = s;
                }
            }
            if max_sim > best_score {
                best_score = max_sim;
                best_person = Some(pid);
            }
        }

        if let Some(pid) = best_person {
            if best_score >= threshold {
                suggested_updates.push((face_id, pid, best_score));
                continue;
            }
        }
        unknown_faces.push((face_id, emb));
    }

    // 4. Cluster unknown faces (greedy seed + mean-verification to prevent chaining drift)
    let mut cluster_members: Vec<(Vec<usize>, Vec<f32>)> = Vec::new();
    for (idx, (_, emb)) in unknown_faces.iter().enumerate() {
        let mut best_cluster: Option<usize> = None;
        let mut best_sim = UNKNOWN_CLUSTER_THRESHOLD;
        for (c_idx, (members, centroid)) in cluster_members.iter().enumerate() {
            let sim_centroid = cosine_similarity(emb, centroid);
            if sim_centroid >= best_sim {
                // Also verify nearest member to keep clusters tight
                let mut nearest = -1.0f64;
                for &m_idx in members.iter().take(12) {
                    let s = cosine_similarity(emb, &unknown_faces[m_idx].1);
                    if s > nearest {
                        nearest = s;
                    }
                }
                if nearest >= UNKNOWN_CLUSTER_THRESHOLD {
                    best_sim = sim_centroid;
                    best_cluster = Some(c_idx);
                }
            }
        }
        if let Some(c_idx) = best_cluster {
            let (members, centroid) = &mut cluster_members[c_idx];
            let old_n = members.len() as f32;
            members.push(idx);
            let new_n = members.len() as f32;
            for (c_v, &e_v) in centroid.iter_mut().zip(emb.iter()) {
                *c_v = (*c_v * old_n + e_v) / new_n;
            }
            l2_normalize(centroid);
        } else {
            cluster_members.push((vec![idx], emb.clone()));
        }
    }

    // Sort clusters largest-first so Cluster #1 is the biggest unknown person group
    cluster_members.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

    let suggestions_made = suggested_updates.len();
    let multi_clusters_count = cluster_members.len();

    let tx = conn.transaction()?;
    {
        let mut upd_sugg = tx.prepare(
            "UPDATE face_regions
             SET status = 'suggested', suggested_person_id = ?1, confidence = ?2, cluster_id = NULL,
                 updated_at = datetime('now')
             WHERE id = ?3",
        )?;
        for (fid, pid, score) in suggested_updates {
            upd_sugg.execute(params![pid, score, fid])?;
        }

        let mut upd_unk = tx.prepare(
            "UPDATE face_regions
             SET status = 'unassigned', suggested_person_id = NULL, confidence = 0.0, cluster_id = ?1,
                 updated_at = datetime('now')
             WHERE id = ?2",
        )?;
        for (c_num, (members, _)) in cluster_members.iter().enumerate() {
            let cid = (c_num as i64) + 1;
            for &idx in members {
                upd_unk.execute(params![cid, unknown_faces[idx].0])?;
            }
        }
    }
    tx.commit()?;

    Ok((suggestions_made, multi_clusters_count))
}

/// Run the background pausable/resumable face detection + seeding + matching + clustering pipeline.
/// Processes only photos with ready 1024px previews whose `faces_scanned_model != FACE_MODEL_VERSION`
/// OR that have imported/confirmed faces missing `embedding_blob`.
pub fn run_face_pipeline<F>(
    db: &FolioDb,
    pause_flag: Arc<AtomicBool>,
    threshold: f64,
    mut on_progress: F,
) -> Result<FaceScanProgress, FaceError>
where
    F: FnMut(FaceScanProgress),
{
    let t_start = Instant::now();
    let status = get_face_model_status(&db.models_dir);
    if !status.ready {
        on_progress(FaceScanProgress {
            phase: "downloading_models".to_string(),
            scanned: 0,
            total: 0,
            faces_found: 0,
            seeded_embeddings: 0,
            suggestions_made: 0,
            unknown_clusters: 0,
            photos_per_sec: 0.0,
            paused: false,
            running: true,
            done: false,
            model_version: FACE_MODEL_VERSION.to_string(),
            error: None,
        });
    }
    let (yunet_path, sface_path) = ensure_models_downloaded(&db.models_dir)?;

    // Gather pending photos (ready 1024px preview + either unscanned for this model OR missing seed embeddings)
    let work_items: Vec<PhotoWorkItem> = {
        let conn = db.connect()?;
        let mut stmt = conn.prepare(
            "SELECT m.id, m.thumb_file
             FROM media m
             WHERE m.media_type = 'photo'
               AND m.is_live_companion = 0
               AND m.thumb_ready = 1
               AND m.thumb_file != ''
               AND (
                   COALESCE(m.faces_scanned_model, '') != ?1
                   OR EXISTS (
                       SELECT 1 FROM face_regions fr
                       WHERE fr.media_id = m.id
                         AND fr.status = 'confirmed'
                         AND fr.embedding_blob IS NULL
                   )
               )
             ORDER BY m.taken_at DESC, m.id DESC",
        )?;
        let raw_photos: Vec<(i64, String)> = stmt
            .query_map(params![FACE_MODEL_VERSION], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<Result<_, _>>()?;

        let mut face_stmt = conn.prepare(
            "SELECT id, x, y, w, h, (embedding_blob IS NOT NULL)
             FROM face_regions
             WHERE media_id = ?1",
        )?;

        let mut items = Vec::with_capacity(raw_photos.len());
        for (mid, thumb_file) in raw_photos {
            let preview_path = db.thumb_1024_dir.join(&thumb_file);
            if !preview_path.is_file() {
                continue;
            }
            let existing_faces: Vec<ExistingFaceRow> = face_stmt
                .query_map(params![mid], |r| {
                    Ok(ExistingFaceRow {
                        id: r.get(0)?,
                        x: r.get(1)?,
                        y: r.get(2)?,
                        w: r.get(3)?,
                        h: r.get(4)?,
                        has_embedding: r.get::<_, i64>(5)? != 0,
                    })
                })?
                .collect::<Result<_, _>>()?;
            items.push(PhotoWorkItem {
                media_id: mid,
                preview_path,
                existing_faces,
            });
        }
        items
    };

    let total = work_items.len();
    if total == 0 {
        let (sugg, clusters) = rematch_and_cluster_faces(db, threshold)?;
        let done_prog = FaceScanProgress {
            phase: "complete".to_string(),
            scanned: 0,
            total: 0,
            faces_found: 0,
            seeded_embeddings: 0,
            suggestions_made: sugg,
            unknown_clusters: clusters,
            photos_per_sec: 0.0,
            paused: false,
            running: false,
            done: true,
            model_version: FACE_MODEL_VERSION.to_string(),
            error: None,
        };
        on_progress(done_prog.clone());
        return Ok(done_prog);
    }

    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let worker_threads = cpus.saturating_sub(1).clamp(1, 8).min(total.max(1));
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(worker_threads)
        .build()
        .map_err(|e| FaceError::Ort(e.to_string()))?;

    // Load ONNX Runtime sessions ONCE per worker thread (reused across all chunks; surfaces errors immediately)
    let mut engines: Vec<FaceWorkerEngine> = (0..worker_threads)
        .map(|_| FaceWorkerEngine::load(&yunet_path, &sface_path, 1))
        .collect::<Result<Vec<_>, _>>()?;

    let mut scanned = 0usize;
    let mut faces_found = 0usize;
    let mut seeded_embeddings = 0usize;
    let mut paused = false;

    on_progress(FaceScanProgress {
        phase: "scanning".to_string(),
        scanned: 0,
        total,
        faces_found: 0,
        seeded_embeddings: 0,
        suggestions_made: 0,
        unknown_clusters: 0,
        photos_per_sec: 0.0,
        paused: false,
        running: true,
        done: false,
        model_version: FACE_MODEL_VERSION.to_string(),
        error: None,
    });

    // Process in chunks so pause requests respond quickly and progress commits incrementally
    let chunk_size = (worker_threads * 4).max(16);
    for chunk in work_items.chunks(chunk_size) {
        if pause_flag.load(Ordering::Relaxed) {
            paused = true;
            break;
        }

        let per_worker = (chunk.len() + worker_threads - 1) / worker_threads;
        let sub_chunks: Vec<&[PhotoWorkItem]> = chunk.chunks(per_worker.max(1)).collect();
        let active_workers = sub_chunks.len();

        let nested_outcomes: Result<Vec<Vec<PhotoFaceOutcome>>, FaceError> = pool.install(|| {
            engines[..active_workers]
                .par_iter_mut()
                .zip(sub_chunks.par_iter())
                .map(|(engine, slice)| {
                    let mut local_out = Vec::with_capacity(slice.len());
                    for item in *slice {
                        let mut outcome = PhotoFaceOutcome {
                            media_id: item.media_id,
                            seeded_updates: Vec::new(),
                            new_faces: Vec::new(),
                        };
                        let Ok(img) = image::open(&item.preview_path) else {
                            local_out.push(outcome);
                            continue;
                        };
                        let rgb = img.to_rgb8();
                        let detected = engine.detect_faces(&img)?;

                        // 1. Seed any imported/confirmed face lacking an embedding, preferring
                        //    landmark-aligned embedding if YuNet overlaps it (IoU > 0.5).
                        for existing in &item.existing_faces {
                            if existing.has_embedding {
                                continue;
                            }
                            let best_det = detected
                                .iter()
                                .map(|d| {
                                    (
                                        d,
                                        box_iou(
                                            (existing.x, existing.y, existing.w, existing.h),
                                            (d.x, d.y, d.w, d.h),
                                        ),
                                    )
                                })
                                .filter(|(_, iou)| *iou > IMPORTED_OVERLAP_IOU_THRESHOLD)
                                .max_by(|a, b| {
                                    a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)
                                });

                            let emb = if let Some((det, _)) = best_det {
                                engine.embed_aligned(&rgb, &det.landmarks_px)?
                            } else {
                                engine.embed_from_box(&rgb, (existing.x, existing.y, existing.w, existing.h))?
                            };
                            outcome
                                .seeded_updates
                                .push((existing.id, embedding_to_blob(&emb)));
                        }

                        // 2. Insert newly detected faces that do NOT overlap any existing face (IoU > 0.5)
                        for det in detected {
                            let overlaps_existing = overlaps_existing_face(
                                (det.x, det.y, det.w, det.h),
                                item.existing_faces.iter().map(|ex| (ex.x, ex.y, ex.w, ex.h)),
                            );
                            if overlaps_existing {
                                continue;
                            }
                            let emb = engine.embed_aligned(&rgb, &det.landmarks_px)?;
                            outcome.new_faces.push((
                                det.x,
                                det.y,
                                det.w,
                                det.h,
                                det.score,
                                embedding_to_blob(&emb),
                            ));
                        }

                        local_out.push(outcome);
                    }
                    Ok(local_out)
                })
                .collect()
        });
        let outcomes: Vec<PhotoFaceOutcome> = nested_outcomes?.into_iter().flatten().collect();

        // Commit chunk atomically into SQLite WAL
        let mut conn = db.connect()?;
        let tx = conn.transaction()?;
        {
            let mut upd_seed = tx.prepare(
                "UPDATE face_regions SET embedding_blob = ?1, updated_at = datetime('now') WHERE id = ?2",
            )?;
            let mut ins_face = tx.prepare(
                "INSERT INTO face_regions (
                    media_id, person_id, suggested_person_id, status, confidence, detection_score,
                    x, y, w, h, embedding_blob, source, updated_at
                 ) VALUES (?1, NULL, NULL, 'unassigned', 0.0, ?2, ?3, ?4, ?5, ?6, ?7, 'local_onnx', datetime('now'))",
            )?;
            let mut mark_scanned = tx.prepare(
                "UPDATE media SET faces_scanned_model = ?1, faces_scanned_at = datetime('now') WHERE id = ?2",
            )?;

            for out in outcomes {
                for (fid, blob) in out.seeded_updates {
                    upd_seed.execute(params![blob, fid])?;
                    seeded_embeddings += 1;
                }
                for (x, y, w, h, score, blob) in out.new_faces {
                    ins_face.execute(params![out.media_id, score as f64, x, y, w, h, blob])?;
                    faces_found += 1;
                }
                mark_scanned.execute(params![FACE_MODEL_VERSION, out.media_id])?;
                scanned += 1;
            }
        }
        tx.commit()?;

        let elapsed = t_start.elapsed().as_secs_f64().max(0.001);
        on_progress(FaceScanProgress {
            phase: "scanning".to_string(),
            scanned,
            total,
            faces_found,
            seeded_embeddings,
            suggestions_made: 0,
            unknown_clusters: 0,
            photos_per_sec: (scanned as f64 / elapsed * 10.0).round() / 10.0,
            paused: false,
            running: true,
            done: false,
            model_version: FACE_MODEL_VERSION.to_string(),
            error: None,
        });
    }

    // Run matching + clustering over all embeddings accumulated so far
    on_progress(FaceScanProgress {
        phase: "matching".to_string(),
        scanned,
        total,
        faces_found,
        seeded_embeddings,
        suggestions_made: 0,
        unknown_clusters: 0,
        photos_per_sec: (scanned as f64 / t_start.elapsed().as_secs_f64().max(0.001) * 10.0)
            .round()
            / 10.0,
        paused,
        running: !paused,
        done: false,
        model_version: FACE_MODEL_VERSION.to_string(),
        error: None,
    });

    let (suggestions_made, unknown_clusters) = rematch_and_cluster_faces(db, threshold)?;
    let elapsed = t_start.elapsed().as_secs_f64().max(0.001);
    let final_prog = FaceScanProgress {
        phase: if paused { "paused" } else { "complete" }.to_string(),
        scanned,
        total,
        faces_found,
        seeded_embeddings,
        suggestions_made,
        unknown_clusters,
        photos_per_sec: (scanned as f64 / elapsed * 10.0).round() / 10.0,
        paused,
        running: false,
        done: !paused,
        model_version: FACE_MODEL_VERSION.to_string(),
        error: None,
    };
    on_progress(final_prog.clone());
    Ok(final_prog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_roundtrip_and_cosine_and_iou() {
        let mut emb = vec![0.0f32; 128];
        emb[0] = 3.0;
        emb[1] = 4.0;
        l2_normalize(&mut emb);
        let blob = embedding_to_blob(&emb);
        assert_eq!(blob.len(), 512);
        let decoded = blob_to_embedding(&blob).unwrap();
        assert!((cosine_similarity(&emb, &decoded) - 1.0).abs() < 1e-6);

        let iou_same = box_iou((0.2, 0.2, 0.4, 0.4), (0.2, 0.2, 0.4, 0.4));
        assert!((iou_same - 1.0).abs() < 1e-6);
        let iou_overlap = box_iou((0.2, 0.2, 0.4, 0.4), (0.25, 0.2, 0.4, 0.4));
        assert!(iou_overlap > 0.5);
        let iou_disjoint = box_iou((0.0, 0.0, 0.1, 0.1), (0.5, 0.5, 0.2, 0.2));
        assert_eq!(iou_disjoint, 0.0);
    }

    #[test]
    fn imported_faces_win_when_iou_exceeds_half() {
        let imported = [(0.20, 0.20, 0.40, 0.40)];
        // Nearly identical box (IoU ~ 0.78): detection is dropped, imported tag wins.
        assert!(overlaps_existing_face((0.25, 0.20, 0.40, 0.40), imported));
        // Shifted so IoU is well below 0.5: detection is kept as a new face.
        assert!(!overlaps_existing_face((0.50, 0.20, 0.40, 0.40), imported));
        // No existing faces: nothing to overlap.
        assert!(!overlaps_existing_face((0.1, 0.1, 0.2, 0.2), std::iter::empty()));
    }
}
