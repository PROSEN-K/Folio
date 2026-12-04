import React, { useEffect, useState } from 'react';
import { Check, UserPlus, X } from 'lucide-react';
import { fetchFaceReviewQueue, submitFaceDecision } from '../api';
import { FaceAvatar } from './PeopleView';
import type { FaceRegion, PersonItem } from '../types';

interface FaceReviewViewProps {
  people: PersonItem[];
  onUpdated: () => Promise<void>;
}

export const FaceReviewView: React.FC<FaceReviewViewProps> = ({ people, onUpdated }) => {
  const [threshold, setThreshold] = useState(0.62);
  const [queue, setQueue] = useState<FaceRegion[]>([]);
  const [loading, setLoading] = useState(true);
  const [customPersonMap, setCustomPersonMap] = useState<Record<number, string>>({});
  const [newNameMap, setNewNameMap] = useState<Record<number, string>>({});
  const [busyId, setBusyId] = useState<number | null>(null);

  const loadQueue = async (t = threshold) => {
    setLoading(true);
    try {
      const data = await fetchFaceReviewQueue(t);
      setQueue(data);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadQueue(threshold);
  }, [threshold]);

  const handleConfirm = async (face: FaceRegion) => {
    const chosenId = customPersonMap[face.id]
      ? Number(customPersonMap[face.id])
      : face.suggested_person_id;
    if (!chosenId) return;
    setBusyId(face.id);
    try {
      await submitFaceDecision(face.id, { action: 'confirm', personId: chosenId });
      await Promise.all([loadQueue(), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  const handleAssignNew = async (faceId: number) => {
    const name = (newNameMap[faceId] ?? '').trim();
    if (!name) return;
    setBusyId(faceId);
    try {
      await submitFaceDecision(faceId, { action: 'assign_new', newPersonName: name });
      setNewNameMap((prev) => ({ ...prev, [faceId]: '' }));
      await Promise.all([loadQueue(), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  const handleReject = async (faceId: number) => {
    setBusyId(faceId);
    try {
      await submitFaceDecision(faceId, { action: 'reject' });
      await Promise.all([loadQueue(), onUpdated()]);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="flex flex-1 flex-col overflow-y-auto bg-[#111214] px-8 py-6">
      <div className="mx-auto w-full max-w-5xl">
        <div className="mb-6 flex flex-wrap items-end justify-between gap-4 border-b border-[#242830] pb-4">
          <div>
            <h1 className="text-[22px] font-semibold tracking-tight text-white">Face Review</h1>
            <p className="mt-1 text-[13px] text-[#8B93A3]">
              Review unassigned XMP-MWG and Microsoft Photo face regions imported by ExifTool
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-4">
            <label className="flex items-center gap-2.5 text-[12px] text-[#A1A7B3]">
              <span>Threshold</span>
              <input
                type="range"
                min={0.5}
                max={0.95}
                step={0.05}
                value={threshold}
                onChange={(e) => setThreshold(Number(e.target.value))}
                aria-label="Face match confidence threshold"
                className="h-1 w-24 cursor-pointer accent-[#E5A93B]"
              />
              <span className="w-9 font-mono tabular-nums text-white">
                {Math.round(threshold * 100)}%
              </span>
            </label>
          </div>
        </div>

        {loading && queue.length === 0 ? (
          <div className="space-y-3">
            {[1, 2, 3].map((n) => (
              <div key={n} className="h-32 animate-pulse rounded-lg bg-[#16181C]" />
            ))}
          </div>
        ) : queue.length === 0 ? (
          <div className="rounded-lg border border-[#242830] bg-[#16181C] p-12 text-center">
            <p className="text-[15px] font-medium text-white">No unassigned face regions in queue</p>
            <p className="mx-auto mt-2 max-w-lg text-[13px] text-[#8B93A3]">
              Named MWG-RS and Microsoft Photo regions imported by ExifTool appear automatically under People. Unnamed face boxes appear here for confirmation. Automatic ONNX face detection on untagged photos is not bundled yet.
            </p>
          </div>
        ) : (
          <div className="space-y-4">
            {queue.map((face) => {
              const selectedPersonId = customPersonMap[face.id] ?? String(face.suggested_person_id ?? '');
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
                            <span aria-hidden="true" className="text-[#4B5262]">·</span>
                            <span className="font-mono text-[12px] tabular-nums text-[#E5A93B]">
                              {Math.round(face.confidence * 100)}% match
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
                          setCustomPersonMap((prev) => ({ ...prev, [face.id]: e.target.value }))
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
                        onClick={() => handleReject(face.id)}
                        className="flex h-8 items-center gap-1 rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-3 text-[12px] text-[#C4C9D4] hover:bg-[#2A1D20] hover:text-[#FCA5A5] disabled:opacity-40 whitespace-nowrap"
                      >
                        <X className="h-3.5 w-3.5" />
                        Reject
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
      </div>
    </div>
  );
};
