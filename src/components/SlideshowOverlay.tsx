import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight, Pause, Play, Shuffle, X } from 'lucide-react';
import { buildSlideshowOrder, formatDisplayDate, getNextSlidePosition } from '../lib/slideshow';
import type { MediaItem } from '../types';

interface SlideshowOverlayProps {
  items: MediaItem[];
  initialIndex?: number;
  sourceLabel: string;
  onClose: () => void;
}

export const SlideshowOverlay: React.FC<SlideshowOverlayProps> = ({
  items,
  initialIndex = 0,
  sourceLabel,
  onClose,
}) => {
  const [shuffle, setShuffle] = useState(false);
  const [photoDurationSec, setPhotoDurationSec] = useState(5);
  const [playing, setPlaying] = useState(true);
  const [pos, setPos] = useState(0);
  const [visible, setVisible] = useState(true);
  const videoRef = useRef<HTMLVideoElement | null>(null);

  const order = useMemo(
    () => buildSlideshowOrder(items.length, shuffle, initialIndex),
    [items.length, shuffle, initialIndex]
  );

  // Reset position when order changes
  useEffect(() => {
    setPos(0);
  }, [order]);

  const currentItem = items[order[pos] ?? 0];

  const transitionTo = useCallback(
    (delta: 1 | -1) => {
      if (order.length <= 1) return;
      setVisible(false);
      window.setTimeout(() => {
        setPos((prev) => getNextSlidePosition(prev, order.length, delta));
        setVisible(true);
      }, 280);
    },
    [order.length]
  );

  // Photo auto-advance timer; videos NEVER get cut short — they advance via onEnded!
  useEffect(() => {
    if (!playing || !currentItem || currentItem.media_type === 'video' || order.length <= 1) {
      return;
    }
    const timer = window.setTimeout(() => {
      transitionTo(1);
    }, photoDurationSec * 1000);
    return () => window.clearTimeout(timer);
  }, [playing, currentItem, photoDurationSec, pos, order.length, transitionTo]);

  // Keep video playback synced with play/pause toggle
  useEffect(() => {
    const vid = videoRef.current;
    if (!vid) return;
    if (playing) {
      vid.play().catch(() => {});
    } else {
      vid.pause();
    }
  }, [playing, currentItem?.id]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        transitionTo(1);
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        transitionTo(-1);
      } else if (e.key === ' ') {
        e.preventDefault();
        setPlaying((p) => !p);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose, transitionTo]);

  if (!currentItem) return null;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Slideshow"
      className="fixed inset-0 z-50 flex flex-col bg-black text-white"
    >
      {/* Main Fade Stage */}
      <div className="relative flex flex-1 items-center justify-center overflow-hidden p-8">
        <div
          className={`flex h-full w-full items-center justify-center transition-opacity duration-500 ease-out ${
            visible ? 'opacity-100' : 'opacity-0'
          }`}
        >
          {currentItem.media_type === 'video' ? (
            <video
              ref={videoRef}
              key={currentItem.id}
              src={currentItem.media_url}
              autoPlay={playing}
              playsInline
              onEnded={() => {
                if (playing) transitionTo(1);
              }}
              className="max-h-full max-w-full rounded object-contain"
            />
          ) : (
            <img
              key={currentItem.id}
              src={currentItem.media_url}
              alt={currentItem.filename}
              referrerPolicy="no-referrer"
              className="max-h-full max-w-full select-none object-contain"
            />
          )}
        </div>
      </div>

      {/* Clean Bottom Slideshow Controls */}
      <div className="flex flex-wrap items-center justify-between gap-4 border-t border-white/10 bg-black/85 px-6 py-3.5 backdrop-blur-sm">
        <div className="min-w-0">
          <p className="truncate text-[13px] font-medium text-white">{currentItem.filename}</p>
          <p className="mt-0.5 text-[11px] text-[#9CA3AF]">
            <span>{sourceLabel}</span>
            <span aria-hidden="true"> · </span>
            <span className="font-mono tabular-nums">{formatDisplayDate(currentItem.taken_at)}</span>
            {currentItem.location_name && (
              <>
                <span aria-hidden="true"> · </span>
                <span>{currentItem.location_name}</span>
              </>
            )}
            {currentItem.media_type === 'video' && (
              <>
                <span aria-hidden="true"> · </span>
                <span className="text-[#E5A93B]">Video plays full length</span>
              </>
            )}
          </p>
        </div>

        <div className="flex items-center gap-3">
          <span className="font-mono text-[12px] tabular-nums text-[#9CA3AF]">
            {pos + 1} / {order.length}
          </span>

          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => transitionTo(-1)}
              aria-label="Previous slide"
              className="flex h-8 w-8 items-center justify-center rounded-md text-[#D1D5DB] hover:bg-white/10 hover:text-white"
            >
              <ChevronLeft className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={() => setPlaying((p) => !p)}
              aria-label={playing ? 'Pause slideshow' : 'Resume slideshow'}
              className="flex h-8 w-8 items-center justify-center rounded-md bg-[#E5A93B] text-[#111214] hover:bg-[#F0B84C]"
            >
              {playing ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4 fill-[#111214]" />}
            </button>
            <button
              type="button"
              onClick={() => transitionTo(1)}
              aria-label="Next slide"
              className="flex h-8 w-8 items-center justify-center rounded-md text-[#D1D5DB] hover:bg-white/10 hover:text-white"
            >
              <ChevronRight className="h-4 w-4" />
            </button>
          </div>

          <label className="flex items-center gap-1.5 text-[12px] text-[#9CA3AF]">
            <span>Photo</span>
            <select
              aria-label="Photo slide duration"
              value={photoDurationSec}
              onChange={(e) => setPhotoDurationSec(Number(e.target.value))}
              className="h-8 rounded border border-white/15 bg-[#181B21] px-2 font-mono text-[12px] text-white"
            >
              <option value={3}>3s</option>
              <option value={5}>5s</option>
              <option value={8}>8s</option>
              <option value={12}>12s</option>
            </select>
          </label>

          <button
            type="button"
            onClick={() => setShuffle((s) => !s)}
            aria-pressed={shuffle}
            aria-label="Toggle shuffle"
            className={`flex h-8 items-center gap-1.5 rounded-md px-2.5 text-[12px] transition-colors whitespace-nowrap ${
              shuffle
                ? 'bg-[#E5A93B]/20 text-[#E5A93B]'
                : 'text-[#9CA3AF] hover:bg-white/10 hover:text-white'
            }`}
          >
            <Shuffle className="h-3.5 w-3.5" />
            Shuffle
          </button>

          <button
            type="button"
            onClick={onClose}
            aria-label="Exit slideshow"
            className="flex h-8 items-center gap-1 rounded-md border border-white/15 px-3 text-[12px] text-white hover:bg-white/10 whitespace-nowrap"
          >
            <X className="h-3.5 w-3.5" />
            Exit
          </button>
        </div>
      </div>
    </div>
  );
};
