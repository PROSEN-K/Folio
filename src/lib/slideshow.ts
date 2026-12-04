/**
 * Build slideshow index order, optionally shuffled using deterministic PRNG seed or Math.random.
 */
export function buildSlideshowOrder(
  length: number,
  shuffle: boolean,
  startIndex = 0,
  rng: () => number = Math.random
): number[] {
  if (length <= 0) return [];
  const indices = Array.from({ length }, (_, i) => i);
  if (!shuffle) {
    const safeStart = Math.max(0, Math.min(length - 1, startIndex));
    return [...indices.slice(safeStart), ...indices.slice(0, safeStart)];
  }
  for (let i = indices.length - 1; i > 0; i--) {
    const j = Math.floor(rng() * (i + 1));
    const tmp = indices[i];
    indices[i] = indices[j];
    indices[j] = tmp;
  }
  return indices;
}

export function getNextSlidePosition(currentPos: number, total: number, delta: 1 | -1): number {
  if (total <= 0) return 0;
  return (currentPos + delta + total) % total;
}

export function formatDuration(seconds: number | null | undefined): string {
  if (!seconds || !Number.isFinite(seconds) || seconds <= 0) return '0:00';
  const totalSec = Math.round(seconds);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${mins}:${String(secs).padStart(2, '0')}`;
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 1024) return `${Math.max(0, Math.round(bytes))} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(0)} KB`;
  const mb = kb / 1024;
  return `${mb.toFixed(1)} MB`;
}

export function formatDisplayDate(iso: string): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleDateString('en-US', {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  });
}
