export type MediaType = 'photo' | 'video';
export type MediaFormat = 'JPG' | 'HEIC' | 'PNG' | 'MP4' | 'MOV';

export interface WatchedRoot {
  id: number;
  path: string;
  label: string;
  is_offline: boolean;
  created_at: string;
  last_scanned_at: string | null;
  media_count: number;
}

export interface FolderNode {
  id: number;
  root_id: number;
  rel_path: string;
  name: string;
  parent_id: number | null;
  is_offline: boolean;
  media_count: number;
  children?: FolderNode[];
}

export interface TagNode {
  id: number;
  name: string;
  parent_id: number | null;
  full_path: string;
  media_count: number;
  children?: TagNode[];
}

export interface PersonItem {
  id: number;
  name: string;
  cover_face_id: number | null;
  cover_media_id: number | null;
  cover_thumb_url: string | null;
  cover_box: { x: number; y: number; w: number; h: number } | null;
  media_count: number;
}

export interface FaceRegion {
  id: number;
  media_id: number;
  person_id: number | null;
  person_name: string | null;
  suggested_person_id: number | null;
  suggested_person_name: string | null;
  status: 'confirmed' | 'suggested' | 'unassigned' | 'rejected';
  confidence: number;
  detection_score: number;
  cluster_id: number | null;
  x: number;
  y: number;
  w: number;
  h: number;
  source: 'xmp_mwg' | 'ms_photo' | 'local_onnx' | 'manual';
  media_filename?: string;
  media_thumb_url?: string;
  media_url?: string;
  media_taken_at?: string | null;
}

export interface FaceCluster {
  clusterId: number;
  faceCount: number;
  faces: FaceRegion[];
}

export interface FaceModelStatus {
  ready: boolean;
  modelVersion: string;
  modelsDir: string;
  yunetReady: boolean;
  sfaceReady: boolean;
  yunetLicense: string;
  sfaceLicense: string;
}

export interface FaceScanProgress {
  phase: string;
  scanned: number;
  total: number;
  facesFound: number;
  seededEmbeddings: number;
  suggestionsMade: number;
  unknownClusters: number;
  photosPerSec: number;
  paused: boolean;
  running: boolean;
  done: boolean;
  modelVersion: string;
  error: string | null;
}

export interface MediaItem {
  id: number;
  content_hash: string;
  folder_id: number;
  folder_path: string;
  root_label: string;
  rel_path: string;
  source_file: string;
  filename: string;
  format: MediaFormat;
  media_type: MediaType;
  file_size: number;
  width: number;
  height: number;
  duration_sec: number | null;
  orientation: number;
  video_rotation: number;
  video_codec: string | null;
  is_hdr: boolean;
  taken_at: string;
  taken_at_utc: string | null;
  taken_tz_offset: string | null;
  camera_make: string | null;
  camera_model: string | null;
  lens_model: string | null;
  focal_length: string | null;
  aperture: string | null;
  shutter_speed: string | null;
  iso: number | null;
  lat: number | null;
  lon: number | null;
  location_name: string | null;
  rating: number;
  is_offline: boolean;
  is_missing: boolean;
  thumb_ready: boolean;
  is_live_photo: boolean;
  is_motion_photo: boolean;
  thumb_url: string;
  preview_url: string;
  full_preview_url: string;
  media_url: string;
  h264_url: string;
  motion_url: string | null;
  tags: { id: number; name: string; full_path: string }[];
  faces: FaceRegion[];
}

export interface MediaFilter {
  q: string;
  folderId: number | null;
  tagId: number | null;
  personId: number | null;
  minRating: number;
  mediaType: 'all' | 'photo' | 'video';
  format: 'all' | 'JPG' | 'HEIC' | 'PNG' | 'MP4' | 'MOV';
  gps: 'all' | 'has_gps' | 'no_gps';
  missingOnly: boolean;
  hiddenOnly?: boolean;
  dateFrom: string;
  dateTo: string;
  sortBy: 'taken_desc' | 'taken_asc' | 'rating_desc' | 'name_asc';
  limit?: number;
  offset?: number;
}

export interface RescanResult {
  added: number;
  updated: number;
  moved: number;
  offline: number;
  missing: number;
  deleted: number;
  unchanged: number;
  livePhotosPaired: number;
  motionPhotosDetected: number;
  importedTags: number;
  importedRatings: number;
  importedFaces: number;
  durationMs: number;
  scannedAt: string;
}

export interface ScanProgress {
  rootId: number;
  rootLabel: string;
  phase: string;
  scanned: number;
  total: number;
  added: number;
  moved: number;
  unchanged: number;
  offline: number;
  currentFile: string;
  done: boolean;
}

export interface ThumbProgress {
  completed: number;
  total: number;
  succeeded: number;
  failed: number;
  mediaId: number | null;
  thumbUrl: string | null;
  previewUrl: string | null;
  done: boolean;
}

export interface GeoCluster {
  id: string;
  lat: number;
  lon: number;
  count: number;
  mediaIds: number[];
  coverThumbUrl: string;
  label: string;
}

export interface LibraryStats {
  totalMedia: number;
  photosCount: number;
  videosCount: number;
  hasGpsCount: number;
  noGpsCount: number;
  offlineCount: number;
  missingCount: number;
  hiddenCount?: number;
  livePhotosCount: number;
  motionPhotosCount: number;
  pendingThumbsCount: number;
  pendingFaceScanCount: number;
  pendingFacesCount: number;
  unknownClustersCount: number;
  peopleCount: number;
  tagsCount: number;
  cachedTilesCount: number;
  thumbCacheKb: number;
  dbSizeKb: number;
}

export type ActiveScreen = 'library' | 'map' | 'people' | 'faces';

export interface TimelineBucket {
  ym: string;
  count: number;
  offset: number;
}
