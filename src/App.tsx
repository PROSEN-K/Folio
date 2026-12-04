import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Play } from 'lucide-react';
import {
  addTagToMedia,
  addWatchedRoot,
  assignMediaGps,
  fetchBootstrap,
  fetchMedia,
  isTauriRuntime,
  pickNativeFolder,
  removeTagFromMedia,
  setMediaRating,
  subscribeScanEvents,
  triggerRescan,
  type BootstrapResponse,
} from './api';
import { BulkActionBar } from './components/BulkActionBar';
import { FaceReviewView } from './components/FaceReviewView';
import { FilterBar } from './components/FilterBar';
import { GpsAssignModal } from './components/GpsAssignModal';
import { LibrarySchemaModal } from './components/LibrarySchemaModal';
import { MapView } from './components/MapView';
import { MediaViewer } from './components/MediaViewer';
import { PeopleView } from './components/PeopleView';
import { Sidebar } from './components/Sidebar';
import { SlideshowOverlay } from './components/SlideshowOverlay';
import { TagManagerModal } from './components/TagManagerModal';
import { VirtualMediaGrid } from './components/VirtualMediaGrid';
import type {
  ActiveScreen,
  FolderNode,
  MediaFilter,
  MediaItem,
  PersonItem,
  RescanResult,
  ScanProgress,
  TagNode,
} from './types';

const DEFAULT_FILTER: MediaFilter = {
  q: '',
  folderId: null,
  tagId: null,
  personId: null,
  minRating: 0,
  mediaType: 'all',
  format: 'all',
  gps: 'all',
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
  const [media, setMedia] = useState<MediaItem[]>([]);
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

  // Background scan & progress state
  const [rescanning, setRescanning] = useState(false);
  const [scanProgress, setScanProgress] = useState<ScanProgress | null>(null);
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

  const loadMedia = useCallback(async (activeFilter: MediaFilter) => {
    setLoadingMedia(true);
    try {
      const res = await fetchMedia(activeFilter);
      setMedia(res.items);
      setQueryMs(res.queryMs);
    } finally {
      setLoadingMedia(false);
    }
  }, []);

  const loadMapMedia = useCallback(async () => {
    const res = await fetchMedia(DEFAULT_FILTER, true);
    setMapMedia(res.items);
  }, []);

  useEffect(() => {
    loadBootstrap();
  }, [loadBootstrap]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      loadMedia(filter);
    }, filter.q ? 140 : 0);
    return () => window.clearTimeout(timer);
  }, [filter, loadMedia]);

  useEffect(() => {
    if (screen === 'map' || gpsAssignIds !== null) {
      loadMapMedia();
    }
  }, [screen, gpsAssignIds, loadMapMedia]);

  const refreshAll = useCallback(async () => {
    await Promise.all([
      loadBootstrap(),
      loadMedia(filter),
      screen === 'map' ? loadMapMedia() : Promise.resolve(),
    ]);
  }, [loadBootstrap, loadMedia, loadMapMedia, filter, screen]);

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

  const allTagsFlat = useMemo(() => flattenTags(bootstrap?.tags ?? []), [bootstrap?.tags]);

  const activeContextLabel = useMemo(() => {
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
  }, [filter.personId, filter.tagId, filter.folderId, bootstrap, allTagsFlat]);

  const handleToggleSelect = useCallback(
    (id: number, index: number, shiftKey: boolean) => {
      setSelectedIds((prev) => {
        const next = new Set(prev);
        if (shiftKey && lastClickedIdxRef.current !== null) {
          const lo = Math.min(lastClickedIdxRef.current, index);
          const hi = Math.max(lastClickedIdxRef.current, index);
          for (let i = lo; i <= hi; i++) {
            if (media[i]) next.add(media[i].id);
          }
        } else {
          if (next.has(id)) next.delete(id);
          else next.add(id);
        }
        lastClickedIdxRef.current = index;
        return next;
      });
    },
    [media]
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
      showToast(
        `Scan finished in ${(res.durationMs / 1000).toFixed(2)}s · +${res.added} added, ${res.moved} moved, ${res.offline} offline, ${res.unchanged} unchanged`
      );
      await refreshAll();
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
    setMedia((prev) =>
      prev.map((m) => (mediaIds.includes(m.id) ? { ...m, rating } : m))
    );
    setViewerState((prev) =>
      prev
        ? {
            ...prev,
            items: prev.items.map((m) => (mediaIds.includes(m.id) ? { ...m, rating } : m)),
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

  const handlePasteCopiedGps = async () => {
    if (!copiedGpsSource || selectedIds.size === 0) return;
    await assignMediaGps({
      mediaIds: Array.from(selectedIds),
      copyFromMediaId: copiedGpsSource.id,
    });
    showToast(`Copied GPS from ${copiedGpsSource.filename} to ${selectedIds.size} item(s)`);
    setSelectedIds(new Set());
    await refreshAll();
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

  const handlePrimarySlideshowClick = () => {
    if (selectedIds.size > 0) {
      const selectedItems = media.filter((m) => selectedIds.has(m.id));
      startSlideshow(selectedItems, 0, `${selectedItems.length} Selected`);
    } else {
      startSlideshow(media, 0, activeContextLabel || 'Library');
    }
  };

  const handlePersonSlideshow = async (person: PersonItem) => {
    const res = await fetchMedia({ ...DEFAULT_FILTER, personId: person.id });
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
              setFilter((prev) => ({ ...prev, folderId, personId: null }));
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
                totalCount={media.length}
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
                totalCount={media.length}
                allTagsFlat={allTagsFlat}
                copiedGpsSource={copiedGpsSource}
                onBulkRate={(r) => handleRate(Array.from(selectedIds), r)}
                onBulkAddTag={(tagId) => handleAddTag(Array.from(selectedIds), tagId)}
                onOpenAssignGps={() => setGpsAssignIds(Array.from(selectedIds))}
                onPasteCopiedGps={handlePasteCopiedGps}
                onStartSlideshow={() => {
                  const sel = media.filter((m) => selectedIds.has(m.id));
                  startSlideshow(sel, 0, `${sel.length} Selected`);
                }}
                onSelectAll={() => setSelectedIds(new Set(media.map((m) => m.id)))}
                onClearSelection={() => setSelectedIds(new Set())}
              />

              <VirtualMediaGrid
                items={media}
                totalLibraryCount={bootstrap?.stats.totalMedia ?? 0}
                thumbSize={thumbSize}
                selectedIds={selectedIds}
                loading={loadingMedia}
                onOpenItem={(idx) => setViewerState({ items: media, index: idx })}
                onToggleSelect={handleToggleSelect}
                onClearFilters={() => {
                  setSelectedIds(new Set());
                  setFilter(DEFAULT_FILTER);
                }}
                onAddFolder={handlePickAndAddFolder}
              />
            </>
          )}

          {screen === 'map' && (
            <MapView
              allMedia={mapMedia}
              cachedTilesCount={bootstrap?.stats.cachedTilesCount ?? 0}
              onOpenViewer={(itemsList, idx) => setViewerState({ items: itemsList, index: idx })}
              onStartSlideshow={(itemsList) => startSlideshow(itemsList, 0, 'Map Cluster')}
              onGpsUpdated={async () => {
                await Promise.all([loadBootstrap(), loadMapMedia(), loadMedia(filter)]);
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
            showToast(`Copied GPS from ${m.filename} — select photos to paste`);
          }}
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

      {/* GPS Assign Modal */}
      {gpsAssignIds && (
        <GpsAssignModal
          mediaIds={gpsAssignIds}
          geotaggedMedia={mapMedia.filter((m) => m.lat !== null && m.lon !== null)}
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
          onRescan={() => handleRescan()}
          onRefresh={refreshAll}
          onClose={() => setShowLibraryModal(false)}
        />
      )}
    </div>
  );
}
