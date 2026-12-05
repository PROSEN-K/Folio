import React, { useState } from 'react';
import { FolderOpen, FolderPlus, HardDrive, RefreshCw, Trash2, X } from 'lucide-react';
import {
  addWatchedRoot,
  forgetMissingMedia,
  isTauriRuntime,
  pickNativeFolder,
  purgeOfflineMedia,
  removeWatchedRoot,
} from '../api';
import type { FaceModelStatus, LibraryStats, RescanResult, WatchedRoot } from '../types';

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
  exiftoolAvailable: boolean;
  exiftoolPath: string | null;
  ffmpegAvailable: boolean;
  ffmpegPath: string | null;
  faceModels: FaceModelStatus | null;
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
  exiftoolAvailable,
  exiftoolPath,
  ffmpegAvailable,
  ffmpegPath,
  faceModels,
  onRescan,
  onRefresh,
  onClose,
}) => {
  const [tab, setTab] = useState<'folders' | 'stack' | 'schema'>('folders');
  const [manualPath, setManualPath] = useState('');
  const [manualLabel, setManualLabel] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [confirmForgetMissing, setConfirmForgetMissing] = useState(false);
  const inTauri = isTauriRuntime();

  const handleNativeBrowse = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const selected = await pickNativeFolder();
      if (!selected) return;
      const root = await addWatchedRoot(selected);
      setNotice(`Added "${root.label}" (${root.path}). Starting read-only scan...`);
      await onRefresh();
      await onRescan();
    } catch (err: any) {
      setError(err?.message || 'Could not add watched folder.');
    } finally {
      setBusy(false);
    }
  };

  const handleAddManualPath = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!manualPath.trim()) {
      setError('Enter an absolute path (e.g. /Volumes/Photos, D:\\Pictures, or \\\\NAS\\Photos).');
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const root = await addWatchedRoot(manualPath.trim(), manualLabel.trim() || undefined);
      setManualPath('');
      setManualLabel('');
      setNotice(`Added "${root.label}". Click Incremental Rescan to index.`);
      await onRefresh();
    } catch (err: any) {
      setError(err?.message || 'Could not add path.');
    } finally {
      setBusy(false);
    }
  };

  const handleRemoveRoot = async (id: number) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await removeWatchedRoot(id);
      await onRefresh();
    } catch (err: any) {
      setError(err?.message || 'Failed to remove root.');
    } finally {
      setBusy(false);
    }
  };

  const handlePurgeOffline = async (rootId?: number) => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const removed = await purgeOfflineMedia(rootId);
      setNotice(`Removed ${removed.toLocaleString()} offline drive record(s) from SQLite.`);
      await onRefresh();
    } catch (err: any) {
      setError(err?.message || 'Failed to purge offline media.');
    } finally {
      setBusy(false);
    }
  };

  const handleForgetMissing = async () => {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const removed = await forgetMissingMedia();
      setConfirmForgetMissing(false);
      setNotice(`Forgot ${removed.toLocaleString()} missing file record(s) from SQLite.`);
      await onRefresh();
    } catch (err: any) {
      setError(err?.message || 'Failed to forget missing files.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Library folders, desktop engine, and SQLite schema"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4"
    >
      <div className="flex max-h-[86vh] w-full max-w-3xl flex-col overflow-hidden rounded-lg border border-[#2A2F3A] bg-[#16181C] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[#242830] px-5 py-3.5">
          <div className="flex items-center gap-6">
            <h2 className="text-[15px] font-semibold text-white">Library &amp; Schema</h2>
            <div className="flex items-center gap-1 rounded-md bg-[#111214] p-0.5">
              {(
                [
                  ['folders', 'Watched Folders'],
                  ['stack', 'Desktop Engine'],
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
              {!inTauri && (
                <div className="rounded-md border border-[#3A3524] bg-[#1E1B12] px-3.5 py-2.5 text-[12px] text-[#E5C98B]">
                  Running in browser preview mode. Launch the Tauri desktop app (<code className="font-mono text-white">npm run tauri:dev</code> or the built macOS/Windows installer) to index real local folders, external drives, and NAS shares.
                </div>
              )}

              {error && (
                <div className="rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3 py-2 text-[12px] text-[#FCA5A5]">
                  {error}
                </div>
              )}

              {notice && (
                <div className="rounded-md border border-[#333A47] bg-[#191D24] px-3 py-2 text-[12px] text-[#E5A93B]">
                  {notice}
                </div>
              )}

              <div>
                <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
                  <h3 className="text-[12px] font-semibold text-[#8B93A3]">
                    Watched Root Folders (Strictly Read-Only, Indexed In Place)
                  </h3>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      disabled={busy || !inTauri}
                      onClick={handleNativeBrowse}
                      className="flex h-7 items-center gap-1.5 rounded bg-[#E5A93B] px-2.5 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-40 whitespace-nowrap"
                    >
                      <FolderOpen className="h-3.5 w-3.5" />
                      Choose Folder…
                    </button>
                    <button
                      type="button"
                      disabled={busy || !inTauri || roots.length === 0}
                      onClick={onRescan}
                      className="flex h-7 items-center gap-1.5 rounded bg-[#252932] px-2.5 text-[12px] text-white hover:bg-[#323846] disabled:opacity-40 whitespace-nowrap"
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      Incremental Rescan
                    </button>
                  </div>
                </div>

                {roots.length === 0 ? (
                  <div className="rounded-md border border-[#242830] bg-[#111214] px-4 py-6 text-center text-[12px] text-[#8B93A3]">
                    No watched folders configured yet. Use <strong className="text-white">Choose Folder…</strong> or enter any absolute local, external drive, or NAS path below.
                  </div>
                ) : (
                  <div className="divide-y divide-[#22262E] rounded-md border border-[#242830] bg-[#111214]">
                    {roots.map((r) => (
                      <div key={r.id} className="flex items-center justify-between gap-3 px-3.5 py-2.5">
                        <div className="min-w-0">
                          <div className="flex items-center gap-2">
                            <HardDrive className="h-3.5 w-3.5 shrink-0 text-[#8B93A3]" />
                            <p className="text-[13px] font-medium text-white">{r.label}</p>
                            {r.is_offline && (
                              <span className="font-mono text-[10px] text-[#E5A93B]">Offline</span>
                            )}
                          </div>
                          <p className="truncate font-mono text-[11px] text-[#7E8594]">{r.path}</p>
                        </div>
                        <div className="flex items-center gap-3 shrink-0">
                          <span className="font-mono text-[12px] tabular-nums text-[#A1A7B3]">
                            {r.media_count.toLocaleString()} files
                          </span>
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => handleRemoveRoot(r.id)}
                            aria-label={`Remove watched folder ${r.label}`}
                            title="Stop watching folder and remove its entries from SQLite (never touches files on disk)"
                            className="flex h-7 w-7 items-center justify-center rounded text-[#8B93A3] hover:bg-[#3A1B1E] hover:text-[#FCA5A5]"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}

                {/* Manual absolute path entry (useful for mounted NAS / UNC shares / offline drives) */}
                <form onSubmit={handleAddManualPath} className="mt-3 flex flex-wrap items-center gap-2">
                  <input
                    type="text"
                    value={manualPath}
                    onChange={(e) => setManualPath(e.target.value)}
                    placeholder="Absolute path (e.g. /Volumes/Archive or D:\Photos or \\NAS\Media)"
                    aria-label="Absolute folder path"
                    className="h-9 min-w-[260px] flex-1 rounded-md border border-[#2A2F3A] bg-[#111214] px-3 font-mono text-[12px] text-white placeholder-[#6E7584]"
                  />
                  <input
                    type="text"
                    value={manualLabel}
                    onChange={(e) => setManualLabel(e.target.value)}
                    placeholder="Label (optional)"
                    aria-label="Folder label"
                    className="h-9 w-36 rounded-md border border-[#2A2F3A] bg-[#111214] px-3 text-[12px] text-white placeholder-[#6E7584]"
                  />
                  <button
                    type="submit"
                    disabled={busy || !inTauri}
                    className="flex h-9 items-center gap-1.5 rounded-md bg-[#252932] px-3.5 text-[12px] font-medium text-white hover:bg-[#323846] disabled:opacity-40 whitespace-nowrap"
                  >
                    <FolderPlus className="h-3.5 w-3.5" />
                    Add Path
                  </button>
                </form>
              </div>

              {/* Offline Drives vs Missing Files Retention & Explicit Cleanup */}
              <div className="space-y-3 rounded-md border border-[#242830] bg-[#121418] p-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h3 className="text-[13px] font-semibold text-white">Offline Drives</h3>
                    <p className="mt-0.5 text-[12px] text-[#8B93A3]">
                      Unreachable external drives or NAS roots stay browsable and taggable with cached 256px/1024px previews. Folio never auto-deletes them.
                    </p>
                  </div>
                  {(stats?.offlineCount ?? 0) > 0 && (
                    <button
                      type="button"
                      disabled={busy || !inTauri}
                      onClick={() => handlePurgeOffline()}
                      className="h-8 rounded-md border border-[#7F1D1D] bg-[#450A0A]/50 px-3 text-[12px] font-medium text-[#FCA5A5] hover:bg-[#5B1313] whitespace-nowrap"
                    >
                      Remove {stats?.offlineCount.toLocaleString()} Offline Records
                    </button>
                  )}
                </div>

                <div className="border-t border-[#22262E] pt-3">
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                      <h3 className="text-[13px] font-semibold text-white">
                        Missing Files (Online Drives)
                      </h3>
                      <p className="mt-0.5 text-[12px] text-[#8B93A3]">
                        Files deleted or moved outside watched folders while their drive is online are flagged as Missing (re-linked automatically by hash if moved).
                      </p>
                    </div>
                    {(stats?.missingCount ?? 0) > 0 && !confirmForgetMissing && (
                      <button
                        type="button"
                        disabled={busy || !inTauri}
                        onClick={() => setConfirmForgetMissing(true)}
                        className="h-8 rounded-md border border-[#7F1D1D] bg-[#450A0A]/50 px-3 text-[12px] font-medium text-[#FCA5A5] hover:bg-[#5B1313] whitespace-nowrap"
                      >
                        Forget {stats?.missingCount.toLocaleString()} Missing Files
                      </button>
                    )}
                  </div>

                  {confirmForgetMissing && (
                    <div className="mt-2.5 flex flex-wrap items-center justify-between gap-3 rounded-md border border-[#7F1D1D] bg-[#360A0A]/70 px-3 py-2.5 text-[12px]">
                      <p className="text-[#FECACA]">
                        Forget {(stats?.missingCount ?? 0).toLocaleString()} missing file(s)? This removes their index entries from SQLite and cannot be undone. Offline drives are not affected.
                      </p>
                      <div className="flex items-center gap-2 shrink-0">
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => setConfirmForgetMissing(false)}
                          className="h-7 rounded border border-[#4A5161] px-2.5 text-[12px] text-[#E5E7EB] hover:bg-[#252932]"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={busy}
                          onClick={handleForgetMissing}
                          className="h-7 rounded bg-[#DC2626] px-2.5 text-[12px] font-semibold text-white hover:bg-[#EF4444]"
                        >
                          Confirm Forget
                        </button>
                      </div>
                    </div>
                  )}
                </div>

                {inTauri && (
                  <div className="space-y-1 border-t border-[#22262E] pt-3 font-mono text-[11px] text-[#7E8594]">
                    <p>
                      ExifTool:{' '}
                      {exiftoolAvailable
                        ? exiftoolPath || 'detected'
                        : 'Not found — bundle sidecar or install exiftool in PATH'}
                    </p>
                    <p>
                      FFmpeg (LGPL fallback):{' '}
                      {ffmpegAvailable
                        ? ffmpegPath || 'detected'
                        : 'Not found — macOS uses sips; Windows uses WIC first then bundled LGPL FFmpeg'}
                    </p>
                    <p>
                      Face Models (ONNX CPU):{' '}
                      {faceModels?.ready
                        ? `${faceModels.modelVersion} (YuNet MIT + SFace Apache-2.0) — ${faceModels.modelsDir}`
                        : 'Not downloaded yet — download from Faces tab (SHA-256 verified from OpenCV Model Zoo)'}
                    </p>
                    {stats && (
                      <p>
                        SQLite DB: {(stats.dbSizeKb / 1024).toFixed(1)} MB · Thumbnail Cache:{' '}
                        {(stats.thumbCacheKb / 1024).toFixed(1)} MB
                      </p>
                    )}
                  </div>
                )}
              </div>

              {/* Recent Incremental Rescan History */}
              <div>
                <h3 className="mb-2 text-[12px] font-semibold text-[#8B93A3]">Recent Scans</h3>
                {lastRescan && (
                  <p className="mb-2 font-mono text-[11px] text-[#E5A93B]">
                    Latest scan ({(lastRescan.durationMs / 1000).toFixed(2)}s): +{lastRescan.added} added ·{' '}
                    {lastRescan.moved} moved · {lastRescan.offline} offline · {lastRescan.missing} missing ·{' '}
                    {lastRescan.unchanged} unchanged · {lastRescan.importedTags} tags ·{' '}
                    {lastRescan.importedRatings} ratings · {lastRescan.importedFaces} faces
                  </p>
                )}
                {recentScans.length === 0 ? (
                  <p className="text-[12px] text-[#6E7584]">No scans recorded yet.</p>
                ) : (
                  <div className="divide-y divide-[#22262E] rounded-md border border-[#242830] bg-[#111214] text-[12px]">
                    {recentScans.map((s) => (
                      <div key={s.id} className="flex items-center justify-between px-3.5 py-2">
                        <span className="text-[#D7DBE3]">{s.root_label || 'Archive'}</span>
                        <span className="font-mono text-[11px] tabular-nums text-[#8B93A3]">
                          +{s.added_count} added · {s.moved_count} moved · {s.unchanged_count} unchanged
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}

          {tab === 'stack' && (
            <div className="space-y-4 text-[13px] leading-relaxed text-[#C4C9D4]">
              <p className="text-[#E5E7EB]">
                Folio desktop architecture (Tauri v2 + Rust core + bundled SQLite WAL + ExifTool + WIC / LGPL FFmpeg):
              </p>
              <dl className="divide-y divide-[#242830] rounded-md border border-[#242830] bg-[#111214]">
                {[
                  [
                    'Desktop Shell & Protocol',
                    'Tauri v2 (Rust) + native WebView (WKWebView on macOS, WebView2 on Windows). Custom folio:// protocol serves 256px/1024px cached thumbnails, on-demand 2560px HEIC JPEG previews, Range-seekable MP4/MOV streams, cached H.264 SDR fallbacks, Live/Motion video clips, and offline map tiles.',
                  ],
                  [
                    'Local Database & Paging',
                    'Single-file SQLite 3 (rusqlite bundled) in WAL mode inside OS app data dir alongside hash-keyed caches. Grid queries page via LIMIT/OFFSET so 50,000+ libraries stay fast with minimal memory.',
                  ],
                  [
                    'HEIC & Background Thumbnails',
                    'Non-blocking CPU-1 worker pool generates EXIF-oriented 256px grid and 1024px preview JPEGs plus 10%-duration video poster frames. Uses macOS sips, Windows native WIC (windows crate) with bundled dynamic LGPL FFmpeg fallback, and HDR-to-SDR tone-mapping.',
                  ],
                  [
                    'Phone Formats & Timezones',
                    'Indexes JPG, HEIC, PNG, MP4, and MOV. Pairs iPhone Live Photos by ContentIdentifier/basename, extracts Samsung Motion Photo MP4s read-only into cache, respects EXIF + QuickTime rotation, ISO 6709 GPS, UTC + local timezone offsets, and filename date fallbacks.',
                  ],
                  [
                    'Offline Face Engine',
                    'Runs YuNet (MIT) face detection + 5-point Umeyama alignment + SFace (Apache-2.0) 128-dim embeddings via ONNX Runtime (ort) on cached 1024px previews. Stores 512-byte BLOBs in SQLite, seeds from imported XMP-MWG/MS-Photo boxes, remembers rejections, and clusters unknown people.',
                  ],
                  [
                    'Metadata, Watchers & Offline',
                    'Persistent ExifTool (-stay_open -json -G -n -struct) imports tags, ratings, and MWG-RS/MS-Photo faces with file-vs-folio provenance timestamps. notify watches live edits; distinguishes Offline drives from Missing files on online drives.',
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
                SQLite WAL schema (stored in OS app data dir as <code className="text-[#E5E7EB]">folio.db</code>):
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
