use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchedRoot {
    pub id: i64,
    pub path: String,
    pub label: String,
    pub is_offline: bool,
    pub created_at: String,
    pub last_scanned_at: Option<String>,
    pub media_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderNode {
    pub id: i64,
    pub root_id: i64,
    pub rel_path: String,
    pub name: String,
    pub parent_id: Option<i64>,
    pub is_offline: bool,
    pub media_count: i64,
    pub children: Vec<FolderNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagNode {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
    pub full_path: String,
    pub media_count: i64,
    pub children: Vec<TagNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonItem {
    pub id: i64,
    pub name: String,
    pub cover_face_id: Option<i64>,
    pub cover_media_id: Option<i64>,
    pub cover_thumb_url: Option<String>,
    pub cover_box: Option<FaceBox>,
    pub media_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceRegion {
    pub id: i64,
    pub media_id: i64,
    pub person_id: Option<i64>,
    pub person_name: Option<String>,
    pub suggested_person_id: Option<i64>,
    pub suggested_person_name: Option<String>,
    pub status: String,
    pub confidence: f64,
    pub detection_score: f64,
    pub cluster_id: Option<i64>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub source: String,
    pub media_filename: Option<String>,
    pub media_thumb_url: Option<String>,
    pub media_url: Option<String>,
    pub media_taken_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceCluster {
    pub cluster_id: i64,
    pub face_count: usize,
    pub faces: Vec<FaceRegion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceModelStatus {
    pub ready: bool,
    pub model_version: String,
    pub models_dir: String,
    pub yunet_ready: bool,
    pub sface_ready: bool,
    pub yunet_license: String,
    pub sface_license: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceScanProgress {
    pub phase: String,
    pub scanned: usize,
    pub total: usize,
    pub faces_found: usize,
    pub seeded_embeddings: usize,
    pub suggestions_made: usize,
    pub unknown_clusters: usize,
    pub photos_per_sec: f64,
    pub paused: bool,
    pub running: bool,
    pub done: bool,
    pub model_version: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaTagRef {
    pub id: i64,
    pub name: String,
    pub full_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: i64,
    pub content_hash: String,
    pub folder_id: i64,
    pub folder_path: String,
    pub root_label: String,
    pub rel_path: String,
    pub source_file: String,
    pub filename: String,
    pub format: String,
    pub media_type: String,
    pub file_size: i64,
    pub width: i64,
    pub height: i64,
    pub duration_sec: Option<f64>,
    pub orientation: i64,
    pub video_rotation: i64,
    pub video_codec: Option<String>,
    pub is_hdr: bool,
    pub taken_at: String,
    pub taken_at_utc: Option<String>,
    pub taken_tz_offset: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<i64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: Option<String>,
    pub rating: i64,
    pub is_offline: bool,
    pub is_missing: bool,
    pub thumb_ready: bool,
    pub is_live_photo: bool,
    pub is_motion_photo: bool,
    pub thumb_url: String,
    pub preview_url: String,
    pub full_preview_url: String,
    pub media_url: String,
    pub h264_url: String,
    pub motion_url: Option<String>,
    pub tags: Vec<MediaTagRef>,
    pub faces: Vec<FaceRegion>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaFilter {
    #[serde(default)]
    pub q: String,
    pub folder_id: Option<i64>,
    pub tag_id: Option<i64>,
    pub person_id: Option<i64>,
    #[serde(default)]
    pub min_rating: i64,
    #[serde(default = "default_all")]
    pub media_type: String,
    #[serde(default = "default_all")]
    pub format: String,
    #[serde(default = "default_all")]
    pub gps: String,
    #[serde(default)]
    pub missing_only: bool,
    /// false (default): hidden items are excluded everywhere; true: show ONLY hidden items.
    #[serde(default)]
    pub hidden_only: bool,
    #[serde(default)]
    pub date_from: String,
    #[serde(default)]
    pub date_to: String,
    #[serde(default = "default_sort")]
    pub sort_by: String,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

fn default_all() -> String {
    "all".to_string()
}

fn default_sort() -> String {
    "taken_desc".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaQueryResult {
    pub items: Vec<MediaItem>,
    pub total: usize,
    pub offset: usize,
    pub query_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RescanResult {
    pub added: usize,
    pub updated: usize,
    pub moved: usize,
    pub offline: usize,
    pub missing: usize,
    pub deleted: usize,
    pub unchanged: usize,
    pub live_photos_paired: usize,
    pub motion_photos_detected: usize,
    pub imported_tags: usize,
    pub imported_ratings: usize,
    pub imported_faces: usize,
    pub duration_ms: u64,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub root_id: i64,
    pub root_label: String,
    pub phase: String,
    pub scanned: usize,
    pub total: usize,
    pub added: usize,
    pub moved: usize,
    pub unchanged: usize,
    pub offline: usize,
    pub current_file: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbProgress {
    pub completed: usize,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub media_id: Option<i64>,
    pub thumb_url: Option<String>,
    pub preview_url: Option<String>,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentScanEntry {
    pub id: i64,
    pub root_label: String,
    pub started_at: String,
    pub finished_at: String,
    pub added_count: i64,
    pub moved_count: i64,
    pub deleted_count: i64,
    pub unchanged_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub total_media: i64,
    pub photos_count: i64,
    pub videos_count: i64,
    pub has_gps_count: i64,
    pub no_gps_count: i64,
    pub offline_count: i64,
    pub missing_count: i64,
    pub hidden_count: i64,
    pub live_photos_count: i64,
    pub motion_photos_count: i64,
    pub pending_thumbs_count: i64,
    pub pending_face_scan_count: i64,
    pub pending_faces_count: i64,
    pub unknown_clusters_count: i64,
    pub people_count: i64,
    pub tags_count: i64,
    pub cached_tiles_count: usize,
    pub thumb_cache_kb: u64,
    pub db_size_kb: u64,
}

/// One month of the timeline ruler: `ym` is "YYYY-MM", `offset` is the grid index of its first item.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBucket {
    pub ym: String,
    pub count: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub roots: Vec<WatchedRoot>,
    pub folders: Vec<FolderNode>,
    pub tags: Vec<TagNode>,
    pub people: Vec<PersonItem>,
    pub recent_scans: Vec<RecentScanEntry>,
    pub schema_sql: String,
    pub stats: LibraryStats,
    pub exiftool_available: bool,
    pub exiftool_path: Option<String>,
    pub ffmpeg_available: bool,
    pub ffmpeg_path: Option<String>,
    pub face_models: FaceModelStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpsAssignPayload {
    pub media_ids: Vec<i64>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub location_name: Option<String>,
    pub copy_from_media_id: Option<i64>,
    pub clear: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceDecisionPayload {
    pub action: String,
    pub person_id: Option<i64>,
    pub new_person_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceClusterActionPayload {
    pub cluster_id: i64,
    pub person_id: Option<i64>,
    pub new_person_name: Option<String>,
}
