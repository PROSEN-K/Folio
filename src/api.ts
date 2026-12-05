import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open as openNativeDialog } from '@tauri-apps/plugin-dialog';
import type {
  FaceCluster,
  FaceModelStatus,
  FaceRegion,
  FaceScanProgress,
  FolderNode,
  LibraryStats,
  MediaFilter,
  MediaItem,
  PersonItem,
  RescanResult,
  ScanProgress,
  TagNode,
  ThumbProgress,
  WatchedRoot,
  TimelineBucket,
} from './types';

export interface BootstrapResponse {
  roots: WatchedRoot[];
  folders: FolderNode[];
  tags: TagNode[];
  people: PersonItem[];
  recentScans: {
    id: number;
    root_label: string;
    started_at: string;
    finished_at: string;
    added_count: number;
    moved_count: number;
    deleted_count: number;
    unchanged_count: number;
  }[];
  schemaSql: string;
  stats: LibraryStats;
  exiftoolAvailable: boolean;
  exiftoolPath: string | null;
  ffmpegAvailable: boolean;
  ffmpegPath: string | null;
  faceModels: FaceModelStatus;
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function isWindowsWebView(): boolean {
  return typeof navigator !== 'undefined' && /Windows/i.test(navigator.userAgent);
}

/**
 * Normalize custom `folio://localhost/...` URLs for Windows WebView2
 * (which maps custom URI schemes to `http://<scheme>.localhost/...`).
 */
export function resolveFolioUrl(url: string): string {
  if (!url) return url;
  if (isWindowsWebView() && url.startsWith('folio://localhost/')) {
    return url.replace('folio://localhost/', 'http://folio.localhost/');
  }
  return url;
}

/**
 * Tile URL template for Leaflet. In Tauri desktop runtime, routes through the local
 * disk-cached Rust protocol (`folio://localhost/tile/{z}/{x}/{y}`). Outside Tauri
 * (browser preview), returns an inline SVG dark cartographic grid tile so no external
 * network requests fail.
 */
export function getTileUrlTemplate(): string {
  if (isTauriRuntime()) {
    return isWindowsWebView()
      ? 'http://folio.localhost/tile/{z}/{x}/{y}.png'
      : 'folio://localhost/tile/{z}/{x}/{y}.png';
  }
  return (
    'data:image/svg+xml,' +
    encodeURIComponent(
      '<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256"><rect width="256" height="256" fill="#13171F"/><path d="M0 0H256M0 0V256" stroke="#1F2531" stroke-width="0.6"/></svg>'
    )
  );
}

function normalizeMediaItem(item: MediaItem): MediaItem {
  return {
    ...item,
    thumb_url: resolveFolioUrl(item.thumb_url),
    preview_url: resolveFolioUrl(item.preview_url),
    full_preview_url: resolveFolioUrl(item.full_preview_url),
    media_url: resolveFolioUrl(item.media_url),
    h264_url: resolveFolioUrl(item.h264_url),
    motion_url: item.motion_url ? resolveFolioUrl(item.motion_url) : null,
    faces: (item.faces ?? []).map((f) => ({
      ...f,
      media_thumb_url: f.media_thumb_url ? resolveFolioUrl(f.media_thumb_url) : f.media_thumb_url,
      media_url: f.media_url ? resolveFolioUrl(f.media_url) : f.media_url,
    })),
  };
}

function normalizePerson(p: PersonItem): PersonItem {
  return {
    ...p,
    cover_thumb_url: p.cover_thumb_url ? resolveFolioUrl(p.cover_thumb_url) : null,
  };
}

const EMPTY_BOOTSTRAP: BootstrapResponse = {
  roots: [],
  folders: [],
  tags: [],
  people: [],
  recentScans: [],
  schemaSql:
    '-- Run Folio via `npm run tauri:dev` or the built desktop app to connect to local SQLite (WAL mode).',
  stats: {
    totalMedia: 0,
    photosCount: 0,
    videosCount: 0,
    hasGpsCount: 0,
    noGpsCount: 0,
    offlineCount: 0,
    missingCount: 0,
    livePhotosCount: 0,
    motionPhotosCount: 0,
    pendingThumbsCount: 0,
    pendingFaceScanCount: 0,
    pendingFacesCount: 0,
    unknownClustersCount: 0,
    peopleCount: 0,
    tagsCount: 0,
    cachedTilesCount: 0,
    thumbCacheKb: 0,
    dbSizeKb: 0,
  },
  exiftoolAvailable: false,
  exiftoolPath: null,
  ffmpegAvailable: false,
  ffmpegPath: null,
  faceModels: {
    ready: false,
    modelVersion: 'yunet-2023mar+sface-2021dec',
    modelsDir: '',
    yunetReady: false,
    sfaceReady: false,
    yunetLicense: 'MIT (OpenCV Model Zoo)',
    sfaceLicense: 'Apache-2.0 (OpenCV Model Zoo)',
  },
};

function requireTauri(): void {
  if (!isTauriRuntime()) {
    throw new Error(
      'Desktop filesystem access requires the Tauri app. Launch with `npm run tauri:dev` or build the installer.'
    );
  }
}

export async function pickNativeFolder(): Promise<string | null> {
  requireTauri();
  const selected = await openNativeDialog({
    directory: true,
    multiple: false,
    title: 'Select Folder to Index (Read-Only)',
  });
  if (typeof selected === 'string' && selected.trim().length > 0) {
    return selected;
  }
  return null;
}

export async function subscribeScanEvents(
  onProgress: (p: ScanProgress) => void,
  onComplete: (res: RescanResult) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const unlistenProgress: UnlistenFn = await listen<ScanProgress>('scan-progress', (ev) => {
    onProgress(ev.payload);
  });
  const unlistenComplete: UnlistenFn = await listen<RescanResult>('scan-complete', (ev) => {
    onComplete(ev.payload);
  });
  return () => {
    unlistenProgress();
    unlistenComplete();
  };
}

export async function subscribeThumbProgress(
  onProgress: (p: ThumbProgress) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen<ThumbProgress>('thumb-progress', (ev) => {
    const p = ev.payload;
    onProgress({
      ...p,
      thumbUrl: p.thumbUrl ? resolveFolioUrl(p.thumbUrl) : null,
      previewUrl: p.previewUrl ? resolveFolioUrl(p.previewUrl) : null,
    });
  });
  return () => {
    unlisten();
  };
}

export async function subscribeFaceProgress(
  onProgress: (p: FaceScanProgress) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const unlisten: UnlistenFn = await listen<FaceScanProgress>('face-progress', (ev) => {
    onProgress(ev.payload);
  });
  return () => {
    unlisten();
  };
}

export async function fetchBootstrap(): Promise<BootstrapResponse> {
  if (!isTauriRuntime()) {
    return EMPTY_BOOTSTRAP;
  }
  const data = await invoke<BootstrapResponse>('get_bootstrap');
  return {
    ...data,
    people: data.people.map(normalizePerson),
  };
}

export async function fetchMedia(
  filter: MediaFilter,
  lite = false
): Promise<{ items: MediaItem[]; total: number; offset: number; queryMs: number }> {
  if (!isTauriRuntime()) {
    return { items: [], total: 0, offset: filter.offset ?? 0, queryMs: 0 };
  }
  const res = await invoke<{ items: MediaItem[]; total: number; offset: number; queryMs: number }>(
    'query_media',
    {
      filter,
      lite,
    }
  );
  return {
    ...res,
    items: res.items.map(normalizeMediaItem),
  };
}

export async function fetchMediaById(id: number): Promise<MediaItem> {
  requireTauri();
  const item = await invoke<MediaItem | null>('get_media_by_id', { id });
  if (!item) {
    throw new Error('Media item not found');
  }
  return normalizeMediaItem(item);
}

export async function triggerRescan(rootId?: number): Promise<RescanResult> {
  requireTauri();
  return invoke<RescanResult>('trigger_rescan', { rootId: rootId ?? null });
}

export async function addWatchedRoot(
  folderPath: string,
  label?: string
): Promise<WatchedRoot> {
  requireTauri();
  return invoke<WatchedRoot>('add_watched_root', {
    path: folderPath,
    label: label?.trim() || null,
  });
}

export async function removeWatchedRoot(id: number): Promise<void> {
  requireTauri();
  await invoke('remove_watched_root', { id });
}

export async function purgeOfflineMedia(rootId?: number): Promise<number> {
  requireTauri();
  return invoke<number>('purge_offline_media', { rootId: rootId ?? null });
}

export async function setMediaHidden(mediaIds: number[], hidden: boolean): Promise<number> {
  requireTauri();
  return invoke<number>('set_media_hidden', { mediaIds, hidden });
}

export async function fetchTimeline(filter: MediaFilter): Promise<TimelineBucket[]> {
  if (!isTauriRuntime()) return [];
  return invoke<TimelineBucket[]>('timeline_buckets', { filter });
}

export async function forgetMediaIds(mediaIds: number[]): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke<number>('forget_media_ids', { mediaIds });
}

export async function forgetMissingMedia(rootId?: number): Promise<number> {
  requireTauri();
  return invoke<number>('forget_missing_media', { rootId: rootId ?? null });
}

export async function startThumbnailWorker(): Promise<void> {
  requireTauri();
  await invoke('start_thumbnail_worker');
}

export async function setMediaRating(mediaIds: number[], rating: number): Promise<number> {
  requireTauri();
  return invoke<number>('set_media_rating', { mediaIds, rating });
}

export async function createTag(
  name: string,
  parentId: number | null
): Promise<{ id: number; full_path: string }> {
  requireTauri();
  const [id, full_path] = await invoke<[number, string]>('create_tag', { name, parentId });
  return { id, full_path };
}

export async function renameTag(id: number, name: string): Promise<void> {
  requireTauri();
  await invoke('rename_tag', { id, name });
}

export async function mergeTags(sourceTagId: number, targetTagId: number): Promise<void> {
  requireTauri();
  await invoke('merge_tags', { sourceTagId, targetTagId });
}

export async function deleteTag(id: number): Promise<void> {
  requireTauri();
  await invoke('delete_tag', { id });
}

export async function addTagToMedia(mediaIds: number[], tagId: number): Promise<void> {
  requireTauri();
  await invoke('add_tag_to_media', { mediaIds, tagId });
}

export async function removeTagFromMedia(mediaIds: number[], tagId: number): Promise<void> {
  requireTauri();
  await invoke('remove_tag_from_media', { mediaIds, tagId });
}

export async function assignMediaGps(payload: {
  mediaIds: number[];
  lat?: number;
  lon?: number;
  locationName?: string;
  copyFromMediaId?: number;
  clear?: boolean;
}): Promise<number> {
  requireTauri();
  return invoke<number>('assign_media_gps', { payload });
}

export async function downloadFaceModels(): Promise<FaceModelStatus> {
  requireTauri();
  return invoke<FaceModelStatus>('download_face_models');
}

export async function getFaceScanStatus(): Promise<FaceScanProgress | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<FaceScanProgress | null>('get_face_scan_status');
}

export async function startFaceScan(threshold?: number): Promise<void> {
  requireTauri();
  await invoke('start_face_scan', { threshold: threshold ?? null });
}

export async function pauseFaceScan(): Promise<void> {
  requireTauri();
  await invoke('pause_face_scan');
}

export async function resumeFaceScan(threshold?: number): Promise<void> {
  requireTauri();
  await invoke('resume_face_scan', { threshold: threshold ?? null });
}

export async function fetchFaceReviewQueue(threshold: number): Promise<FaceRegion[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const rows = await invoke<FaceRegion[]>('get_face_review_queue', { threshold });
  return rows.map((f) => ({
    ...f,
    media_thumb_url: f.media_thumb_url ? resolveFolioUrl(f.media_thumb_url) : f.media_thumb_url,
    media_url: f.media_url ? resolveFolioUrl(f.media_url) : f.media_url,
  }));
}

export async function fetchUnknownFaceClusters(): Promise<FaceCluster[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  const clusters = await invoke<FaceCluster[]>('get_unknown_face_clusters');
  return clusters.map((c) => ({
    ...c,
    faces: c.faces.map((f) => ({
      ...f,
      media_thumb_url: f.media_thumb_url ? resolveFolioUrl(f.media_thumb_url) : f.media_thumb_url,
      media_url: f.media_url ? resolveFolioUrl(f.media_url) : f.media_url,
    })),
  }));
}

export async function submitFaceDecision(
  faceId: number,
  payload: {
    action: 'confirm' | 'reject' | 'assign_new' | 'dismiss';
    personId?: number;
    newPersonName?: string;
  },
  threshold?: number
): Promise<void> {
  requireTauri();
  await invoke('submit_face_decision', {
    faceId,
    payload,
    threshold: threshold ?? null,
  });
}

export async function nameFaceCluster(
  payload: { clusterId: number; personId?: number; newPersonName?: string },
  threshold?: number
): Promise<number> {
  requireTauri();
  return invoke<number>('name_face_cluster', {
    payload,
    threshold: threshold ?? null,
  });
}

export async function dismissFaceCluster(clusterId: number): Promise<number> {
  requireTauri();
  return invoke<number>('dismiss_face_cluster', { clusterId });
}

export async function rematchFaces(threshold?: number): Promise<[number, number]> {
  requireTauri();
  return invoke<[number, number]>('rematch_faces', { threshold: threshold ?? null });
}

export async function renamePerson(id: number, name: string): Promise<void> {
  requireTauri();
  await invoke('rename_person', { id, name });
}

export async function mergePeople(sourcePersonId: number, targetPersonId: number): Promise<void> {
  requireTauri();
  await invoke('merge_people', { sourcePersonId, targetPersonId });
}

export interface OpenWithApp {
  name: string;
  id: string;
  kind: 'photo' | 'video' | 'both';
}

export interface GeoHit {
  display_name: string;
  lat: number;
  lon: number;
}

/** Marker id understood by the backend: show the Windows "Open with" chooser. */
export const CHOOSE_APP_ID = '__choose__';

export async function listOpenWithApps(): Promise<OpenWithApp[]> {
  requireTauri();
  return invoke<OpenWithApp[]>('list_open_with_apps');
}

export async function openMediaExternal(mediaId: number, app?: string): Promise<void> {
  requireTauri();
  await invoke('open_media_external', { mediaId, app: app ?? null });
}

export async function revealMediaInFolder(mediaId: number): Promise<void> {
  requireTauri();
  await invoke('reveal_media_in_folder', { mediaId });
}

/** Let the user pick any application (macOS: an .app bundle; Windows: the system chooser). */
export async function pickOtherApp(): Promise<string | null> {
  if (isWindowsWebView()) return CHOOSE_APP_ID;
  const picked = await openNativeDialog({ directory: true, multiple: false, defaultPath: '/Applications' });
  return typeof picked === 'string' ? picked : null;
}

export async function geocodeSearch(query: string): Promise<GeoHit[]> {
  requireTauri();
  return invoke<GeoHit[]>('geocode_search', { query });
}

export async function geocodeReverse(lat: number, lon: number): Promise<string | null> {
  requireTauri();
  return invoke<string | null>('geocode_reverse', { lat, lon });
}
