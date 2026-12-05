import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Film, Image as ImageIcon, MapPin, Play, Star } from 'lucide-react';
import { computeVirtualGrid } from '../lib/virtualGrid';
import { formatDuration } from '../lib/slideshow';
import type { MediaItem } from '../types';

interface VirtualMediaGridProps {
  itemsByIndex: Map<number, MediaItem>;
  totalCount: number;
  totalLibraryCount: number;
  thumbSize: number;
  selectedIds: Set<number>;
  loading: boolean;
  onVisibleRangeChange?: (startIndex: number, endIndex: number) => void;
  onOpenItem: (index: number) => void;
  onToggleSelect: (id: number, index: number, shiftKey: boolean) => void;
  onClearFilters: () => void;
  onAddFolder: () => void;
  onItemContextMenu?: (item: MediaItem, index: number, x: number, y: number) => void;
  /** Scroll so this item index is in the first visible row; change `nonce` to re-trigger. */
  scrollTo?: { index: number; nonce: number } | null;
}

const GAP = 10;
const PADDING = 20;

export const VirtualMediaGrid: React.FC<VirtualMediaGridProps> = ({
  itemsByIndex,
  totalCount,
  totalLibraryCount,
  thumbSize,
  selectedIds,
  loading,
  onVisibleRangeChange,
  onOpenItem,
  onToggleSelect,
  onClearFilters,
  onAddFolder,
  onItemContextMenu,
  scrollTo,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [viewport, setViewport] = useState({ width: 1100, height: 760 });
  const [scrollTop, setScrollTop] = useState(0);
  const [activeMotionId, setActiveMotionId] = useState<number | null>(null);
  const [failedThumbIds, setFailedThumbIds] = useState<Set<number>>(new Set());

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const updateSize = () => {
      setViewport({
        width: Math.max(240, el.clientWidth - PADDING * 2),
        height: Math.max(240, el.clientHeight),
      });
    };
    updateSize();
    const ro = new ResizeObserver(updateSize);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Reset scroll when filtered result count shrinks dramatically
  useEffect(() => {
    const el = containerRef.current;
    if (el && scrollTop > 0 && totalCount < 100) {
      el.scrollTop = 0;
      setScrollTop(0);
    }
  }, [totalCount]);

  const metrics = useMemo(
    () =>
      computeVirtualGrid({
        containerWidth: viewport.width,
        containerHeight: viewport.height,
        scrollTop,
        itemCount: totalCount,
        targetThumbSize: thumbSize,
        gap: GAP,
        overscanRows: 3,
      }),
    [viewport.width, viewport.height, scrollTop, totalCount, thumbSize]
  );

  useEffect(() => {
    const el = containerRef.current;
    if (!el || !scrollTo) return;
    const row = Math.floor(scrollTo.index / Math.max(1, metrics.columns));
    el.scrollTop = row * metrics.rowHeight;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [scrollTo?.nonce]);

  // Trigger SQLite page fetches whenever the visible index window changes
  useEffect(() => {
    if (totalCount > 0 && metrics.endIndex >= metrics.startIndex && onVisibleRangeChange) {
      onVisibleRangeChange(metrics.startIndex, metrics.endIndex);
    }
  }, [totalCount, metrics.startIndex, metrics.endIndex, onVisibleRangeChange]);

  const visibleSlice = useMemo(() => {
    if (metrics.endIndex < metrics.startIndex) return [];
    const list: { item: MediaItem | undefined; index: number; top: number; left: number }[] = [];
    for (let i = metrics.startIndex; i <= metrics.endIndex; i++) {
      const row = Math.floor(i / metrics.columns);
      const col = i % metrics.columns;
      list.push({
        item: itemsByIndex.get(i),
        index: i,
        top: row * metrics.rowHeight,
        left: col * (metrics.cellSize + GAP),
      });
    }
    return list;
  }, [itemsByIndex, metrics]);

  if (loading && totalCount === 0) {
    return (
      <div className="grid grid-cols-2 gap-3 p-5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
        {Array.from({ length: 15 }).map((_, i) => (
          <div
            key={i}
            className="aspect-square animate-pulse rounded-md bg-[#1C1F26]"
          />
        ))}
      </div>
    );
  }

  if (!loading && totalCount === 0) {
    if (totalLibraryCount === 0) {
      return (
        <div className="flex flex-1 flex-col items-center justify-center p-12 text-center">
          <p className="text-[16px] font-semibold text-white">Your Folio library is empty</p>
          <p className="mt-2 max-w-md text-[13px] leading-relaxed text-[#8B93A3]">
            Add any local folder, external drive, or NAS path. Folio indexes JPG, HEIC, PNG, MP4, and MOV files in place without ever modifying or copying your originals.
          </p>
          <button
            type="button"
            onClick={onAddFolder}
            className="mt-5 rounded-md bg-[#E5A93B] px-4 py-2 text-[13px] font-semibold text-[#111214] transition-colors hover:bg-[#F0B84C]"
          >
            Add Watched Folder
          </button>
        </div>
      );
    }

    return (
      <div className="flex flex-1 flex-col items-center justify-center p-12 text-center">
        <p className="text-[15px] font-medium text-[#E5E7EB]">No media matches the current filters</p>
        <p className="mt-1.5 text-[13px] text-[#8B93A3]">
          Try clearing one of the active folder, tag, GPS, date, or rating filters.
        </p>
        <button
          type="button"
          onClick={onClearFilters}
          className="mt-4 rounded-md bg-[#252932] px-4 py-2 text-[13px] font-medium text-white transition-colors hover:bg-[#313642]"
        >
          Reset Filters
        </button>
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
      data-testid="virtual-media-grid"
      className="relative flex-1 overflow-y-auto overflow-x-hidden bg-[#111214]"
    >
      <div
        className="relative mx-auto"
        style={{
          height: `${metrics.totalHeight + PADDING * 2}px`,
          width: `${viewport.width + PADDING * 2}px`,
        }}
      >
        <div
          className="relative"
          style={{
            transform: `translate3d(${PADDING}px, ${PADDING}px, 0)`,
          }}
        >
          {visibleSlice.map(({ item, index, top, left }) => {
            if (!item) {
              return (
                <div
                  key={`slot-${index}`}
                  style={{
                    position: 'absolute',
                    top: `${top}px`,
                    left: `${left}px`,
                    width: `${metrics.cellSize}px`,
                    height: `${metrics.cellSize}px`,
                  }}
                  className="animate-pulse rounded-[6px] bg-[#181B20] ring-1 ring-[#252932]"
                />
              );
            }

            const isSelected = selectedIds.has(item.id);
            const hasMotion = Boolean(
              (item.is_live_photo || item.is_motion_photo) &&
                item.motion_url &&
                !item.is_offline &&
                !item.is_missing
            );
            const showMotionVideo = hasMotion && activeMotionId === item.id;
            const showPlaceholder =
              !item.thumb_ready || !item.thumb_url || failedThumbIds.has(item.id);

            return (
              <div
                key={item.id}
                style={{
                  position: 'absolute',
                  top: `${top}px`,
                  left: `${left}px`,
                  width: `${metrics.cellSize}px`,
                  height: `${metrics.cellSize}px`,
                }}
                onMouseEnter={() => {
                  if (hasMotion) setActiveMotionId(item.id);
                }}
                onMouseLeave={() => {
                  if (activeMotionId === item.id) setActiveMotionId(null);
                }}
                onPointerDown={() => {
                  if (hasMotion) setActiveMotionId(item.id);
                }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  onItemContextMenu?.(item, index, e.clientX, e.clientY);
                }}
                className={`group overflow-hidden rounded-[6px] bg-[#181B20] transition-[box-shadow] duration-150 ${
                  isSelected
                    ? 'ring-2 ring-[#E5A93B] ring-offset-2 ring-offset-[#111214]'
                    : 'ring-1 ring-[#252932] hover:ring-[#4A5161]'
                }`}
              >
                {/* Main click opens viewer */}
                <button
                  type="button"
                  onClick={(e) => {
                    if (e.metaKey || e.ctrlKey || e.shiftKey) {
                      onToggleSelect(item.id, index, e.shiftKey);
                    } else {
                      onOpenItem(index);
                    }
                  }}
                  aria-label={`Open ${item.filename}`}
                  className="relative block h-full w-full focus:outline-none focus-visible:ring-2 focus-visible:ring-[#E5A93B]"
                >
                  {showPlaceholder ? (
                    <div className="flex h-full w-full flex-col items-center justify-center gap-1.5 bg-[#181B20] px-3 text-[#6E7584]">
                      {item.media_type === 'video' ? (
                        <Film className="h-6 w-6 opacity-60" />
                      ) : (
                        <ImageIcon className="h-6 w-6 opacity-60" />
                      )}
                      <span className="font-mono text-[10px] tracking-wide uppercase">
                        {item.thumb_ready ? item.format : 'Indexing preview…'}
                      </span>
                    </div>
                  ) : (
                    <img
                      src={item.thumb_url}
                      alt={item.filename}
                      loading="lazy"
                      decoding="async"
                      referrerPolicy="no-referrer"
                      onError={() =>
                        setFailedThumbIds((prev) => {
                          if (prev.has(item.id)) return prev;
                          const next = new Set(prev);
                          next.add(item.id);
                          return next;
                        })
                      }
                      className="h-full w-full object-cover transition-transform duration-200 group-hover:scale-[1.02]"
                    />
                  )}

                  {showMotionVideo && item.motion_url && (
                    <video
                      src={item.motion_url}
                      autoPlay
                      loop
                      muted
                      playsInline
                      className="pointer-events-none absolute inset-0 h-full w-full object-cover"
                    />
                  )}
                </button>

                {/* Selection Checkbox */}
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onToggleSelect(item.id, index, e.shiftKey);
                  }}
                  aria-label={`${isSelected ? 'Deselect' : 'Select'} ${item.filename}`}
                  aria-pressed={isSelected}
                  className={`absolute left-2 top-2 flex h-6 w-6 items-center justify-center rounded border transition-opacity ${
                    isSelected
                      ? 'border-[#E5A93B] bg-[#E5A93B] text-[#111214] opacity-100'
                      : 'border-white/60 bg-black/45 text-transparent opacity-0 hover:border-white group-hover:opacity-100 focus:opacity-100'
                  }`}
                >
                  <Check className="h-3.5 w-3.5 stroke-[2.5]" />
                </button>

                {/* Top-right status & format overlays */}
                <div className="pointer-events-none absolute right-2 top-2 flex flex-wrap justify-end gap-1">
                  {item.is_offline && (
                    <div className="rounded bg-black/80 px-1.5 py-0.5 font-mono text-[10px] text-[#E5A93B]">
                      Offline
                    </div>
                  )}
                  {item.is_missing && !item.is_offline && (
                    <div className="rounded bg-[#450A0A]/90 px-1.5 py-0.5 font-mono text-[10px] text-[#FCA5A5]">
                      Missing
                    </div>
                  )}
                  {item.is_live_photo && (
                    <div className="rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] text-white">
                      Live
                    </div>
                  )}
                  {item.is_motion_photo && !item.is_live_photo && (
                    <div className="rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] text-white">
                      Motion
                    </div>
                  )}
                  {item.is_hdr && (
                    <div className="rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] text-[#D7DBE3]">
                      HDR
                    </div>
                  )}
                  {item.media_type === 'video' && (
                    <div className="flex items-center gap-1 rounded bg-black/75 px-1.5 py-0.5 font-mono text-[11px] tabular-nums text-white">
                      <Play className="h-2.5 w-2.5 fill-white" />
                      <span>{formatDuration(item.duration_sec)}</span>
                    </div>
                  )}
                </div>

                {/* Bottom scrim with filename, rating, and GPS glyph */}
                <div className="pointer-events-none absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/85 via-black/45 to-transparent px-2.5 pb-2 pt-7 opacity-95 transition-opacity">
                  <div className="flex items-end justify-between gap-2">
                    <div className="min-w-0">
                      <p className="truncate text-[11px] font-medium text-white/95">
                        {item.filename}
                      </p>
                      <div className="mt-0.5 flex items-center gap-1.5 text-[10px] text-white/75">
                        <span className="font-mono">{item.format}</span>
                        {item.rating > 0 && (
                          <>
                            <span aria-hidden="true">·</span>
                            <span className="inline-flex items-center gap-0.5 text-[#E5A93B]">
                              <Star className="h-2.5 w-2.5 fill-[#E5A93B]" />
                              <span className="font-mono tabular-nums">{item.rating}</span>
                            </span>
                          </>
                        )}
                      </div>
                    </div>
                    {item.lat !== null && item.lon !== null && (
                      <MapPin
                        className="h-3 w-3 shrink-0 text-white/80"
                        aria-hidden="true"
                      />
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};
