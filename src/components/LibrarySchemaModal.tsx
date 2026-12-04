import React, { useState } from 'react';
import { FolderPlus, Gauge, RefreshCw, Trash2, X } from 'lucide-react';
import { addWatchedRoot, removeWatchedRoot, toggleBenchmark } from '../api';
import type { LibraryStats, RescanResult, WatchedRoot } from '../types';

interface LibrarySchemaModalProps {
  roots: WatchedRoot[];
  stats: LibraryStats | null;
  schemaSql: string;
  recentScans: {
    id: number;
    root_label: string;
    finished_at: string;
    added_count: number;
    moved_count: number;
    deleted_count: number;
    unchanged_count: number;
  }[];
  lastRescan: RescanResult | null;
  onRescan: () => Promise<void>;
  onRefresh: () => Promise<void>;
  onClose: () => void;
}

export const LibrarySchemaModal: React.FC<LibrarySchemaModalProps> = ({
  roots,
  stats,
  schemaSql,
  recentScans,
  lastRescan,
  onRescan,
  onRefresh,
  onClose,
}) => {
  const [tab, setTab] = useState<'folders' | 'stack' | 'schema'>('folders');
  const [newLabel, setNewLabel] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [benchMsg, setBenchMsg] = useState<string | null>(null);

  const handleAddRoot = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newLabel.trim()) {
      setError('Enter a folder name to watch.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await addWatchedRoot(newLabel.trim());
      setNewLabel('');
      await onRefresh();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setBusy(false);
    }
  };

  const handleRemoveRoot = async (id: number) => {
    setBusy(true);
    setError(null);
    try {
      await removeWatchedRoot(id);
      await onRefresh();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setBusy(false);
    }
  };

  const handleToggleBenchmark = async () => {
    setBusy(true);
    setBenchMsg(null);
    try {
      const nextState = !stats?.benchmarkMode;
      const res = await toggleBenchmark(nextState);
      setBenchMsg(
        nextState
          ? `Indexed ${res.totalMedia.toLocaleString()} SQLite rows in ${res.durationMs}ms for 50k virtual-scroll verification.`
          : `Restored curated local archive (${res.totalMedia} items).`
      );
      await onRefresh();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Library folders, architecture, and SQLite schema"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4"
    >
      <div className="flex max-h-[86vh] w-full max-w-3xl flex-col overflow-hidden rounded-lg border border-[#2A2F3A] bg-[#16181C] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[#242830] px-5 py-3.5">
          <div className="flex items-center gap-6">
            <h2 className="text-[15px] font-semibold text-white">Library &amp; Architecture</h2>
            <div className="flex items-center gap-1 rounded-md bg-[#111214] p-0.5">
              {(
                [
                  ['folders', 'Watched Folders'],
                  ['stack', 'Desktop Stack'],
                  ['schema', 'SQLite Schema'],
                ] as const
              ).map(([key, label]) => (
                <button
                  key={key}
                  type="button"
                  onClick={() => setTab(key)}
                  className={`rounded px-2.5 py-1 text-[12px] font-medium transition-colors whitespace-nowrap ${
                    tab === key ? 'bg-[#252932] text-white' : 'text-[#8B93A3] hover:text-white'
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close library dialog"
            className="flex h-8 w-8 items-center justify-center rounded-md text-[#8B93A3] hover:bg-[#232730] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5">
          {tab === 'folders' && (
            <div className="space-y-6">
              {error && (
                <div className="rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3 py-2 text-[12px] text-[#FCA5A5]">
                  {error}
                </div>
              )}

              <div>
                <div className="mb-2 flex items-center justify-between">
                  <h3 className="text-[12px] font-semibold text-[#8B93A3]">
                    Watched Root Folders (Read-Only, Indexed In Place)
                  </h3>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={onRescan}
                    className="flex h-7 items-center gap-1.5 rounded bg-[#252932] px-2.5 text-[12px] text-white hover:bg-[#323846]"
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    Incremental Rescan
                  </button>
                </div>

                <div className="divide-y divide-[#22262E] rounded-md border border-[#242830] bg-[#111214]">
                  {roots.map((r) => (
                    <div key={r.id} className="flex items-center justify-between gap-3 px-3.5 py-2.5">
                      <div className="min-w-0">
                        <p className="text-[13px] font-medium text-white">{r.label}</p>
                        <p className="truncate font-mono text-[11px] text-[#7E8594]">{r.path}</p>
                      </div>
                      <div className="flex items-center gap-3 shrink-0">
                        <span className="font-mono text-[12px] tabular-nums text-[#A1A7B3]">
                          {r.media_count.toLocaleString()} files
                        </span>
                        {roots.length > 1 && (
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => handleRemoveRoot(r.id)}
                            aria-label={`Remove watched folder ${r.label}`}
                            className="flex h-7 w-7 items-center justify-center rounded text-[#8B93A3] hover:bg-[#3A1B1E] hover:text-[#FCA5A5]"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>

                <form onSubmit={handleAddRoot} className="mt-3 flex items-center gap-2">
                  <input
                    type="text"
                    value={newLabel}
                    onChange={(e) => setNewLabel(e.target.value)}
                    placeholder="Add watched folder label (e.g. 2026-Trips)"
                    aria-label="New watched folder label"
                    className="h-9 flex-1 rounded-md border border-[#2A2F3A] bg-[#111214] px-3 text-[13px] text-white placeholder-[#6E7584]"
                  />
                  <button
                    type="submit"
                    disabled={busy}
                    className="flex h-9 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3.5 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] whitespace-nowrap"
                  >
                    <FolderPlus className="h-3.5 w-3.5" />
                    Add Folder
                  </button>
                </form>
              </div>

              {/* 50,000-Item Virtual Scroll Benchmark */}
              <div className="rounded-md border border-[#242830] bg-[#121418] p-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h3 className="flex items-center gap-2 text-[13px] font-semibold text-white">
                      <Gauge className="h-4 w-4 text-[#E5A93B]" />
                      50,000-File Scale Benchmark
                    </h3>
                    <p className="mt-1 text-[12px] text-[#8B93A3]">
                      Populate 50,000 indexed rows in local SQLite to verify smooth virtualized scrolling and sub-50ms filtering.
                    </p>
                  </div>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={handleToggleBenchmark}
                    className={`h-8 rounded-md px-3.5 text-[12px] font-semibold transition-colors whitespace-nowrap ${
                      stats?.benchmarkMode
                        ? 'border border-[#E5A93B] bg-[#E5A93B]/15 text-[#E5A93B]'
                        : 'bg-[#252932] text-white hover:bg-[#323846]'
                    }`}
                  >
                    {stats?.benchmarkMode ? 'Disable 50k Benchmark' : 'Load 50,000 Benchmark'}
                  </button>
                </div>
                {benchMsg && <p className="mt-2 font-mono text-[11px] text-[#E5A93B]">{benchMsg}</p>}
              </div>

              {/* Recent Incremental Rescan History */}
              <div>
                <h3 className="mb-2 text-[12px] font-semibold text-[#8B93A3]">Recent Scans</h3>
                {lastRescan && (
                  <p className="mb-2 font-mono text-[11px] text-[#E5A93B]">
                    Latest scan ({lastRescan.durationMs}ms): +{lastRescan.added} added · {lastRescan.moved} moved · {lastRescan.deleted} deleted · {lastRescan.unchanged} unchanged
                  </p>
                )}
                <div className="divide-y divide-[#22262E] rounded-md border border-[#242830] bg-[#111214] text-[12px]">
                  {recentScans.map((s) => (
                    <div key={s.id} className="flex items-center justify-between px-3.5 py-2">
                      <span className="text-[#D7DBE3]">{s.root_label || 'Archive'}</span>
                      <span className="font-mono text-[11px] tabular-nums text-[#8B93A3]">
                        +{s.added_count} added · {s.moved_count} moved · {s.deleted_count} deleted · {s.unchanged_count} unchanged
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {tab === 'stack' && (
            <div className="space-y-4 text-[13px] leading-relaxed text-[#C4C9D4]">
              <p className="text-[#E5E7EB]">
                Proposed cross-platform desktop stack for macOS + Windows, engineered for sub-2s startup, smooth 50,000-file scrolling, zero sidecar writes, and 100% offline face recognition:
              </p>
              <dl className="divide-y divide-[#242830] rounded-md border border-[#242830] bg-[#111214]">
                {[
                  [
                    'Desktop Shell & Core Engine',
                    'Tauri v2 (Rust) + native WebView (WKWebView on macOS, WebView2 on Windows). Cold launch < 400ms, ~45 MB idle RAM, ~12 MB binary, multi-threaded walkdir/rayon scanning, custom zero-copy media:// protocol.',
                  ],
                  [
                    'Local Database',
                    'Single-file SQLite 3 in WAL mode (rusqlite / better-sqlite3). Holds all metadata, hierarchical tags, ratings, GPS overrides, and face embeddings. Zero sidecar files; media folders remain strictly read-only.',
                  ],
                  [
                    'Metadata & Thumbnails',
                    'Read-only EXIF/IPTC/XMP-MWG/Microsoft Photo Region parser on first scan; libheif + libjpeg-turbo + FFmpeg thumbnailer writing 480px cached JPEGs keyed by SHA-256 content hash so moved/renamed files retain thumbnails & metadata.',
                  ],
                  [
                    'Offline Face Recognition',
                    'ONNX Runtime (ort) running SCRFD-2.5G (face + 5-landmark detection) + ArcFace MobileFaceNet (512D L2-normalized embeddings stored in SQLite). Seeded from imported face regions; cosine similarity suggests matches above threshold locally.',
                  ],
                  [
                    'Map & Offline Tiles',
                    'Leaflet + OpenStreetMap routed through a local disk tile cache (.folio-cache/tiles/{z}/{x}/{y}.png) with O(N) zoom-adaptive grid clustering and offline cartographic fallback.',
                  ],
                  [
                    'UI & Virtualized Grid',
                    'React 19 + TypeScript + Tailwind CSS with DOM-virtualized photo grid (~40 mounted nodes regardless of 50,000+ rows) and native HTML5 inline MP4 playback.',
                  ],
                ].map(([title, desc]) => (
                  <div key={title} className="grid grid-cols-1 gap-1 px-4 py-3 sm:grid-cols-[200px_1fr]">
                    <dt className="font-semibold text-white">{title}</dt>
                    <dd className="text-[12px] text-[#A1A7B3]">{desc}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}

          {tab === 'schema' && (
            <div>
              <p className="mb-2.5 text-[12px] text-[#8B93A3]">
                Live SQLite DDL running in <code className="text-[#E5E7EB]">folio-data/folio.db</code>:
              </p>
              <pre className="overflow-x-auto rounded-md border border-[#242830] bg-[#0D0F12] p-4 font-mono text-[11px] leading-relaxed text-[#C4C9D4]">
                {schemaSql}
              </pre>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
