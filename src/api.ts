import type {
  FaceRegion,
  FolderNode,
  LibraryStats,
  MediaFilter,
  MediaItem,
  PersonItem,
  RescanResult,
  TagNode,
  WatchedRoot,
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
}

async function jsonFetch<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
    ...init,
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(err.error || `Request failed (${res.status})`);
  }
  return res.json() as Promise<T>;
}

export function fetchBootstrap(): Promise<BootstrapResponse> {
  return jsonFetch<BootstrapResponse>('/api/bootstrap');
}

export function fetchMedia(
  filter: MediaFilter,
  lite = false
): Promise<{ items: MediaItem[]; total: number; queryMs: number }> {
  const params = new URLSearchParams();
  if (filter.q.trim()) params.set('q', filter.q.trim());
  if (filter.folderId !== null) params.set('folderId', String(filter.folderId));
  if (filter.tagId !== null) params.set('tagId', String(filter.tagId));
  if (filter.personId !== null) params.set('personId', String(filter.personId));
  if (filter.minRating > 0) params.set('minRating', String(filter.minRating));
  if (filter.mediaType !== 'all') params.set('mediaType', filter.mediaType);
  if (filter.format !== 'all') params.set('format', filter.format);
  if (filter.gps !== 'all') params.set('gps', filter.gps);
  if (filter.dateFrom) params.set('dateFrom', filter.dateFrom);
  if (filter.dateTo) params.set('dateTo', filter.dateTo);
  if (filter.sortBy) params.set('sortBy', filter.sortBy);
  if (lite) params.set('lite', '1');
  return jsonFetch<{ items: MediaItem[]; total: number; queryMs: number }>(
    `/api/media?${params.toString()}`
  );
}

export function fetchMediaById(id: number): Promise<MediaItem> {
  return jsonFetch<MediaItem>(`/api/media/${id}`);
}

export function triggerRescan(rootId?: number): Promise<RescanResult> {
  return jsonFetch<RescanResult>('/api/rescan', {
    method: 'POST',
    body: JSON.stringify(rootId ? { rootId } : {}),
  });
}

export function addWatchedRoot(label: string, folderPath?: string): Promise<any> {
  return jsonFetch('/api/roots', {
    method: 'POST',
    body: JSON.stringify({ label, path: folderPath }),
  });
}

export function removeWatchedRoot(id: number): Promise<{ ok: boolean }> {
  return jsonFetch(`/api/roots/${id}`, { method: 'DELETE' });
}

export function toggleBenchmark(enable: boolean): Promise<{ totalMedia: number; durationMs: number }> {
  return jsonFetch('/api/benchmark', {
    method: 'POST',
    body: JSON.stringify({ enable }),
  });
}

export function setMediaRating(mediaIds: number[], rating: number): Promise<{ updated: number }> {
  return jsonFetch('/api/media/rating', {
    method: 'PATCH',
    body: JSON.stringify({ mediaIds, rating }),
  });
}

export function createTag(name: string, parentId: number | null): Promise<{ id: number; full_path: string }> {
  return jsonFetch('/api/tags', {
    method: 'POST',
    body: JSON.stringify({ name, parentId }),
  });
}

export function renameTag(id: number, name: string): Promise<{ ok: boolean }> {
  return jsonFetch(`/api/tags/${id}`, {
    method: 'PATCH',
    body: JSON.stringify({ name }),
  });
}

export function mergeTags(sourceTagId: number, targetTagId: number): Promise<{ ok: boolean }> {
  return jsonFetch('/api/tags/merge', {
    method: 'POST',
    body: JSON.stringify({ sourceTagId, targetTagId }),
  });
}

export function deleteTag(id: number): Promise<{ ok: boolean }> {
  return jsonFetch(`/api/tags/${id}`, { method: 'DELETE' });
}

export function addTagToMedia(mediaIds: number[], tagId: number): Promise<{ ok: boolean }> {
  return jsonFetch('/api/media/tags', {
    method: 'POST',
    body: JSON.stringify({ mediaIds, tagId }),
  });
}

export function removeTagFromMedia(mediaIds: number[], tagId: number): Promise<{ ok: boolean }> {
  return jsonFetch('/api/media/tags', {
    method: 'DELETE',
    body: JSON.stringify({ mediaIds, tagId }),
  });
}

export function assignMediaGps(payload: {
  mediaIds: number[];
  lat?: number;
  lon?: number;
  locationName?: string;
  copyFromMediaId?: number;
  clear?: boolean;
}): Promise<{ updated: number; lat: number | null; lon: number | null; location_name: string | null }> {
  return jsonFetch('/api/media/gps', {
    method: 'PATCH',
    body: JSON.stringify(payload),
  });
}

export function fetchFaceReviewQueue(threshold: number): Promise<FaceRegion[]> {
  return jsonFetch<FaceRegion[]>(`/api/faces/review?threshold=${threshold}`);
}

export function submitFaceDecision(
  faceId: number,
  payload: { action: 'confirm' | 'reject' | 'assign_new'; personId?: number; newPersonName?: string }
): Promise<{ ok: boolean }> {
  return jsonFetch(`/api/faces/${faceId}/decision`, {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function runLocalFaceScan(threshold: number): Promise<{ scanned: number; matched: number }> {
  return jsonFetch('/api/faces/scan', {
    method: 'POST',
    body: JSON.stringify({ threshold }),
  });
}

export function renamePerson(id: number, name: string): Promise<{ ok: boolean }> {
  return jsonFetch(`/api/people/${id}`, {
    method: 'PATCH',
    body: JSON.stringify({ name }),
  });
}

export function mergePeople(sourcePersonId: number, targetPersonId: number): Promise<{ ok: boolean }> {
  return jsonFetch('/api/people/merge', {
    method: 'POST',
    body: JSON.stringify({ sourcePersonId, targetPersonId }),
  });
}
