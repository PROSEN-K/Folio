import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { MapPin, Pause, Play } from 'lucide-react';
import {
  addTagToMedia,
  addWatchedRoot,
  assignMediaGps,
  fetchBootstrap,
  fetchMedia,
  fetchTimeline,
  forgetMediaIds,
  setMediaHidden,
  forgetMissingMedia,
  getFaceScanStatus,
  isTauriRuntime,
  pauseFaceScan,
  pickNativeFolder,
  removeTagFromMedia,
  resumeFaceScan,
  setMediaRating,
  subscribeFaceProgress,
  subscribeScanEvents,
  subscribeThumbProgress,
  triggerRescan,
  type BootstrapResponse,
} from './api';
import { BulkActionBar } from './components/BulkActionBar';
import { FaceReviewView } from './components/FaceReviewView';
import { FilterBar } from './components/FilterBar';
import { GpsAssignModal } from './components/GpsAssignModal';
import { LibrarySchemaModal } from './components/LibrarySchemaModal';
import { MapView } from './components/MapView';
import { ItemContextMenu } from './components/ItemContextMenu';
import { TimelineRuler } from './components/TimelineRuler';
import { MediaViewer } from './components/MediaViewer';
import { PeopleView } from './components/PeopleView';
import { Sidebar } from './components/Sidebar';
import { SlideshowOverlay } from './components/SlideshowOverlay';
import { TagManagerModal } from './components/TagManagerModal';
import { VirtualMediaGrid } from './components/VirtualMediaGrid';
import type {
  ActiveScreen,
  FaceScanProgress,
  FolderNode,
  MediaFilter,
  MediaItem,
  PersonItem,
  RescanResult,
  ScanProgress,
  TagNode,
  ThumbProgress,
  TimelineBucket,
} from './types';

const PAGE_SIZE = 240;

const DEFAULT_FILTER: MediaFilter = {
  q: '',
  folderId: null,
  tagId: null,
  personId: null,
  minRating: 0,
  mediaType: 'all',
  format: 'all',
  gps: 'all',
  missingOnly: false,
  dateFrom: '',
  dateTo: '',
  sortBy: 'taken_desc',
};

function flattenTags(nodes: TagNode[]): TagNode[] {
  const out: TagNode[] = [];
  const walk = (list: TagNode[]) => {
    for (const n of list) {
      out.push(n);
      if (n.children?.length) walk(n.children);
    }
  };
  walk(nodes);
  return out;
}

function findFolderName(nodes: FolderNode[], id: number | null): string | null {
  if (id === null) return null;
  for (const n of nodes) {
    if (n.id === id) return n.rel_path || n.name;
    if (n.children?.length) {
      const found = findFolderName(n.children, id);
      if (found) return found;
    }
  }
  return null;
}

export default function App() {
  const [screen, setScreen] = useState<ActiveScreen>('library');
  const [bootstrap, setBootstrap] = useState<BootstrapResponse | null>(null);
  const [filter, setFilter] = useState<MediaFilter>(DEFAULT_FILTER);

  // SQLite-paged library grid store (never loads all 50k rows into React state at once)
  const [mediaByIndex, setMediaByIndex] = useState<Map<number, MediaItem>>(new Map());
  const [totalMediaCount, setTotalMediaCount] = useState(0);
  const loadedPagesRef = useRef<Set<number>>(new Set());
  const inFlightPagesRef = useRef<Set<number>>(new Set());
  const queryVersionRef = useRef(0);
  const activeFilterRef = useRef<MediaFilter>(DEFAULT_FILTER);

  const [mapMedia, setMapMedia] = useState<MediaItem[]>([]);
  const [queryMs, setQueryMs] = useState(0);
  const [loadingMedia, setLoadingMedia] = useState(true);
  const [thumbSize, setThumbSize] = useState(196);

  // Selection state
  const [selectedIds, setSelectedIds] = useState<Set<number>>(new Set());
  const lastClickedIdxRef = useRef<number | null>(null);

  // Overlays & modals
  const [viewerState, setViewerState] = useState<{ items: MediaItem[]; index: number } | null>(null);
  const [slideshowState, setSlideshowState] = useState<{
    items: MediaItem[];
    startIndex: number;
    label: string;
  } | null>(null);
  const [showTagManager, setShowTagManager] = useState(false);
  const [showLibraryModal, setShowLibraryModal] = useState(false);
  const [gpsAssignIds, setGpsAssignIds] = useState<number[] | null>(null);
  const [copiedGpsSource, setCopiedGpsSource] = useState<MediaItem | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    item: MediaItem;
    targetIds: number[];
    openViewer: (() => void) | null;
  } | null>(null);

  // Background scan, thumbnail pool, & offline face worker progress state
  const [rescanning, setRescanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgress | null>(null);
  const [thumbProgress, setThumbProgress] = useState<ThumbProgress | null>(null);
  const [faceProgress, setFaceProgress] = useState<FaceScanProgress | null>(null);
  const [lastRescan, setLastRescan] = useState<RescanResult | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3600);
  }, []);

  const loadBootstrap = useCallback(async () => {
    const data = await fetchBootstrap();
    setBootstrap(data);
  }, []);

  const loadFirstPage = useCallback(async (activeFilter: MediaFilter) => {
    const version = ++queryVersionRef.current;
    activeFilterRef.current = activeFilter;
    loadedPagesRef.current = new Set();
    inFlightPagesRef.current = new Set([0]);
    setLoadingMedia(true);
    try {
      const res = await fetchMedia({ ...activeFilter, limit: PAGE_SIZE, offset: 0 });
      if (queryVersionRef.current !== version) return;
      const nextMap = new Map<number, MediaItem>();
      res.items.forEach((item, i) => {
        nextMap.set(res.offset + i, item);
      });
      loadedPagesRef.current.add(0);
      setMediaByIndex(nextMap);
      setTotalMediaCount(res.total);
      setQueryMs(res.queryMs);
    } finally {
      inFlightPagesRef.current.delete(0);
      if (queryVersionRef.current === version) {
        setLoadingMedia(false);
      }
    }
  }, []);

  const loadPage = useCallback(async (pageIndex: number) => {
    if (pageIndex < 0) return;
    if (loadedPagesRef.current.has(pageIndex) || inFlightPagesRef.current.has(pageIndex)) {
      return;
    }
    const version = queryVersionRef.current;
    const activeFilter = activeFilterRef.current;
    inFlightPagesRef.current.add(pageIndex);
    try {
      const res = await fetchMedia({
        ...activeFilter,
        limit: PAGE_SIZE,
        offset: pageIndex * PAGE_SIZE,
      });
      if (queryVersionRef.current !== version) return;
      loadedPagesRef.current.add(pageIndex);
      setMediaByIndex((prev) => {
        const next = new Map(prev);
        res.items.forEach((item, i) => {
          next.set(res.offset + i, item);
        });
        return next;
      });
      setTotalMediaCount(res.total);
    } finally {
      inFlightPagesRef.current.delete(pageIndex);
    }
  }, []);

  const handleVisibleRangeChange = useCallback(
    (startIndex: number, endIndex: number) => {
      if (totalMediaCount <= 0) return;
      const step = Math.max(1, Math.floor(totalMediaCount / 300));
      setVisibleStart((prev) => (Math.abs(prev - startIndex) >= step ? startIndex : prev));
      const maxPage = Math.floor(Math.max(0, totalMediaCount - 1) / PAGE_SIZE);
      const startPage = Math.max(0, Math.floor(startIndex / PAGE_SIZE));
      // 1-page lookahead for smooth 50k scrolling
      const endPage = Math.min(maxPage, Math.floor(endIndex / PAGE_SIZE) + 1);
      for (let p = startPage; p <= endPage; p++) {
        if (!loadedPagesRef.current.has(p) && !inFlightPagesRef.current.has(p)) {
          loadPage(p);
        }
      }
    },
    [totalMediaCount, loadPage]
  );

  const loadMapMedia = useCallback(async () => {
    const res = await fetchMedia({ ...DEFAULT_FILTER, gps: 'has_gps' }, true);
    setMapMedia(res.items);
  }, []);

  useEffect(() => {
    loadBootstrap();
  }, [loadBootstrap]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      loadFirstPage(filter);
    }, filter.q ? 140 : 0);
    return () => window.clearTimeout(timer);
  }, [filter, loadFirstPage]);

  useEffect(() => {
    if (screen === 'map' || gpsAssignIds !== null) {
      loadMapMedia();
    }
  }, [screen, gpsAssignIds, loadMapMedia]);

  const [timeline, setTimeline] = useState<TimelineBucket[]>([]);
  const [visibleStart, setVisibleStart] = useState(0);
  const [gridScrollTo, setGridScrollTo] = useState<{ index: number; nonce: number } | null>(null);
  const [confirmForget, setConfirmForget] = useState<
    { ids: number[] | null; count: number; rootId?: number } | null
  >(null);

  // Month buckets for the timeline ruler (date sorts only; the backend returns [] otherwise).
  useEffect(() => {
    if (screen !== 'library') return;
    let cancelled = false;
    fetchTimeline({ ...filter, limit: undefined, offset: undefined })
      .then((b) => {
        if (!cancelled) setTimeline(b);
      })
      .catch(() => {
        if (!cancelled) setTimeline([]);
      });
    return () => {
      cancelled = true;
    };
  }, [filter, totalMediaCount, screen]);

  const refreshAll = useCallback(async () => {
    await Promise.all([
      loadBootstrap(),
      loadFirstPage(filter),
      screen === 'map' ? loadMapMedia() : Promise.resolve(),
    ]);
  }, [loadBootstrap, loadFirstPage, loadMapMedia, filter, screen]);

  // Listen to Rust background scanner progress & completion events
  useEffect(() => {
    let cleanup: (() => void) | undefined;
    subscribeScanEvents(
      (progress) => {
        setRescanning(!progress.done);
        setScanProgress(progress.done ? null : progress);
      },
      (summary) => {
        setRescanning(false);
        setScanProgress(null);
        setLastRescan(summary);
        refreshAll();
      }
    ).then((fn) => {
      cleanup = fn;
    });
    return () => {
      cleanup?.();
    };
  }, [refreshAll]);

  // Listen to Rust background thumbnail worker pool events — flip placeholders live
  useEffect(() => {
    let cleanup: (() => void) | undefined;
    subscribeThumbProgress((tp) => {
      if (tp.done) {
        setThumbProgress(null);
        loadBootstrap();
        return;
      }
      setThumbProgress(tp);
      if (tp.mediaId !== null && tp.thumbUrl) {
        const mediaId = tp.mediaId;
        const thumbUrl = tp.thumbUrl;
        const previewUrl = tp.previewUrl;
        setMediaByIndex((prev) => {
          let matchedKey: number | null = null;
          for (const [k, v] of prev.entries()) {
            if (v.id === mediaId) {
              matchedKey = k;
              break;
            }
          }
          if (matchedKey === null) return prev;
          const next = new Map(prev);
          const existing = next.get(matchedKey)!;
          next.set(matchedKey, {
            ...existing,
            thumb_ready: true,
            thumb_url: thumbUrl,
            preview_url: previewUrl || existing.preview_url,
          });
          return next;
        });
        setViewerState((prev) => {
          if (!prev) return null;
          const idx = prev.items.findIndex((m) => m.id === mediaId);
          if (idx === -1) return prev;
          const updated = prev.items.slice();
          updated[idx] = {
            ...updated[idx],
            thumb_ready: true,
            thumb_url: thumbUrl,
            preview_url: previewUrl || updated[idx].preview_url,
          };
          return { ...prev, items: updated };
        });
      }
    }).then((fn) => {
      cleanup = fn;
    });
    return () => {
      cleanup?.();
    };
  }, [loadBootstrap]);

  // Listen to Rust background ONNX face detection & recognition progress
  useEffect(() => {
    let cleanup: (() => void) | undefined;
    getFaceScanStatus().then((st) => {
      if (st && (st.running || st.paused)) {
        setFaceProgress(st);
      }
    });
    subscribeFaceProgress((fp) => {
      setFaceProgress(fp);
      if (fp.done) {
        loadBootstrap();
      }
    }).then((fn) => {
      cleanup = fn;
    });
    return () => {
      cleanup?.();
    };
  }, [loadBootstrap]);

  const loadedMediaList = useMemo(() => {
    const entries = Array.from(mediaByIndex.entries()).sort((a, b) => a[0] - b[0]);
    return entries.map(([, item]) => item);
  }, [mediaByIndex]);

  const allTagsFlat = useMemo(() => flattenTags(bootstrap?.tags ?? []), [bootstrap?.tags]);

  const activeContextLabel = useMemo(() => {
    if (filter.missingOnly) {
      return 'Missing Files';
    }
    if (filter.personId !== null) {
      const p = bootstrap?.people.find((x) => x.id === filter.personId);
      return p ? `Person: ${p.name}` : null;
    }
    if (filter.tagId !== null) {
      const t = allTagsFlat.find((x) => x.id === filter.tagId);
      return t ? t.full_path : null;
    }
    if (filter.folderId !== null) {
      return findFolderName(bootstrap?.folders ?? [], filter.folderId);
    }
    return null;
  }, [filter.missingOnly, filter.personId, filter.tagId, filter.folderId, bootstrap, allTagsFlat]);

  const handleToggleSelect = useCallback(
    (id: number, index: number, shiftKey: boolean) => {
      setSelectedIds((prev) => {
        const next = new Set(prev);
        if (shiftKey && lastClickedIdxRef.current !== null) {
          const lo = Math.min(lastClickedIdxRef.current, index);
          const hi = Math.max(lastClickedIdxRef.current, index);
          for (let i = lo; i <= hi; i++) {
            const item = mediaByIndex.get(i);
            if (item) next.add(item.id);
          }
        } else {
          if (next.has(id)) next.delete(id);
          else next.add(id);
        }
        lastClickedIdxRef.current = index;
        return next;
      });
    },
    [mediaByIndex]
  );

  const handleOpenGridItem = useCallback(
    (gridIndex: number) => {
      const clicked = mediaByIndex.get(gridIndex);
      if (!clicked) return;
      const orderedEntries = Array.from(mediaByIndex.entries()).sort((a, b) => a[0] - b[0]);
      const items = orderedEntries.map(([, item]) => item);
      const pos = orderedEntries.findIndex(([idx]) => idx === gridIndex);
      if (pos >= 0) {
        setViewerState({ items, index: pos });
      }
    },
    [mediaByIndex]
  );

  const handleRescan = async (rootId?: number) => {
    if (!isTauriRuntime()) {
      setShowLibraryModal(true);
      return;
    }
    setRescanning(true);
    try {
      const res = await triggerRescan(rootId);
      setLastRescan(res);
      const extras: string[] = [];
      if (res.missing > 0) extras.push(`${res.missing} missing`);
      if (res.livePhotosPaired > 0) extras.push(`${res.livePhotosPaired} Live`);
      if (res.motionPhotosDetected > 0) extras.push(`${res.motionPhotosDetected} Motion`);
      const extraText = extras.length > 0 ? `, ${extras.join(', ')}` : '';
      showToast(
        `Scan finished in ${(res.durationMs / 1000).toFixed(2)}s · +${res.added} added, ${res.moved} moved, ${res.offline} offline${extraText}, ${res.unchanged} unchanged`
      );
      await refreshAll();
      if (res.missing > 0) setConfirmForget({ ids: null, count: res.missing, rootId });
    } catch (err: any) {
      showToast(err?.message || 'Scan failed');
    } finally {
      setRescanning(false);
      setScanProgress(null);
    }
  };

  const handlePickAndAddFolder = async () => {
    if (!isTauriRuntime()) {
      setShowLibraryModal(true);
      return;
    }
    try {
      const selectedPath = await pickNativeFolder();
      if (!selectedPath) return;
      const root = await addWatchedRoot(selectedPath);
      await loadBootstrap();
      showToast(`Added "${root.label}" — starting background scan...`);
      await handleRescan(root.id);
    } catch (err: any) {
      showToast(err?.message || 'Could not add folder');
    }
  };

  const handleRate = async (mediaIds: number[], rating: number) => {
    await setMediaRating(mediaIds, rating);
    const idSet = new Set(mediaIds);
    setMediaByIndex((prev) => {
      const next = new Map(prev);
      for (const [k, m] of next.entries()) {
        if (idSet.has(m.id)) {
          next.set(k, { ...m, rating });
        }
      }
      return next;
    });
    setViewerState((prev) =>
      prev
        ? {
            ...prev,
            items: prev.items.map((m) => (idSet.has(m.id) ? { ...m, rating } : m)),
          }
        : null
    );
    await loadBootstrap();
  };

  const handleAddTag = async (mediaIds: number[], tagId: number) => {
    await addTagToMedia(mediaIds, tagId);
    showToast(`Tagged ${mediaIds.length} ${mediaIds.length === 1 ? 'item' : 'items'}`);
    await refreshAll();
  };

  const handleRemoveTag = async (mediaId: number, tagId: number) => {
    await removeTagFromMedia([mediaId], tagId);
    await refreshAll();
  };

  const pasteGpsTo = async (ids: number[]) => {
    if (!copiedGpsSource || ids.length === 0) return;
    try {
      await assignMediaGps({ mediaIds: ids, copyFromMediaId: copiedGpsSource.id });
      showToast(`Pasted GPS from ${copiedGpsSource.filename} to ${ids.length} item(s)`);
      setSelectedIds(new Set());
      await refreshAll();
    } catch (err: any) {
      showToast(`Paste GPS failed: ${err?.message ?? err}`);
    }
  };

  const handlePasteCopiedGps = () => pasteGpsTo(Array.from(selectedIds));

  const copiedGpsLabel = copiedGpsSource
    ? copiedGpsSource.location_name ||
      (copiedGpsSource.lat !== null && copiedGpsSource.lon !== null
        ? `${copiedGpsSource.lat.toFixed(3)}, ${copiedGpsSource.lon.toFixed(3)}`
        : copiedGpsSource.filename)
    : null;

  const toggleHidden = async (ids: number[]) => {
    const unhide = !!filter.hiddenOnly;
    try {
      await setMediaHidden(ids, !unhide);
      showToast(
        unhide
          ? `Unhid ${ids.length} item(s)`
          : `Hid ${ids.length} item(s) — find them under Hidden in the sidebar`
      );
      setSelectedIds(new Set());
      setViewerState(null);
      await refreshAll();
    } catch (err: any) {
      showToast(`${unhide ? 'Unhide' : 'Hide'} failed: ${err?.message ?? err}`);
    }
  };

  const doForget = async () => {
    const c = confirmForget;
    setConfirmForget(null);
    if (!c) return;
    try {
      const removed = c.ids ? await forgetMediaIds(c.ids) : await forgetMissingMedia(c.rootId);
      showToast(`Removed ${removed.toLocaleString()} missing file(s) from Folio. Nothing on disk was touched.`);
      setSelectedIds(new Set());
      setViewerState(null);
      await refreshAll();
    } catch (err: any) {
      showToast(`Remove failed: ${err?.message ?? err}`);
    }
  };

  // Pick up edits made in other apps (PhotoCraft, Photoshop, ...) when Folio gets focus again.
  const lastFocusScan = useRef(0);
  useEffect(() => {
    if (!isTauriRuntime()) return;
    const onFocus = () => {
      const now = Date.now();
      if (now - lastFocusScan.current < 8000) return;
      lastFocusScan.current = now;
      // The backend emits scan-complete, which refreshes the grid; errors (scan already running) are fine.
      triggerRescan().catch(() => {});
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, []);

  const openItemMenu = (item: MediaItem, x: number, y: number, openViewer: (() => void) | null) => {
    const targetIds = selectedIds.has(item.id) ? Array.from(selectedIds) : [item.id];
    if (!selectedIds.has(item.id) && openViewer) setSelectedIds(new Set([item.id]));
    setCtxMenu({ x, y, item, targetIds, openViewer });
  };

  const startSlideshow = useCallback(
    (itemsList: MediaItem[], startIndex = 0, label?: string) => {
      if (itemsList.length === 0) {
        showToast('No media available for slideshow');
        return;
      }
      setSlideshowState({
        items: itemsList,
        startIndex,
        label: label || activeContextLabel || 'All Media',
      });
    },
    [activeContextLabel, showToast]
  );

  const handlePrimarySlideshowClick = async () => {
    if (selectedIds.size > 0) {
      const selectedItems = loadedMediaList.filter((m) => selectedIds.has(m.id));
      startSlideshow(selectedItems, 0, `${selectedItems.length} Selected`);
      return;
    }
    if (totalMediaCount > loadedMediaList.length && isTauriRuntime()) {
      const res = await fetchMedia(
        { ...filter, limit: Math.min(totalMediaCount, 5000), offset: 0 },
        true
      );
      startSlideshow(res.items, 0, activeContextLabel || 'Library');
      return;
    }
    startSlideshow(loadedMediaList, 0, activeContextLabel || 'Library');
  };

  const handlePersonSlideshow = async (person: PersonItem) => {
    const res = await fetchMedia({ ...DEFAULT_FILTER, personId: person.id }, true);
    startSlideshow(res.items, 0, person.name);
  };

  const pendingFacesCount = bootstrap?.stats.pendingFacesCount ?? 0;

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-[#111214] text-[#F3F4F6]">
      {/* Top Bar Contract: Zone 1 Brand — Zone 2 4 Nav Links — Zone 3 Primary Action */}
      <header className="flex h-13 shrink-0 items-center justify-between gap-8 border-b border-[#242830] bg-[#14161A] px-5">
        <button
          type="button"
          onClick={() => {
            setScreen('library');
            setFilter(DEFAULT_FILTER);
            setSelectedIds(new Set());
          }}
          className="text-[17px] font-bold tracking-tight text-white whitespace-nowrap shrink-0 focus:outline-none"
        >
          Folio
        </button>

        <nav aria-label="Primary views" className="flex items-center gap-7 text-[13px] font-medium">
          {(
            [
              ['library', 'Library'],
              ['map', 'Map'],
              ['people', 'People'],
              ['faces', pendingFacesCount > 0 ? `Faces (${pendingFacesCount})` : 'Faces'],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              type="button"
              onClick={() => setScreen(key)}
              aria-current={screen === key ? 'page' : undefined}
              className={`relative py-3.5 transition-colors whitespace-nowrap shrink-0 ${
                screen === key
                  ? 'text-white'
                  : 'text-[#8B93A3] hover:text-[#E5E7EB]'
              }`}
            >
              {label}
              {screen === key && (
                <span className="absolute inset-x-0 bottom-0 h-[2px] bg-[#E5A93B]" />
              )}
            </button>
          ))}
        </nav>

        <div className="flex items-center shrink-0">
          <button
            type="button"
            onClick={handlePrimarySlideshowClick}
            className="flex h-8 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3.5 text-[12px] font-semibold text-[#111214] transition-colors hover:bg-[#F0B84C] whitespace-nowrap shrink-0"
          >
            <Play className="h-3.5 w-3.5 fill-[#111214]" />
            Slideshow
          </button>
        </div>
      </header>

      {/* Background Scanner Progress Bar */}
      {scanProgress && (
        <div
          role="status"
          aria-live="polite"
          className="shrink-0 border-b border-[#242830] bg-[#16191F] px-5 py-2"
        >
          <div className="flex items-center justify-between gap-4 text-[12px]">
            <span className="truncate text-[#E5E7EB]">
              Scanning <strong className="font-semibold text-white">{scanProgress.rootLabel}</strong>
              {' · '}
              <span className="text-[#8B93A3]">{scanProgress.phase}</span>
              {scanProgress.currentFile ? (
                <span className="ml-2 font-mono text-[11px] text-[#7E8594]">
                  {scanProgress.currentFile}
                </span>
              ) : null}
            </span>
            <span className="shrink-0 font-mono text-[11px] tabular-nums text-[#E5A93B]">
              {scanProgress.total > 0
                ? `${scanProgress.scanned.toLocaleString()} / ${scanProgress.total.toLocaleString()} (${Math.min(
                    100,
                    Math.round((scanProgress.scanned / scanProgress.total) * 100)
                  )}%)`
                : 'Discovering...'}
            </span>
          </div>
          <div className="mt-1.5 h-1 w-full overflow-hidden rounded-full bg-[#242830]">
            <div
              className="h-full bg-[#E5A93B] transition-[width] duration-150"
              style={{
                width:
                  scanProgress.total > 0
                    ? `${Math.min(100, Math.round((scanProgress.scanned / scanProgress.total) * 100))}%`
                    : '25%',
              }}
            />
          </div>
        </div>
      )}

      {/* Background Thumbnail Pool Progress Bar */}
      {!scanProgress && thumbProgress && !thumbProgress.done && thumbProgress.total > 0 && (
        <div
          role="status"
          aria-live="polite"
          className="shrink-0 border-b border-[#242830] bg-[#14171D] px-5 py-1.5"
        >
          <div className="flex items-center justify-between gap-4 text-[11px]">
            <span className="text-[#A1A7B3]">
              Generating cached thumbnails in background (256px + 1024px)
            </span>
            <span className="shrink-0 font-mono tabular-nums text-[#E5A93B]">
              {thumbProgress.completed.toLocaleString()} / {thumbProgress.total.toLocaleString()} (
              {Math.min(100, Math.round((thumbProgress.completed / thumbProgress.total) * 100))}%)
            </span>
          </div>
          <div className="mt-1 h-1 w-full overflow-hidden rounded-full bg-[#242830]">
            <div
              className="h-full bg-[#E5A93B]/80 transition-[width] duration-150"
              style={{
                width: `${Math.min(
                  100,
                  Math.round((thumbProgress.completed / thumbProgress.total) * 100)
                )}%`,
              }}
            />
          </div>
        </div>
      )}

      {/* Background Offline Face Scan Progress Bar (Pausable / Resumable) */}
      {!scanProgress &&
        (!thumbProgress || thumbProgress.done) &&
        faceProgress &&
        (faceProgress.running || faceProgress.paused) && (
          <div
            role="status"
            aria-live="polite"
            className="shrink-0 border-b border-[#242830] bg-[#14171D] px-5 py-1.5"
          >
            <div className="flex items-center justify-between gap-4 text-[11px]">
              <span className="truncate text-[#A1A7B3]">
                {faceProgress.phase === 'downloading_models'
                  ? 'Downloading verified YuNet + SFace ONNX models...'
                  : faceProgress.phase === 'matching'
                    ? 'Matching face embeddings & clustering unknowns...'
                    : faceProgress.paused
                      ? 'Offline face scan paused'
                      : 'Detecting & matching faces in background (YuNet + SFace)'}
              </span>
              <div className="flex items-center gap-3 shrink-0">
                <span className="font-mono tabular-nums text-[#E5A93B]">
                  {faceProgress.total > 0
                    ? `${faceProgress.scanned.toLocaleString()} / ${faceProgress.total.toLocaleString()} · ${faceProgress.photosPerSec.toFixed(1)}/s`
                    : faceProgress.phase}
                </span>
                {faceProgress.running ? (
                  <button
                    type="button"
                    onClick={() => pauseFaceScan()}
                    className="flex items-center gap-1 rounded border border-[#2A2F3A] bg-[#1A1D23] px-2 py-0.5 text-[11px] text-[#E5E7EB] hover:bg-[#252932]"
                  >
                    <Pause className="h-3 w-3" />
                    Pause
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => resumeFaceScan()}
                    className="flex items-center gap-1 rounded bg-[#E5A93B] px-2 py-0.5 text-[11px] font-semibold text-[#111214] hover:bg-[#F0B84C]"
                  >
                    <Play className="h-3 w-3 fill-[#111214]" />
                    Resume
                  </button>
                )}
              </div>
            </div>
            {faceProgress.total > 0 && (
              <div className="mt-1 h-1 w-full overflow-hidden rounded-full bg-[#242830]">
                <div
                  className="h-full bg-[#E5A93B]/80 transition-[width] duration-150"
                  style={{
                    width: `${Math.min(
                      100,
                      Math.round((faceProgress.scanned / faceProgress.total) * 100)
                    )}%`,
                  }}
                />
              </div>
            )}
          </div>
        )}

      {/* Main Workspace */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {screen === 'library' && (
          <Sidebar
            folders={bootstrap?.folders ?? []}
            tags={bootstrap?.tags ?? []}
            stats={bootstrap?.stats ?? null}
            filter={filter}
            rescanning={rescanning}
            onSelectFolder={(folderId) => {
              setSelectedIds(new Set());
              setFilter((prev) => ({ ...prev, folderId, personId: null, missingOnly: false }));
            }}
            onSelectTag={(tagId) => {
              setSelectedIds(new Set());
              setFilter((prev) => ({ ...prev, tagId }));
            }}
            onQuickFilter={(patch) => {
              setSelectedIds(new Set());
              setFilter((prev) => ({ ...prev, ...patch }));
            }}
            onRescan={() => handleRescan()}
            onOpenTagManager={() => setShowTagManager(true)}
            onOpenLibraryModal={() => setShowLibraryModal(true)}
          />
        )}

        <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {screen === 'library' && (
            <>
              <FilterBar
                filter={filter}
                totalCount={totalMediaCount}
                queryMs={queryMs}
                thumbSize={thumbSize}
                activeContextLabel={activeContextLabel}
                onChangeFilter={(patch) => {
                  setSelectedIds(new Set());
                  setFilter((prev) => ({ ...prev, ...patch }));
                }}
                onClearAll={() => {
                  setSelectedIds(new Set());
                  setFilter(DEFAULT_FILTER);
                }}
                onChangeThumbSize={setThumbSize}
              />

              <BulkActionBar
                selectedCount={selectedIds.size}
                totalCount={totalMediaCount}
                allTagsFlat={allTagsFlat}
                copiedGpsSource={copiedGpsSource}
                onBulkRate={(r) => handleRate(Array.from(selectedIds), r)}
                onBulkAddTag={(tagId) => handleAddTag(Array.from(selectedIds), tagId)}
                onOpenAssignGps={() => setGpsAssignIds(Array.from(selectedIds))}
                onPasteCopiedGps={handlePasteCopiedGps}
                onStartSlideshow={() => {
                  const sel = loadedMediaList.filter((m) => selectedIds.has(m.id));
                  startSlideshow(sel, 0, `${sel.length} Selected`);
                }}
                onSelectAll={() => setSelectedIds(new Set(loadedMediaList.map((m) => m.id)))}
                onClearSelection={() => setSelectedIds(new Set())}
              />

              <div className="flex min-h-0 min-w-0 flex-1">
              <VirtualMediaGrid
                scrollTo={gridScrollTo}
                itemsByIndex={mediaByIndex}
                totalCount={totalMediaCount}
                totalLibraryCount={bootstrap?.stats.totalMedia ?? 0}
                thumbSize={thumbSize}
                selectedIds={selectedIds}
                loading={loadingMedia}
                onVisibleRangeChange={handleVisibleRangeChange}
                onOpenItem={handleOpenGridItem}
                onToggleSelect={handleToggleSelect}
                onClearFilters={() => {
                  setSelectedIds(new Set());
                  setFilter(DEFAULT_FILTER);
                }}
                onAddFolder={handlePickAndAddFolder}
                onItemContextMenu={(item, index, x, y) =>
                  openItemMenu(item, x, y, () => handleOpenGridItem(index))
                }
              />
              <TimelineRuler
                buckets={timeline}
                totalCount={totalMediaCount}
                currentIndex={visibleStart}
                onJump={(index) => {
                  setVisibleStart(index);
                  setGridScrollTo({ index, nonce: Date.now() });
                }}
              />
              </div>
            </>
          )}

          {screen === 'map' && (
            <MapView
              allMedia={mapMedia}
              cachedTilesCount={bootstrap?.stats.cachedTilesCount ?? 0}
              onOpenViewer={(itemsList, idx) => setViewerState({ items: itemsList, index: idx })}
              onStartSlideshow={(itemsList) => startSlideshow(itemsList, 0, 'Map Cluster')}
              onGpsUpdated={async () => {
                await Promise.all([loadBootstrap(), loadMapMedia(), loadFirstPage(filter)]);
              }}
            />
          )}

          {screen === 'people' && (
            <PeopleView
              people={bootstrap?.people ?? []}
              pendingFacesCount={pendingFacesCount}
              onSelectPerson={(person) => {
                setSelectedIds(new Set());
                setFilter({ ...DEFAULT_FILTER, personId: person.id });
                setScreen('library');
              }}
              onSlideshowPerson={handlePersonSlideshow}
              onOpenFaceReview={() => setScreen('faces')}
              onChanged={refreshAll}
            />
          )}

          {screen === 'faces' && (
            <FaceReviewView
              people={bootstrap?.people ?? []}
              faceModels={bootstrap?.faceModels ?? null}
              faceProgress={faceProgress}
              pendingFaceScanCount={bootstrap?.stats.pendingFaceScanCount ?? 0}
              onUpdated={refreshAll}
            />
          )}
        </main>
      </div>

      {/* Subtle Action Toast */}
      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed bottom-5 right-5 z-40 rounded-md border border-[#343A47] bg-[#1A1D24] px-4 py-2.5 text-[12px] font-medium text-[#F3F4F6] shadow-xl"
        >
          {toast}
        </div>
      )}

      {/* Full-Screen Media Viewer */}
      {viewerState && (
        <MediaViewer
          items={viewerState.items}
          currentIndex={viewerState.index}
          allTagsFlat={allTagsFlat}
          onClose={() => setViewerState(null)}
          onNavigate={(nextIdx) =>
            setViewerState((prev) => (prev ? { ...prev, index: nextIdx } : null))
          }
          onRate={(id, r) => handleRate([id], r)}
          onAddTag={(id, tagId) => handleAddTag([id], tagId)}
          onRemoveTag={(id, tagId) => handleRemoveTag(id, tagId)}
          onJumpToPerson={(personId) => {
            setFilter({ ...DEFAULT_FILTER, personId });
            setScreen('library');
          }}
          onStartSlideshowFromHere={() => {
            const st = viewerState;
            setViewerState(null);
            startSlideshow(st.items, st.index, activeContextLabel || 'Viewer');
          }}
          onOpenAssignGps={(ids) => setGpsAssignIds(ids)}
          onCopyGpsSource={(m) => {
            setCopiedGpsSource(m);
            showToast(`GPS copied from ${m.filename} — select photos and paste`);
          }}
          copiedGpsId={copiedGpsSource?.id ?? null}
          onItemContextMenu={(m, x, y) => openItemMenu(m, x, y, null)}
        />
      )}

      {/* Mixed Photo + Video Slideshow */}
      {slideshowState && (
        <SlideshowOverlay
          items={slideshowState.items}
          initialIndex={slideshowState.startIndex}
          sourceLabel={slideshowState.label}
          onClose={() => setSlideshowState(null)}
        />
      )}

      {/* Hierarchical Tag Manager Modal */}
      {showTagManager && (
        <TagManagerModal
          allTagsFlat={allTagsFlat}
          onClose={() => setShowTagManager(false)}
          onChanged={refreshAll}
        />
      )}

      {/* Right-click menu */}
      {ctxMenu && (
        <ItemContextMenu
          x={ctxMenu.x}
          y={ctxMenu.y}
          item={ctxMenu.item}
          selectedCount={ctxMenu.targetIds.length}
          copiedGpsLabel={copiedGpsLabel}
          onClose={() => setCtxMenu(null)}
          onView={() => ctxMenu.openViewer?.()}
          onCopyGps={() => {
            setCopiedGpsSource(ctxMenu.item);
            showToast(`GPS copied from ${ctxMenu.item.filename} — select photos and paste`);
          }}
          onPasteGps={() => pasteGpsTo(ctxMenu.targetIds)}
          onAssignGps={() => setGpsAssignIds(ctxMenu.targetIds)}
          onNotify={showToast}
          hiddenView={!!filter.hiddenOnly}
          onToggleHidden={() => toggleHidden(ctxMenu.targetIds)}
          onForget={() =>
            setConfirmForget({
              ids: ctxMenu.targetIds,
              count: ctxMenu.targetIds.length,
            })
          }
        />
      )}

      {confirmForget && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-[90] flex items-center justify-center bg-black/60"
        >
          <div className="w-[420px] rounded-lg border border-[#2A2F3A] bg-[#16181C] p-5 text-[13px] text-[#D7DBE3] shadow-2xl">
            <div className="mb-2 text-[15px] font-semibold text-white">Remove missing files from Folio?</div>
            <p className="mb-4 text-[#9AA1AF]">
              {confirmForget.ids
                ? 'Selected files that are no longer on disk will be removed from Folio.'
                : `${confirmForget.count.toLocaleString()} file(s) are no longer on disk and will be removed from Folio.`}{' '}
              Their ratings, tags and GPS stored in Folio are deleted. Your photos and drives are never touched,
              and files on offline drives are kept.
            </p>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                className="rounded border border-[#2A2F3A] px-3 py-1.5 hover:bg-[#22262E]"
                onClick={() => setConfirmForget(null)}
              >
                Keep them
              </button>
              <button
                type="button"
                className="rounded bg-[#E5A93B] px-3 py-1.5 font-semibold text-[#1B1405]"
                onClick={doForget}
              >
                Remove
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Copied-GPS indicator */}
      {copiedGpsSource && copiedGpsLabel && (
        <div
          role="status"
          className="fixed bottom-4 left-4 z-40 flex items-center gap-2 rounded-md border border-[#4ADE80]/50 bg-[#0F2A1A] px-3 py-2 text-[12px] text-[#4ADE80] shadow-xl"
        >
          <MapPin className="h-3.5 w-3.5" />
          <span className="max-w-[220px] truncate">GPS copied: {copiedGpsLabel}</span>
          <button
            type="button"
            disabled={selectedIds.size === 0}
            onClick={handlePasteCopiedGps}
            className="rounded bg-[#4ADE80] px-2 py-0.5 font-semibold text-[#0B1F13] disabled:opacity-40"
          >
            Paste to {selectedIds.size || 'selected'}
          </button>
          <button
            type="button"
            aria-label="Clear copied GPS"
            onClick={() => setCopiedGpsSource(null)}
            className="rounded px-1 text-[#86EFAC] hover:text-white"
          >
            ✕
          </button>
        </div>
      )}

      {/* GPS Assign Modal */}
      {gpsAssignIds && (
        <GpsAssignModal
          mediaIds={gpsAssignIds}
          geotaggedMedia={mapMedia.filter((m) => m.lat !== null && m.lon !== null)}
          copiedGpsSource={copiedGpsSource}
          onClose={() => setGpsAssignIds(null)}
          onSaved={async () => {
            showToast(`Updated GPS for ${gpsAssignIds.length} item(s)`);
            setSelectedIds(new Set());
            await refreshAll();
          }}
        />
      )}

      {/* Library Watched Folders & SQLite Schema Modal */}
      {showLibraryModal && (
        <LibrarySchemaModal
          roots={bootstrap?.roots ?? []}
          stats={bootstrap?.stats ?? null}
          schemaSql={bootstrap?.schemaSql ?? ''}
          recentScans={bootstrap?.recentScans ?? []}
          lastRescan={lastRescan}
          exiftoolAvailable={bootstrap?.exiftoolAvailable ?? false}
          exiftoolPath={bootstrap?.exiftoolPath ?? null}
          ffmpegAvailable={bootstrap?.ffmpegAvailable ?? false}
          ffmpegPath={bootstrap?.ffmpegPath ?? null}
          faceModels={bootstrap?.faceModels ?? null}
          onRescan={() => handleRescan()}
          onRefresh={refreshAll}
          onClose={() => setShowLibraryModal(false)}
        />
      )}
    </div>
  );
}
