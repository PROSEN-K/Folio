import React, { useEffect, useRef, useState } from 'react';
import L from 'leaflet';
import {
  Check,
  ChevronLeft,
  ChevronRight,
  Copy,
  Info,
  MapPin,
  Play,
  Plus,
  Radio,
  ScanFace,
  Star,
  X,
} from 'lucide-react';
import { fetchMediaById, getTileUrlTemplate } from '../api';
import { formatDisplayDate, formatDuration, formatFileSize } from '../lib/slideshow';
import type { MediaItem, TagNode } from '../types';

interface MediaViewerProps {
  items: MediaItem[];
  currentIndex: number;
  allTagsFlat: TagNode[];
  onClose: () => void;
  onNavigate: (nextIndex: number) => void;
  onRate: (mediaId: number, rating: number) => void;
  onAddTag: (mediaId: number, tagId: number) => void;
  onRemoveTag: (mediaId: number, tagId: number) => void;
  onJumpToPerson: (personId: number) => void;
  onStartSlideshowFromHere: () => void;
  onOpenAssignGps: (mediaIds: number[]) => void;
  onCopyGpsSource: (media: MediaItem) => void;
  copiedGpsId?: number | null;
  onItemContextMenu?: (item: MediaItem, x: number, y: number) => void;
}

const MiniMap: React.FC<{ lat: number; lon: number; label: string | null }> = ({ lat, lon, label }) => {
  const mapElRef = useRef<HTMLDivElement | null>(null);
  const mapRef = useRef<L.Map | null>(null);

  useEffect(() => {
    const el = mapElRef.current;
    if (!el) return;
    if (mapRef.current) {
      mapRef.current.remove();
      mapRef.current = null;
    }

    const map = L.map(el, {
      center: [lat, lon],
      zoom: 12,
      zoomControl: false,
      attributionControl: false,
      dragging: false,
      scrollWheelZoom: false,
    });
    L.tileLayer(getTileUrlTemplate(), { maxZoom: 18 }).addTo(map);
    L.circleMarker([lat, lon], {
      radius: 7,
      color: '#111214',
      weight: 2,
      fillColor: '#E5A93B',
      fillOpacity: 1,
    }).addTo(map);

    mapRef.current = map;
    return () => {
      map.remove();
      mapRef.current = null;
    };
  }, [lat, lon]);

  return (
    <div className="overflow-hidden rounded-md border border-[#282D37]">
      <div ref={mapElRef} className="h-36 w-full" aria-label={`Mini map for ${label || 'location'}`} />
    </div>
  );
};

export const MediaViewer: React.FC<MediaViewerProps> = ({
  items,
  currentIndex,
  allTagsFlat,
  onClose,
  onNavigate,
  onRate,
  onAddTag,
  onRemoveTag,
  onJumpToPerson,
  onStartSlideshowFromHere,
  onOpenAssignGps,
  onCopyGpsSource,
  copiedGpsId,
  onItemContextMenu,
}) => {
  const baseItem = items[currentIndex];
  const [detailedItem, setDetailedItem] = useState<MediaItem | null>(baseItem ?? null);
  const [showInfo, setShowInfo] = useState(true);
  const [showFaces, setShowFaces] = useState(true);
  const [addingTagId, setAddingTagId] = useState<string>('');

  // Playback & format fallback state (reset per item)
  const [imgFallbackLevel, setImgFallbackLevel] = useState<0 | 1 | 2>(0);
  const [useH264Fallback, setUseH264Fallback] = useState(false);
  const [videoError, setVideoError] = useState(false);
  const [playingMotion, setPlayingMotion] = useState(false);
  const [motionUseH264, setMotionUseH264] = useState(false);

  // Hydrate full metadata/tags/faces when opening
  useEffect(() => {
    if (!baseItem) return;
    setDetailedItem(baseItem);
    setImgFallbackLevel(0);
    setUseH264Fallback(false);
    setVideoError(false);
    setPlayingMotion(false);
    setMotionUseH264(false);
    let cancelled = false;
    fetchMediaById(baseItem.id)
      .then((fresh) => {
        if (!cancelled) setDetailedItem(fresh);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [baseItem?.id, baseItem?.rating, baseItem?.lat, baseItem?.lon, baseItem?.tags?.length]);

  useEffect(() => {
    const handleKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        if (currentIndex < items.length - 1) onNavigate(currentIndex + 1);
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        if (currentIndex > 0) onNavigate(currentIndex - 1);
      } else if (e.key === 'i' || e.key === 'I') {
        setShowInfo((v) => !v);
      } else if (e.key === 'f' || e.key === 'F') {
        setShowFaces((v) => !v);
      } else if (e.key >= '0' && e.key <= '5' && baseItem) {
        onRate(baseItem.id, Number(e.key));
      }
    };
    window.addEventListener('keydown', handleKey);
    return () => window.removeEventListener('keydown', handleKey);
  }, [currentIndex, items.length, onClose, onNavigate, onRate, baseItem]);

  const item = detailedItem ?? baseItem;
  if (!item) return null;

  const availableTags = allTagsFlat.filter(
    (t) => !item.tags.some((assigned) => assigned.id === t.id)
  );

  const isUnavailable = item.is_offline || item.is_missing;
  const hasMotion = Boolean(
    (item.is_live_photo || item.is_motion_photo) && item.motion_url && !isUnavailable
  );

  const cachedPreviewSrc = item.preview_url || item.thumb_url;
  const photoSrc =
    imgFallbackLevel === 0
      ? item.full_preview_url || item.media_url
      : imgFallbackLevel === 1
        ? item.preview_url || item.thumb_url
        : item.thumb_url;

  const unavailableMessage = item.is_offline
    ? item.media_type === 'video'
      ? 'Drive offline — original video unavailable (showing cached 1024px poster frame; tags, ratings, and GPS stay editable)'
      : 'Drive offline — showing cached 1024px preview (tags, ratings, faces, and GPS stay editable)'
    : item.media_type === 'video'
      ? 'File missing on disk — original video unavailable (showing cached poster frame)'
      : 'File missing on disk — showing cached preview';

  const fileTechTokens = [
    item.format,
    `${item.width}×${item.height}`,
    formatFileSize(item.file_size),
    item.duration_sec ? formatDuration(item.duration_sec) : null,
    item.video_codec ? item.video_codec.toUpperCase() : null,
    item.is_hdr ? 'HDR' : null,
    item.is_live_photo ? 'Live Photo' : null,
    item.is_motion_photo && !item.is_live_photo ? 'Motion Photo' : null,
  ].filter(Boolean);

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={`Viewing ${item.filename}`}
      onContextMenu={(e) => {
        const tag = (e.target as HTMLElement).tagName;
        if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
        e.preventDefault();
        onItemContextMenu?.(item, e.clientX, e.clientY);
      }}
      className="fixed inset-0 z-50 flex flex-col bg-[#08090B] text-[#F3F4F6]"
    >
      {/* Top Viewer Toolbar */}
      <div className="flex h-12 shrink-0 items-center justify-between border-b border-[#1E222A] bg-[#0D0F12] px-4">
        <div className="flex min-w-0 items-center gap-3">
          <span className="truncate text-[13px] font-medium text-white">{item.filename}</span>
          <span aria-hidden="true" className="text-[#4B5262]">·</span>
          <span className="font-mono text-[12px] tabular-nums text-[#8B93A3]">
            {currentIndex + 1} / {items.length.toLocaleString()}
          </span>
          {item.is_offline && (
            <span className="rounded bg-[#2B2415] px-1.5 py-0.5 font-mono text-[10px] text-[#E5A93B]">
              Offline
            </span>
          )}
          {item.is_missing && !item.is_offline && (
            <span className="rounded bg-[#450A0A] px-1.5 py-0.5 font-mono text-[10px] text-[#FCA5A5]">
              Missing
            </span>
          )}
        </div>

        <div className="flex items-center gap-2">
          {hasMotion && (
            <button
              type="button"
              onClick={() => setPlayingMotion((v) => !v)}
              onPointerDown={() => setPlayingMotion(true)}
              aria-pressed={playingMotion}
              className={`flex h-8 items-center gap-1.5 rounded-md px-2.5 text-[12px] transition-colors whitespace-nowrap ${
                playingMotion
                  ? 'bg-[#E5A93B] font-semibold text-[#111214]'
                  : 'text-[#D7DBE3] hover:bg-[#1E222A] hover:text-white'
              }`}
            >
              <Radio className="h-3.5 w-3.5" />
              {item.is_live_photo ? 'Live' : 'Motion'}
            </button>
          )}
          <button
            type="button"
            onClick={onStartSlideshowFromHere}
            className="flex h-8 items-center gap-1.5 rounded-md px-2.5 text-[12px] text-[#D7DBE3] transition-colors hover:bg-[#1E222A] hover:text-white whitespace-nowrap"
          >
            <Play className="h-3.5 w-3.5" />
            Slideshow
          </button>
          {item.faces.length > 0 && (
            <button
              type="button"
              onClick={() => setShowFaces((v) => !v)}
              aria-pressed={showFaces}
              className={`flex h-8 items-center gap-1.5 rounded-md px-2.5 text-[12px] transition-colors whitespace-nowrap ${
                showFaces
                  ? 'bg-[#252932] text-[#E5A93B]'
                  : 'text-[#A1A7B3] hover:bg-[#1E222A] hover:text-white'
              }`}
            >
              <ScanFace className="h-3.5 w-3.5" />
              Faces
            </button>
          )}
          <button
            type="button"
            onClick={() => setShowInfo((v) => !v)}
            aria-pressed={showInfo}
            aria-label="Toggle info panel"
            className={`flex h-8 items-center gap-1.5 rounded-md px-2.5 text-[12px] transition-colors whitespace-nowrap ${
              showInfo
                ? 'bg-[#252932] text-white'
                : 'text-[#A1A7B3] hover:bg-[#1E222A] hover:text-white'
            }`}
          >
            <Info className="h-3.5 w-3.5" />
            Info
          </button>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close viewer"
            className="flex h-8 w-8 items-center justify-center rounded-md text-[#A1A7B3] transition-colors hover:bg-[#1E222A] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* Main Content Area + Collapsible Info Panel */}
      <div className="flex min-h-0 flex-1">
        {/* Media Stage */}
        <div className="relative flex flex-1 items-center justify-center overflow-hidden p-6">
          {currentIndex > 0 && (
            <button
              type="button"
              onClick={() => onNavigate(currentIndex - 1)}
              aria-label="Previous item"
              className="absolute left-4 z-10 flex h-10 w-10 items-center justify-center rounded-full bg-black/60 text-white transition-colors hover:bg-black/85"
            >
              <ChevronLeft className="h-5 w-5" />
            </button>
          )}

          {isUnavailable ? (
            <div className="flex flex-col items-center gap-3">
              {cachedPreviewSrc ? (
                <img
                  key={item.id}
                  src={cachedPreviewSrc}
                  alt={item.filename}
                  referrerPolicy="no-referrer"
                  className="max-h-[calc(100vh-148px)] max-w-full select-none rounded object-contain opacity-90"
                />
              ) : (
                <div className="flex h-64 w-96 items-center justify-center rounded border border-[#242830] bg-[#131519] text-[13px] text-[#8B93A3]">
                  No cached preview available
                </div>
              )}
              <p className="max-w-xl rounded bg-[#1A1D24] px-3.5 py-1.5 text-center text-[12px] text-[#E5A93B]">
                {unavailableMessage}
              </p>
            </div>
          ) : item.media_type === 'video' ? (
            videoError ? (
              <div className="flex flex-col items-center gap-3">
                {cachedPreviewSrc && (
                  <img
                    src={cachedPreviewSrc}
                    alt={item.filename}
                    referrerPolicy="no-referrer"
                    className="max-h-[calc(100vh-148px)] max-w-full select-none rounded object-contain opacity-85"
                  />
                )}
                <p className="max-w-lg rounded bg-[#1A1D24] px-3.5 py-1.5 text-center text-[12px] text-[#FCA5A5]">
                  This video could not be decoded in the embedded viewer (both original and H.264 SDR fallback failed).
                </p>
              </div>
            ) : (
              <div className="flex max-h-full max-w-full flex-col items-center gap-2">
                <video
                  key={`${item.id}-${useH264Fallback ? 'h264' : 'orig'}`}
                  src={useH264Fallback ? item.h264_url : item.media_url}
                  poster={cachedPreviewSrc || undefined}
                  controls
                  autoPlay
                  playsInline
                  onError={() => {
                    if (!useH264Fallback && item.h264_url) {
                      setUseH264Fallback(true);
                    } else {
                      setVideoError(true);
                    }
                  }}
                  className="max-h-[calc(100vh-132px)] max-w-full rounded bg-black shadow-2xl"
                />
                {useH264Fallback && (
                  <p className="rounded bg-[#1A1D24] px-2.5 py-1 text-[11px] text-[#A1A7B3]">
                    Playing cached H.264 SDR fallback preview
                  </p>
                )}
              </div>
            )
          ) : (
            <div className="relative inline-flex max-h-full max-w-full items-center justify-center">
              <img
                key={`${item.id}-${imgFallbackLevel}`}
                src={photoSrc}
                alt={item.filename}
                referrerPolicy="no-referrer"
                onError={() => {
                  if (imgFallbackLevel < 2) {
                    setImgFallbackLevel((lvl) => (lvl === 0 ? 1 : 2));
                  }
                }}
                className="max-h-[calc(100vh-96px)] max-w-full select-none object-contain"
              />

              {/* Live Photo / Samsung Motion Photo inline video overlay */}
              {playingMotion && item.motion_url && (
                <video
                  key={`${item.id}-motion-${motionUseH264 ? 'h264' : 'orig'}`}
                  src={motionUseH264 ? `${item.motion_url}?h264=1` : item.motion_url}
                  autoPlay
                  loop
                  playsInline
                  onError={() => {
                    if (!motionUseH264) {
                      setMotionUseH264(true);
                    } else {
                      setPlayingMotion(false);
                    }
                  }}
                  className="absolute inset-0 h-full w-full bg-black object-contain"
                />
              )}

              {/* Face bounding boxes */}
              {showFaces &&
                !playingMotion &&
                item.faces.map((face) => (
                  <div
                    key={face.id}
                    style={{
                      left: `${face.x * 100}%`,
                      top: `${face.y * 100}%`,
                      width: `${face.w * 100}%`,
                      height: `${face.h * 100}%`,
                    }}
                    className={`pointer-events-none absolute rounded border-2 ${
                      face.status === 'confirmed'
                        ? 'border-[#E5A93B]/90'
                        : 'border-dashed border-white/75'
                    }`}
                  >
                    <span className="absolute -bottom-6 left-0 whitespace-nowrap rounded bg-black/80 px-1.5 py-0.5 text-[11px] font-medium text-white">
                      {face.person_name ||
                        (face.suggested_person_name
                          ? `${face.suggested_person_name}? (${Math.round(face.confidence * 100)}%)`
                          : 'Unknown face')}
                    </span>
                  </div>
                ))}
            </div>
          )}

          {currentIndex < items.length - 1 && (
            <button
              type="button"
              onClick={() => onNavigate(currentIndex + 1)}
              aria-label="Next item"
              className="absolute right-4 z-10 flex h-10 w-10 items-center justify-center rounded-full bg-black/60 text-white transition-colors hover:bg-black/85"
            >
              <ChevronRight className="h-5 w-5" />
            </button>
          )}
        </div>

        {/* Right Info Inspector Panel */}
        {showInfo && (
          <aside
            aria-label="Media details"
            className="w-[320px] shrink-0 overflow-y-auto border-l border-[#1E222A] bg-[#131519] p-5"
          >
            {/* Rating */}
            <div className="mb-5">
              <div className="mb-1.5 flex items-center justify-between">
                <h3 className="text-[12px] font-semibold text-[#8B93A3]">Rating</h3>
                <span className="font-mono text-[11px] text-[#6E7584]">Keys 0–5</span>
              </div>
              <div className="flex items-center gap-1">
                {[1, 2, 3, 4, 5].map((star) => (
                  <button
                    key={star}
                    type="button"
                    onClick={() => onRate(item.id, item.rating === star ? 0 : star)}
                    aria-label={`Rate ${star} stars`}
                    className="flex h-8 w-8 items-center justify-center rounded hover:bg-[#1F232B]"
                  >
                    <Star
                      className={`h-4 w-4 ${
                        star <= item.rating
                          ? 'fill-[#E5A93B] text-[#E5A93B]'
                          : 'text-[#4B5262]'
                      }`}
                    />
                  </button>
                ))}
                {item.rating > 0 && (
                  <button
                    type="button"
                    onClick={() => onRate(item.id, 0)}
                    className="ml-2 text-[11px] text-[#8B93A3] hover:text-white"
                  >
                    Clear
                  </button>
                )}
              </div>
            </div>

            {/* Capture & EXIF */}
            <div className="mb-5 border-t border-[#22262E] pt-4">
              <h3 className="mb-2 text-[12px] font-semibold text-[#8B93A3]">Capture Details</h3>
              <dl className="space-y-1.5 text-[12px]">
                <div className="flex justify-between gap-2">
                  <dt className="text-[#7E8594]">Date</dt>
                  <dd className="text-right font-mono tabular-nums text-[#E5E7EB]">
                    {formatDisplayDate(item.taken_at)} · {item.taken_at.slice(11, 16)}
                    {item.taken_tz_offset ? ` (${item.taken_tz_offset})` : ''}
                  </dd>
                </div>
                {item.camera_model && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-[#7E8594]">Camera</dt>
                    <dd className="truncate text-[#E5E7EB]">{item.camera_model}</dd>
                  </div>
                )}
                {item.lens_model && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-[#7E8594]">Lens</dt>
                    <dd className="truncate text-[#C4C9D4]">{item.lens_model}</dd>
                  </div>
                )}
                {(item.focal_length || item.aperture || item.shutter_speed || item.iso) && (
                  <div className="flex justify-between gap-2">
                    <dt className="shrink-0 text-[#7E8594]">Exposure</dt>
                    <dd className="whitespace-nowrap text-right font-mono text-[11px] tabular-nums text-[#C4C9D4]">
                      {[
                        item.focal_length,
                        item.aperture,
                        item.shutter_speed,
                        item.iso ? `ISO ${item.iso}` : null,
                      ]
                        .filter(Boolean)
                        .join(' · ')}
                    </dd>
                  </div>
                )}
                <div className="flex justify-between gap-2">
                  <dt className="shrink-0 text-[#7E8594]">File</dt>
                  <dd className="text-right font-mono text-[11px] tabular-nums text-[#C4C9D4]">
                    {fileTechTokens.join(' · ')}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-[#7E8594]">Folder</dt>
                  <dd className="truncate font-mono text-[11px] text-[#9CA3AF]" title={item.rel_path}>
                    {item.folder_path}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-[#7E8594]">xxHash3</dt>
                  <dd className="font-mono text-[11px] text-[#6E7584]">
                    {item.content_hash.slice(0, 16)}
                  </dd>
                </div>
              </dl>
            </div>

            {/* Hierarchical Tags */}
            <div className="mb-5 border-t border-[#22262E] pt-4">
              <h3 className="mb-2 text-[12px] font-semibold text-[#8B93A3]">Tags</h3>
              {item.tags.length === 0 ? (
                <p className="text-[12px] text-[#6E7584]">No tags assigned</p>
              ) : (
                <ul className="space-y-1.5">
                  {item.tags.map((t) => (
                    <li
                      key={t.id}
                      className="flex items-center justify-between gap-2 text-[12px] text-[#D7DBE3]"
                    >
                      <span className="truncate">{t.full_path}</span>
                      <button
                        type="button"
                        onClick={() => onRemoveTag(item.id, t.id)}
                        aria-label={`Remove tag ${t.full_path}`}
                        className="text-[#6E7584] hover:text-white"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {availableTags.length > 0 && (
                <div className="mt-2.5 flex items-center gap-1.5">
                  <select
                    aria-label="Add tag to photo"
                    value={addingTagId}
                    onChange={(e) => setAddingTagId(e.target.value)}
                    className="h-8 min-w-0 flex-1 rounded-md border border-[#282D37] bg-[#1A1D23] px-2 text-[12px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
                  >
                    <option value="">Add hierarchical tag...</option>
                    {availableTags.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.full_path}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    disabled={!addingTagId}
                    onClick={() => {
                      if (!addingTagId) return;
                      onAddTag(item.id, Number(addingTagId));
                      setAddingTagId('');
                    }}
                    aria-label="Apply selected tag"
                    className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-[#252932] text-white hover:bg-[#323846] disabled:opacity-40"
                  >
                    <Plus className="h-3.5 w-3.5" />
                  </button>
                </div>
              )}
            </div>

            {/* People */}
            <div className="mb-5 border-t border-[#22262E] pt-4">
              <h3 className="mb-2 text-[12px] font-semibold text-[#8B93A3]">People</h3>
              {item.faces.length === 0 ? (
                <p className="text-[12px] text-[#6E7584]">No faces detected</p>
              ) : (
                <div className="space-y-2">
                  {item.faces.map((f) => (
                    <div key={f.id} className="flex items-center justify-between text-[12px]">
                      {f.person_id && f.person_name ? (
                        <button
                          type="button"
                          onClick={() => {
                            onClose();
                            onJumpToPerson(f.person_id!);
                          }}
                          className="font-medium text-[#E5E7EB] underline-offset-2 hover:text-[#E5A93B] hover:underline"
                        >
                          {f.person_name}
                        </button>
                      ) : (
                        <span className="text-[#9CA3AF]">
                          {f.suggested_person_name
                            ? `Suggested: ${f.suggested_person_name} (${Math.round(f.confidence * 100)}%)`
                            : 'Unassigned face'}
                        </span>
                      )}
                      <span className="font-mono text-[10px] text-[#6E7584]">{f.source}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Location & Mini-Map */}
            <div className="border-t border-[#22262E] pt-4">
              <div className="mb-2 flex items-center justify-between">
                <h3 className="text-[12px] font-semibold text-[#8B93A3]">Location</h3>
                <button
                  type="button"
                  onClick={() => onOpenAssignGps([item.id])}
                  className="text-[11px] font-medium text-[#E5A93B] hover:underline"
                >
                  {item.lat !== null ? 'Edit GPS' : 'Assign GPS'}
                </button>
              </div>
              {item.lat !== null && item.lon !== null ? (
                <div className="space-y-2">
                  <MiniMap lat={item.lat} lon={item.lon} label={item.location_name} />
                  <div className="flex items-center justify-between gap-2 text-[12px]">
                    <div className="min-w-0">
                      <p className="truncate text-[#E5E7EB]">{item.location_name || 'Tagged location'}</p>
                      <p className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                        {item.lat.toFixed(4)}°, {item.lon.toFixed(4)}°
                      </p>
                    </div>
                    <button
                      type="button"
                      onClick={() => onCopyGpsSource(item)}
                      title="Copy GPS coordinates to apply to other photos"
                      className={`flex h-7 items-center gap-1 rounded border px-2 text-[11px] whitespace-nowrap ${
                        copiedGpsId === item.id
                          ? 'border-[#4ADE80]/60 bg-[#4ADE80]/15 text-[#4ADE80]'
                          : 'border-[#2A2F3A] text-[#C4C9D4] hover:bg-[#22262E] hover:text-white'
                      }`}
                    >
                      {copiedGpsId === item.id ? <Check className="h-3 w-3" /> : <Copy className="h-3 w-3" />}
                      {copiedGpsId === item.id ? 'GPS copied' : 'Copy GPS'}
                    </button>
                  </div>
                </div>
              ) : (
                <div className="flex items-center justify-between rounded-md border border-[#242830] bg-[#181B20] px-3 py-2.5 text-[12px] text-[#8B93A3]">
                  <span className="flex items-center gap-2">
                    <MapPin className="h-3.5 w-3.5" />
                    No GPS coordinates
                  </span>
                </div>
              )}
            </div>
          </aside>
        )}
      </div>
    </div>
  );
};
