import React, { useMemo, useRef, useState } from 'react';
import type { TimelineBucket } from '../types';

interface TimelineRulerProps {
  buckets: TimelineBucket[];
  totalCount: number;
  /** Index of the first visible item in the grid. */
  currentIndex: number;
  onJump: (index: number) => void;
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

export function bucketLabel(ym: string): string {
  const [y, m] = ym.split('-');
  const mi = Number(m) - 1;
  if (!y || Number.isNaN(mi) || mi < 0 || mi > 11) return ym || 'Unknown date';
  return `${MONTHS[mi]} ${y}`;
}

/** Bucket containing grid index `idx` (buckets are sorted by offset). */
export function bucketAt(buckets: TimelineBucket[], idx: number): TimelineBucket | null {
  if (buckets.length === 0) return null;
  let lo = 0;
  let hi = buckets.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (buckets[mid].offset <= idx) lo = mid;
    else hi = mid - 1;
  }
  return buckets[lo];
}

/**
 * Narrow scrub bar on the right of the grid. Years are placed in proportion to how many items they
 * hold, so dragging maps directly onto the grid. Click or drag to jump; the tooltip shows Month Year.
 */
export const TimelineRuler: React.FC<TimelineRulerProps> = ({ buckets, totalCount, currentIndex, onJump }) => {
  const ref = useRef<HTMLDivElement | null>(null);
  const [hover, setHover] = useState<{ y: number; label: string } | null>(null);
  const dragging = useRef(false);

  const yearMarks = useMemo(() => {
    if (totalCount <= 0) return [] as { year: string; pct: number }[];
    const out: { year: string; pct: number }[] = [];
    let lastPct = -10;
    for (const b of buckets) {
      const year = b.ym.slice(0, 4);
      if (out.length && out[out.length - 1].year === year) continue;
      const pct = (b.offset / totalCount) * 100;
      if (pct - lastPct < 3.2) continue; // keep labels from overlapping
      out.push({ year, pct });
      lastPct = pct;
    }
    return out;
  }, [buckets, totalCount]);

  if (buckets.length === 0 || totalCount <= 0) return null;

  const indexForEvent = (clientY: number) => {
    const el = ref.current;
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const frac = Math.min(1, Math.max(0, (clientY - r.top) / r.height));
    const idx = Math.min(totalCount - 1, Math.floor(frac * totalCount));
    return { idx, y: clientY - r.top };
  };

  const update = (clientY: number, jump: boolean) => {
    const hit = indexForEvent(clientY);
    if (!hit) return;
    const b = bucketAt(buckets, hit.idx);
    if (!b) return;
    setHover({ y: hit.y, label: bucketLabel(b.ym) });
    if (jump) onJump(b.offset);
  };

  const cur = bucketAt(buckets, currentIndex);
  const curPct = Math.min(100, (currentIndex / totalCount) * 100);

  return (
    <div
      ref={ref}
      role="slider"
      aria-label="Timeline"
      aria-valuemin={0}
      aria-valuemax={totalCount}
      aria-valuenow={currentIndex}
      aria-valuetext={cur ? bucketLabel(cur.ym) : undefined}
      tabIndex={0}
      data-testid="timeline-ruler"
      className="relative w-12 shrink-0 cursor-pointer select-none border-l border-[#242830] bg-[#14161A]"
      onPointerDown={(e) => {
        dragging.current = true;
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        update(e.clientY, true);
      }}
      onPointerMove={(e) => update(e.clientY, dragging.current)}
      onPointerUp={() => {
        dragging.current = false;
      }}
      onPointerLeave={() => {
        if (!dragging.current) setHover(null);
      }}
      onKeyDown={(e) => {
        if (!cur) return;
        const i = buckets.indexOf(cur);
        if (e.key === 'ArrowDown' && i < buckets.length - 1) onJump(buckets[i + 1].offset);
        if (e.key === 'ArrowUp' && i > 0) onJump(buckets[i - 1].offset);
      }}
    >
      {yearMarks.map((m) => (
        <div
          key={m.year}
          className="pointer-events-none absolute right-1.5 font-mono text-[10px] text-[#6E7584]"
          style={{ top: `calc(${m.pct}% + 2px)` }}
        >
          {m.year}
        </div>
      ))}
      <div
        className="pointer-events-none absolute left-0 right-0 h-[3px] bg-[#E5A93B]"
        style={{ top: `${curPct}%` }}
      />
      {hover && (
        <div
          className="pointer-events-none absolute right-full z-20 mr-2 -translate-y-1/2 whitespace-nowrap rounded bg-[#E5A93B] px-2 py-1 text-[12px] font-semibold text-[#111214] shadow-lg"
          style={{ top: hover.y }}
        >
          {hover.label}
        </div>
      )}
    </div>
  );
};
