import React, { useCallback, useEffect, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronUp,
  Download,
  GitMerge,
  Pause,
  Play,
  RefreshCw,
  ScanFace,
  Trash2,
  UserPlus,
  X,
} from 'lucide-react';
import {
  dismissFaceCluster,
  downloadFaceModels,
  fetchFaceReviewQueue,
  fetchUnknownFaceClusters,
  isTauriRuntime,
  mergePeople,
  nameFaceCluster,
  pauseFaceScan,
  rematchFaces,
  resumeFaceScan,
  startFaceScan,
  submitFaceDecision,
} from '../api';
import { FaceAvatar } from './PeopleView';
import type { FaceCluster, FaceModelStatus, FaceRegion, FaceScanProgress, PersonItem } from '../types';

interface FaceReviewViewProps {
  people: PersonItem[];
  faceModels: FaceModelStatus | null;
  faceProgress: FaceScanProgress | null;
  pendingFaceScanCount: number;
  onUpdated: () => Promise<void>;
}

export const FaceReviewView: React.FC<FaceReviewViewProps> = ({
  people,
  faceModels,
  faceProgress,
  pendingFaceScanCount,
  onUpdated,
}) => {
  const [tab, setTab] = useState<'suggestions' | 'clusters'>('suggestions');
  const [threshold, setThreshold] = useState(0.4);
  const [queue, setQueue] = useState<FaceRegion[]>([]);
  const [clusters, setClusters] = useState<FaceCluster[]>([]);
  const [loading, setLoading] = useState(true);
  const [customPersonMap, setCustomPersonMap] = useState<Record<number, string>>({});
  const [newNameMap, setNewNameMap] = useState<Record<number, string>>({});
  const [clusterPersonMap, setClusterPersonMap] = useState<Record<number, string>>({});
  const [clusterNewNameMap, setClusterNewNameMap] = useState<Record<number, string>>({});
  const [expandedClusters, setExpandedClusters] = useState<Set<number>>(new Set());
  const [busyId, setBusyId] = useState<number | null>(null);
  const [busyClusterId, setBusyClusterId] = useState<number | null>(null);
  const [actionBusy, setActionBusy] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [showMergeBar, setShowMergeBar] = useState(false);
  const [mergeSourceId, setMergeSourceId] = useState('');
  const [mergeTargetId, setMergeTargetId] = useState('');

  const inTauri = isTauriRuntime();
  const isScanning = Boolean(faceProgress?.running);
  const isPaused = Boolean(faceProgress?.paused && !faceProgress?.running);

  const loadData = useCallback(
    async (t = threshold) => {
      setLoading(true);
      try {
        const [q, cl] = await Promise.all([
          fetchFaceReviewQueue(t),
          fetchUnknownFaceClusters(),
        ]);
        setQueue(q);
        setClusters(cl);
      } finally {
        setLoading(false);
      }
    },
    [threshold]
  );

  useEffect(() => {
    loadData(threshold);
  }, [threshold, loadData]);

  // Reload review queue & clusters when a face scan finishes
  useEffect(() => {
    if (faceProgress?.done) {
      loadData(threshold);
    }
  }, [faceProgress?.done, faceProgress?.suggestionsMade, faceProgress?.unknownClusters, loadData, threshold]);

  const handleDownloadAndScan = async () => {
    if (!inTauri) return;
    setActionBusy(true);
    setStatusError(null);
    try {
      if (!faceModels?.ready) {
        await downloadFaceModels();
        await onUpdated();
      }
      await startFaceScan(threshold);
    } catch (err: any) {
      setStatusError(err?.message || 'Failed to start offline face scan.');
    } finally {
      setActionBusy(false);
    }
  };

  const handlePause = async () => {
    if (!inTauri) return;
    setActionBusy(true);
    try {
      await pauseFaceScan();
    } finally {
      setActionBusy(false);
    }
  };

  const handleResume = async () => {
    if (!inTauri) return;
    setActionBusy(true);
    setStatusError(null);
    try {
      await resumeFaceScan(threshold);
    } catch (err: any) {
      setStatusError(err?.message || 'Failed to resume face scan.');
    } finally {
      setActionBusy(false);
    }
  };

  const handleRematch = async (nextThreshold = threshold) => {
    if (!inTauri) return;
    setActionBusy(true);
    setStatusError(null);
    try {
      await rematchFaces(nextThreshold);
      await Promise.all([loadData(nextThreshold), onUpdated()]);
    } catch (err: any) {
      setStatusError(err?.message || 'Re-matching failed.');
    } finally {
      setActionBusy(false);
    }
  };

  const handleConfirm = async (face: FaceRegion) => {
    const chosenId = customPersonMap[face.id]
      ? Number(customPersonMap[face.id])
      : face.suggested_person_id;
    if (!chosenId) return;
    setBusyId(face.id);
    try {
      await submitFaceDecision(face.id, { action: 'confirm', personId: chosenId }, threshold);
      await Promise.all([loadData(threshold), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  const handleAssignNew = async (faceId: number) => {
    const name = (newNameMap[faceId] ?? '').trim();
    if (!name) return;
    setBusyId(faceId);
    try {
      await submitFaceDecision(faceId, { action: 'assign_new', newPersonName: name }, threshold);
      setNewNameMap((prev) => ({ ...prev, [faceId]: '' }));
      await Promise.all([loadData(threshold), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  const handleReject = async (face: FaceRegion) => {
    setBusyId(face.id);
    try {
      await submitFaceDecision(
        face.id,
        { action: 'reject', personId: face.suggested_person_id ?? undefined },
        threshold
      );
      await Promise.all([loadData(threshold), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  const handleDismissFace = async (faceId: number) => {
    setBusyId(faceId);
    try {
      await submitFaceDecision(faceId, { action: 'dismiss' }, threshold);
      await Promise.all([loadData(threshold), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  const handleNameCluster = async (clusterId: number, useNewName: boolean) => {
    const existingPid = clusterPersonMap[clusterId] ? Number(clusterPersonMap[clusterId]) : undefined;
    const newName = (clusterNewNameMap[clusterId] ?? '').trim();
    if (useNewName && !newName) return;
    if (!useNewName && !existingPid) return;
    setBusyClusterId(clusterId);
    try {
      await nameFaceCluster(
        useNewName ? { clusterId, newPersonName: newName } : { clusterId, personId: existingPid },
        threshold
      );
      setClusterNewNameMap((prev) => ({ ...prev, [clusterId]: '' }));
      setClusterPersonMap((prev) => ({ ...prev, [clusterId]: '' }));
      await Promise.all([loadData(threshold), onUpdated()]);
    } finally {
      setBusyClusterId(null);
    }
  };

  const handleDismissCluster = async (clusterId: number) => {
    setBusyClusterId(clusterId);
    try {
      await dismissFaceCluster(clusterId);
      await Promise.all([loadData(threshold), onUpdated()]);
    } finally {
      setBusyClusterId(null);
    }
  };

  const handleMergePeople = async () => {
    const src = Number(mergeSourceId);
    const dst = Number(mergeTargetId);
    if (!src || !dst || src === dst) return;
    setActionBusy(true);
    setStatusError(null);
    try {
      await mergePeople(src, dst);
      setMergeSourceId('');
      setMergeTargetId('');
      setShowMergeBar(false);
      await Promise.all([loadData(threshold), onUpdated()]);
    } catch (err: any) {
      setStatusError(err?.message || 'Failed to merge people.');
    } finally {
      setActionBusy(false);
    }
  };

  const toggleClusterExpanded = (cid: number) => {
    setExpandedClusters((prev) => {
      const next = new Set(prev);
      if (next.has(cid)) next.delete(cid);
      else next.add(cid);
      return next;
    });
  };

  return (
    <div className="flex flex-1 flex-col overflow-y-auto bg-[#111214] px-8 py-6">
      <div className="mx-auto w-full max-w-5xl">
        {/* Header & Offline ONNX Controls */}
        <div className="mb-5 flex flex-wrap items-end justify-between gap-4 border-b border-[#242830] pb-4">
          <div>
            <h1 className="text-[22px] font-semibold tracking-tight text-white">Face Review</h1>
            <p className="mt-1 text-[13px] text-[#8B93A3]">
              Offline ONNX detection (YuNet MIT) &amp; recognition (SFace Apache-2.0) seeded from XMP-MWG &amp; MS-Photo tags
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            {inTauri && people.length >= 2 && (
              <button
                type="button"
                onClick={() => setShowMergeBar((v) => !v)}
                className="flex h-8 items-center gap-1.5 rounded-md border border-[#2A2F3A] bg-[#16181C] px-3 text-[12px] text-[#C4C9D4] hover:bg-[#22262E] hover:text-white whitespace-nowrap"
              >
                <GitMerge className="h-3.5 w-3.5" />
                Merge People
              </button>
            )}

            {isScanning ? (
              <button
                type="button"
                disabled={actionBusy}
                onClick={handlePause}
                className="flex h-8 items-center gap-1.5 rounded-md border border-[#4A3B1C] bg-[#261F10] px-3 text-[12px] font-medium text-[#E5A93B] hover:bg-[#332914] disabled:opacity-40 whitespace-nowrap"
              >
                <Pause className="h-3.5 w-3.5" />
                Pause Scan
              </button>
            ) : isPaused ? (
              <button
                type="button"
                disabled={actionBusy || !inTauri}
                onClick={handleResume}
                className="flex h-8 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-40 whitespace-nowrap"
              >
                <Play className="h-3.5 w-3.5 fill-[#111214]" />
                Resume Scan
              </button>
            ) : (
              <button
                type="button"
                disabled={actionBusy || !inTauri}
                onClick={handleDownloadAndScan}
                className="flex h-8 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-40 whitespace-nowrap"
              >
                {faceModels?.ready ? (
                  <ScanFace className="h-3.5 w-3.5" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                {!faceModels?.ready
                  ? 'Download Models & Scan'
                  : pendingFaceScanCount > 0
                    ? `Scan ${pendingFaceScanCount.toLocaleString()} Photo${pendingFaceScanCount === 1 ? '' : 's'}`
                    : 'Run Face Scan'}
              </button>
            )}
          </div>
        </div>

        {/* Error Banner */}
        {(statusError || faceProgress?.error) && (
          <div className="mb-4 rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3.5 py-2 text-[12px] text-[#FCA5A5]">
            {statusError || faceProgress?.error}
          </div>
        )}

        {/* Inline Merge People Bar */}
        {showMergeBar && people.length >= 2 && (
          <div className="mb-4 flex flex-wrap items-center gap-2.5 rounded-lg border border-[#2A2F3A] bg-[#16181C] px-4 py-3 text-[12px]">
            <span className="font-medium text-white">Merge person</span>
            <select
              aria-label="Source person to merge from"
              value={mergeSourceId}
              onChange={(e) => setMergeSourceId(e.target.value)}
              className="h-8 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
            >
              <option value="">Select source...</option>
              {people.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.media_count})
                </option>
              ))}
            </select>
            <span className="text-[#8B93A3]">into</span>
            <select
              aria-label="Target person to merge into"
              value={mergeTargetId}
              onChange={(e) => setMergeTargetId(e.target.value)}
              className="h-8 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
            >
              <option value="">Select target...</option>
              {people
                .filter((p) => String(p.id) !== mergeSourceId)
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name} ({p.media_count})
                  </option>
                ))}
            </select>
            <button
              type="button"
              disabled={actionBusy || !mergeSourceId || !mergeTargetId || mergeSourceId === mergeTargetId}
              onClick={handleMergePeople}
              className="h-8 rounded-md bg-[#E5A93B] px-3 font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-40"
            >
              Merge &amp; Re-match
            </button>
          </div>
        )}

        {/* Live Scan Progress Card */}
        {faceProgress && (faceProgress.running || faceProgress.paused) && (
          <div className="mb-4 rounded-lg border border-[#2A2F3A] bg-[#16181C] px-4 py-3">
            <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
              <span className="text-[#E5E7EB]">
                {faceProgress.phase === 'downloading_models'
                  ? 'Downloading verified OpenCV Model Zoo ONNX weights (~39 MB)...'
                  : faceProgress.phase === 'matching'
                    ? 'Matching embeddings & grouping unknown clusters...'
                    : faceProgress.paused
                      ? 'Face scan paused (resumable from last committed batch)'
                      : 'Scanning cached 1024px previews for faces...'}
              </span>
              <span className="font-mono text-[11px] tabular-nums text-[#E5A93B]">
                {faceProgress.total > 0
                  ? `${faceProgress.scanned.toLocaleString()} / ${faceProgress.total.toLocaleString()} · ${faceProgress.photosPerSec.toFixed(1)} photos/sec · ${faceProgress.facesFound.toLocaleString()} faces`
                  : faceProgress.phase}
              </span>
            </div>
            <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-[#242830]">
              <div
                className="h-full bg-[#E5A93B] transition-[width] duration-150"
                style={{
                  width:
                    faceProgress.total > 0
                      ? `${Math.min(100, Math.round((faceProgress.scanned / faceProgress.total) * 100))}%`
                      : '20%',
                }}
              />
            </div>
          </div>
        )}

        {/* Tabs + Similarity Threshold Control */}
        <div className="mb-5 flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-1 rounded-md bg-[#16181C] p-0.5 border border-[#242830]">
            <button
              type="button"
              onClick={() => setTab('suggestions')}
              className={`rounded px-3 py-1.5 text-[12px] font-medium transition-colors whitespace-nowrap ${
                tab === 'suggestions'
                  ? 'bg-[#252932] text-white'
                  : 'text-[#8B93A3] hover:text-white'
              }`}
            >
              Suggested Matches ({queue.length})
            </button>
            <button
              type="button"
              onClick={() => setTab('clusters')}
              className={`rounded px-3 py-1.5 text-[12px] font-medium transition-colors whitespace-nowrap ${
                tab === 'clusters'
                  ? 'bg-[#252932] text-white'
                  : 'text-[#8B93A3] hover:text-white'
              }`}
            >
              Unknown Clusters ({clusters.length})
            </button>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <label className="flex items-center gap-2.5 text-[12px] text-[#A1A7B3]">
              <span>Cosine threshold</span>
              <input
                type="range"
                min={0.25}
                max={0.75}
                step={0.05}
                value={threshold}
                onChange={(e) => setThreshold(Number(e.target.value))}
                aria-label="Face match cosine similarity threshold"
                className="h-1 w-24 cursor-pointer accent-[#E5A93B]"
              />
              <span className="w-10 font-mono tabular-nums text-white">
                {threshold.toFixed(2)}
              </span>
            </label>
            {inTauri && (
              <button
                type="button"
                disabled={actionBusy}
                onClick={() => handleRematch(threshold)}
                title="Recompute suggestions and unknown clusters using the current cosine threshold"
                className="flex h-7 items-center gap-1 rounded border border-[#2A2F3A] bg-[#16181C] px-2.5 text-[11px] text-[#C4C9D4] hover:bg-[#22262E] hover:text-white disabled:opacity-40 whitespace-nowrap"
              >
                <RefreshCw className="h-3 w-3" />
                Re-match
              </button>
            )}
          </div>
        </div>

        {/* TAB 1: SUGGESTED MATCHES */}
        {tab === 'suggestions' && (
          <>
            {loading && queue.length === 0 ? (
              <div className="space-y-3">
                {[1, 2, 3].map((n) => (
                  <div key={n} className="h-32 animate-pulse rounded-lg bg-[#16181C]" />
                ))}
              </div>
            ) : queue.length === 0 ? (
              <div className="rounded-lg border border-[#242830] bg-[#16181C] p-12 text-center">
                <p className="text-[15px] font-medium text-white">
                  No suggested face matches above {threshold.toFixed(2)}
                </p>
                <p className="mx-auto mt-2 max-w-lg text-[13px] text-[#8B93A3]">
                  {clusters.length > 0
                    ? `There are ${clusters.length} unknown face cluster${clusters.length === 1 ? '' : 's'} ready to name in the Unknown Clusters tab. Naming a cluster or confirming faces immediately trains future suggestions.`
                    : !faceModels?.ready
                      ? 'Click "Download Models & Scan" above to fetch YuNet (MIT) and SFace (Apache-2.0) into your app data folder and scan your cached 1024px previews locally.'
                      : 'All scanned photos are up to date. Any newly imported or confirmed faces automatically seed nearest-example matching.'}
                </p>
              </div>
            ) : (
              <div className="space-y-4">
                {queue.map((face) => {
                  const selectedPersonId =
                    customPersonMap[face.id] ?? String(face.suggested_person_id ?? '');
                  const isBusy = busyId === face.id;
                  return (
                    <div
                      key={face.id}
                      className="grid grid-cols-1 gap-5 rounded-lg border border-[#242830] bg-[#16181C] p-4 md:grid-cols-[120px_200px_1fr]"
                    >
                      {/* Cropped Face Thumbnail */}
                      <div className="h-[120px] w-[120px] overflow-hidden rounded-md border border-[#2E3440]">
                        <FaceAvatar
                          thumbUrl={face.media_thumb_url ?? null}
                          box={{ x: face.x, y: face.y, w: face.w, h: face.h }}
                          alt={`Detected face in ${face.media_filename}`}
                        />
                      </div>

                      {/* Full Photo Context with Bounding Box */}
                      <div className="flex h-[120px] items-center justify-center overflow-hidden rounded-md bg-[#111214]">
                        {face.media_thumb_url && (
                          <div className="relative inline-flex h-full max-w-full items-center justify-center">
                            <img
                              src={face.media_thumb_url}
                              alt={face.media_filename || 'Source photo'}
                              referrerPolicy="no-referrer"
                              className="h-full w-auto max-w-full object-contain"
                            />
                            <div
                              style={{
                                left: `${face.x * 100}%`,
                                top: `${face.y * 100}%`,
                                width: `${face.w * 100}%`,
                                height: `${face.h * 100}%`,
                              }}
                              className="pointer-events-none absolute rounded-sm border-2 border-[#E5A93B]"
                            />
                          </div>
                        )}
                      </div>

                      {/* Review Actions */}
                      <div className="flex flex-col justify-between gap-3">
                        <div>
                          <div className="flex flex-wrap items-center gap-2 text-[13px]">
                            <span className="font-semibold text-white">
                              {face.suggested_person_name
                                ? `Suggested: ${face.suggested_person_name}`
                                : 'Unassigned face region'}
                            </span>
                            {face.confidence > 0 && (
                              <>
                                <span aria-hidden="true" className="text-[#4B5262]">
                                  ·
                                </span>
                                <span className="font-mono text-[12px] tabular-nums text-[#E5A93B]">
                                  cos {face.confidence.toFixed(2)}
                                </span>
                              </>
                            )}
                          </div>
                          <p className="mt-1 font-mono text-[11px] text-[#7E8594]">
                            {face.media_filename} · {face.source}
                          </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                          <select
                            aria-label={`Assign person for face in ${face.media_filename}`}
                            value={selectedPersonId}
                            onChange={(e) =>
                              setCustomPersonMap((prev) => ({
                                ...prev,
                                [face.id]: e.target.value,
                              }))
                            }
                            className="h-8 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
                          >
                            <option value="">Choose person...</option>
                            {people.map((p) => (
                              <option key={p.id} value={p.id}>
                                {p.name}
                              </option>
                            ))}
                          </select>

                          <button
                            type="button"
                            disabled={isBusy || !selectedPersonId}
                            onClick={() => handleConfirm(face)}
                            className="flex h-8 items-center gap-1 rounded-md bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-40 whitespace-nowrap"
                          >
                            <Check className="h-3.5 w-3.5" />
                            Confirm
                          </button>

                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => handleReject(face)}
                            title="Reject this person suggestion — Folio remembers this rejection so this face is never suggested for that person again"
                            className="flex h-8 items-center gap-1 rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-3 text-[12px] text-[#C4C9D4] hover:bg-[#2A1D20] hover:text-[#FCA5A5] disabled:opacity-40 whitespace-nowrap"
                          >
                            <X className="h-3.5 w-3.5" />
                            {face.suggested_person_name ? `Not ${face.suggested_person_name}` : 'Reject'}
                          </button>

                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => handleDismissFace(face.id)}
                            title="Dismiss as false positive / ignore this face"
                            aria-label={`Dismiss face in ${face.media_filename}`}
                            className="flex h-8 w-8 items-center justify-center rounded-md border border-[#2A2F3A] bg-[#14161A] text-[#7E8594] hover:bg-[#2A1D20] hover:text-[#FCA5A5] disabled:opacity-40"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>

                          <div className="flex items-center gap-1.5 pl-1">
                            <input
                              type="text"
                              value={newNameMap[face.id] ?? ''}
                              onChange={(e) =>
                                setNewNameMap((prev) => ({ ...prev, [face.id]: e.target.value }))
                              }
                              placeholder="Or new person..."
                              aria-label={`New person name for face in ${face.media_filename}`}
                              className="h-8 w-36 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white placeholder-[#6E7584]"
                            />
                            <button
                              type="button"
                              disabled={isBusy || !(newNameMap[face.id] ?? '').trim()}
                              onClick={() => handleAssignNew(face.id)}
                              aria-label={`Create and assign new person for ${face.media_filename}`}
                              className="flex h-8 items-center gap-1 rounded-md bg-[#252932] px-2.5 text-[12px] text-white hover:bg-[#323846] disabled:opacity-40"
                            >
                              <UserPlus className="h-3.5 w-3.5" />
                              Create
                            </button>
                          </div>
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </>
        )}

        {/* TAB 2: UNKNOWN CLUSTERS */}
        {tab === 'clusters' && (
          <>
            {loading && clusters.length === 0 ? (
              <div className="space-y-3">
                {[1, 2, 3].map((n) => (
                  <div key={n} className="h-36 animate-pulse rounded-lg bg-[#16181C]" />
                ))}
              </div>
            ) : clusters.length === 0 ? (
              <div className="rounded-lg border border-[#242830] bg-[#16181C] p-12 text-center">
                <p className="text-[15px] font-medium text-white">No unknown face clusters</p>
                <p className="mx-auto mt-2 max-w-lg text-[13px] text-[#8B93A3]">
                  Unmatched faces discovered by YuNet + SFace are automatically clustered here so you can name an entire person group in one click.
                </p>
              </div>
            ) : (
              <div className="space-y-4">
                {clusters.map((cluster) => {
                  const isBusy = busyClusterId === cluster.clusterId;
                  const expanded = expandedClusters.has(cluster.clusterId);
                  const visibleFaces = expanded ? cluster.faces : cluster.faces.slice(0, 8);
                  const chosenPid = clusterPersonMap[cluster.clusterId] ?? '';
                  const typedName = clusterNewNameMap[cluster.clusterId] ?? '';

                  return (
                    <div
                      key={cluster.clusterId}
                      className="rounded-lg border border-[#242830] bg-[#16181C] p-4"
                    >
                      <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
                        <div className="flex items-center gap-2.5">
                          <span className="text-[14px] font-semibold text-white">
                            Unknown Person #{cluster.clusterId}
                          </span>
                          <span className="font-mono text-[12px] tabular-nums text-[#8B93A3]">
                            {cluster.faceCount} face{cluster.faceCount === 1 ? '' : 's'}
                          </span>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                          <div className="flex items-center gap-1.5">
                            <input
                              type="text"
                              value={typedName}
                              onChange={(e) =>
                                setClusterNewNameMap((prev) => ({
                                  ...prev,
                                  [cluster.clusterId]: e.target.value,
                                }))
                              }
                              placeholder="Name this person..."
                              aria-label={`New person name for unknown cluster ${cluster.clusterId}`}
                              className="h-8 w-40 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white placeholder-[#6E7584]"
                            />
                            <button
                              type="button"
                              disabled={isBusy || !typedName.trim()}
                              onClick={() => handleNameCluster(cluster.clusterId, true)}
                              className="flex h-8 items-center gap-1 rounded-md bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-40 whitespace-nowrap"
                            >
                              <UserPlus className="h-3.5 w-3.5" />
                              Name All ({cluster.faceCount})
                            </button>
                          </div>

                          {people.length > 0 && (
                            <div className="flex items-center gap-1.5">
                              <select
                                aria-label={`Assign unknown cluster ${cluster.clusterId} to existing person`}
                                value={chosenPid}
                                onChange={(e) =>
                                  setClusterPersonMap((prev) => ({
                                    ...prev,
                                    [cluster.clusterId]: e.target.value,
                                  }))
                                }
                                className="h-8 rounded-md border border-[#2A2F3A] bg-[#111214] px-2 text-[12px] text-white"
                              >
                                <option value="">Or assign existing...</option>
                                {people.map((p) => (
                                  <option key={p.id} value={p.id}>
                                    {p.name}
                                  </option>
                                ))}
                              </select>
                              <button
                                type="button"
                                disabled={isBusy || !chosenPid}
                                onClick={() => handleNameCluster(cluster.clusterId, false)}
                                className="flex h-8 items-center gap-1 rounded-md bg-[#252932] px-2.5 text-[12px] text-white hover:bg-[#323846] disabled:opacity-40 whitespace-nowrap"
                              >
                                <Check className="h-3.5 w-3.5" />
                                Assign
                              </button>
                            </div>
                          )}

                          <button
                            type="button"
                            disabled={isBusy}
                            onClick={() => handleDismissCluster(cluster.clusterId)}
                            title="Dismiss all faces in this cluster"
                            className="flex h-8 items-center gap-1 rounded-md border border-[#2A2F3A] bg-[#14161A] px-2.5 text-[12px] text-[#8B93A3] hover:bg-[#2A1D20] hover:text-[#FCA5A5] disabled:opacity-40"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>

                      {/* Cluster Face Crops */}
                      <div className="grid grid-cols-4 gap-2.5 sm:grid-cols-6 md:grid-cols-8">
                        {visibleFaces.map((face) => (
                          <div
                            key={face.id}
                            className="group relative aspect-square overflow-hidden rounded-md border border-[#2E3440] bg-[#111214]"
                          >
                            <FaceAvatar
                              thumbUrl={face.media_thumb_url ?? null}
                              box={{ x: face.x, y: face.y, w: face.w, h: face.h }}
                              alt={`Face in ${face.media_filename}`}
                            />
                            <button
                              type="button"
                              disabled={busyId === face.id}
                              onClick={() => handleDismissFace(face.id)}
                              title={`Remove face from ${face.media_filename}`}
                              aria-label={`Dismiss face in ${face.media_filename}`}
                              className="absolute right-1 top-1 flex h-5 w-5 items-center justify-center rounded bg-black/75 text-[#D7DBE3] opacity-0 transition-opacity group-hover:opacity-100 hover:bg-[#7F1D1D] hover:text-white"
                            >
                              <X className="h-3 w-3" />
                            </button>
                          </div>
                        ))}
                      </div>

                      {cluster.faceCount > 8 && (
                        <button
                          type="button"
                          onClick={() => toggleClusterExpanded(cluster.clusterId)}
                          className="mt-3 flex items-center gap-1 text-[12px] text-[#8B93A3] hover:text-white"
                        >
                          {expanded ? (
                            <>
                              <ChevronUp className="h-3.5 w-3.5" />
                              Show fewer
                            </>
                          ) : (
                            <>
                              <ChevronDown className="h-3.5 w-3.5" />
                              Show all {cluster.faceCount} faces in cluster
                            </>
                          )}
                        </button>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
};
