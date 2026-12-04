import React, { useState } from 'react';
import { GitMerge, Pencil, Play, ScanFace, User } from 'lucide-react';
import { mergePeople, renamePerson } from '../api';
import type { PersonItem } from '../types';

interface PeopleViewProps {
  people: PersonItem[];
  pendingFacesCount: number;
  onSelectPerson: (person: PersonItem) => void;
  onSlideshowPerson: (person: PersonItem) => void;
  onOpenFaceReview: () => void;
  onChanged: () => Promise<void>;
}

export const FaceAvatar: React.FC<{
  thumbUrl: string | null;
  box: { x: number; y: number; w: number; h: number } | null;
  alt: string;
  className?: string;
}> = ({ thumbUrl, box, alt, className = 'h-full w-full' }) => {
  if (!thumbUrl) {
    return (
      <div className={`flex items-center justify-center bg-[#20242D] text-[#6E7584] ${className}`}>
        <User className="h-10 w-10" />
      </div>
    );
  }
  const cx = box ? (box.x + box.w / 2) * 100 : 50;
  const cy = box ? (box.y + box.h / 2) * 100 : 35;
  const scale = box ? Math.min(4.2, Math.max(1.25, 0.54 / Math.max(box.w, box.h))) : 1.1;

  return (
    <div className={`overflow-hidden bg-[#181B21] ${className}`}>
      <img
        src={thumbUrl}
        alt={alt}
        referrerPolicy="no-referrer"
        style={{
          objectPosition: `${cx.toFixed(1)}% ${cy.toFixed(1)}%`,
          transformOrigin: `${cx.toFixed(1)}% ${cy.toFixed(1)}%`,
          transform: `scale(${scale.toFixed(2)})`,
        }}
        className="h-full w-full object-cover"
      />
    </div>
  );
};

export const PeopleView: React.FC<PeopleViewProps> = ({
  people,
  pendingFacesCount,
  onSelectPerson,
  onSlideshowPerson,
  onOpenFaceReview,
  onChanged,
}) => {
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editName, setEditName] = useState('');
  const [mergeSource, setMergeSource] = useState('');
  const [mergeTarget, setMergeTarget] = useState('');
  const [showMerge, setShowMerge] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleRename = async (id: number) => {
    if (!editName.trim()) return;
    setError(null);
    try {
      await renamePerson(id, editName.trim());
      setEditingId(null);
      await onChanged();
    } catch (err: any) {
      setError(err.message);
    }
  };

  const handleMerge = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!mergeSource || !mergeTarget || mergeSource === mergeTarget) return;
    setError(null);
    try {
      await mergePeople(Number(mergeSource), Number(mergeTarget));
      setMergeSource('');
      setMergeTarget('');
      setShowMerge(false);
      await onChanged();
    } catch (err: any) {
      setError(err.message);
    }
  };

  return (
    <div className="flex flex-1 flex-col overflow-y-auto bg-[#111214] px-8 py-6">
      <div className="mx-auto w-full max-w-6xl">
        <div className="mb-6 flex flex-wrap items-end justify-between gap-4 border-b border-[#242830] pb-4">
          <div>
            <h1 className="text-[22px] font-semibold tracking-tight text-white">People</h1>
            <p className="mt-1 text-[13px] text-[#8B93A3]">
              {people.length} known {people.length === 1 ? 'person' : 'people'} · Seeded from imported XMP-MWG and Microsoft Photo face regions
            </p>
          </div>
          <div className="flex items-center gap-2.5">
            {people.length >= 2 && (
              <button
                type="button"
                onClick={() => setShowMerge((v) => !v)}
                className="flex h-8 items-center gap-1.5 rounded-md border border-[#2A2F3A] bg-[#181B21] px-3 text-[12px] text-[#D7DBE3] hover:bg-[#232730] whitespace-nowrap"
              >
                <GitMerge className="h-3.5 w-3.5" />
                Merge People
              </button>
            )}
            <button
              type="button"
              onClick={onOpenFaceReview}
              className="flex h-8 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3.5 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] whitespace-nowrap"
            >
              <ScanFace className="h-3.5 w-3.5" />
              Review Faces ({pendingFacesCount})
            </button>
          </div>
        </div>

        {error && (
          <div className="mb-4 rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3.5 py-2 text-[12px] text-[#FCA5A5]">
            {error}
          </div>
        )}

        {showMerge && (
          <form
            onSubmit={handleMerge}
            className="mb-6 flex flex-wrap items-center gap-2.5 rounded-lg border border-[#2A2F3A] bg-[#16181C] p-4"
          >
            <span className="text-[12px] font-medium text-[#A1A7B3]">Merge</span>
            <select
              aria-label="Person to merge from"
              value={mergeSource}
              onChange={(e) => setMergeSource(e.target.value)}
              className="h-8 rounded border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
            >
              <option value="">Select person...</option>
              {people.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.media_count})
                </option>
              ))}
            </select>
            <span className="text-[12px] text-[#7E8594]">into</span>
            <select
              aria-label="Target person to keep"
              value={mergeTarget}
              onChange={(e) => setMergeTarget(e.target.value)}
              className="h-8 rounded border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
            >
              <option value="">Target person...</option>
              {people.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.media_count})
                </option>
              ))}
            </select>
            <button
              type="submit"
              className="h-8 rounded bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214]"
            >
              Confirm Merge
            </button>
          </form>
        )}

        {people.length === 0 ? (
          <div className="rounded-lg border border-[#242830] bg-[#16181C] p-12 text-center">
            <p className="text-[14px] text-[#D7DBE3]">No people confirmed yet.</p>
            <p className="mt-1 text-[13px] text-[#8B93A3]">
              Open Face Review to confirm detected faces in your local library.
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-5 sm:grid-cols-2 lg:grid-cols-3">
            {people.map((person) => (
              <div
                key={person.id}
                className="flex flex-col overflow-hidden rounded-lg border border-[#242830] bg-[#16181C] transition-colors hover:border-[#3A4150]"
              >
                <button
                  type="button"
                  onClick={() => onSelectPerson(person)}
                  aria-label={`View all media of ${person.name}`}
                  className="aspect-[4/3] w-full overflow-hidden text-left focus:outline-none"
                >
                  <FaceAvatar
                    thumbUrl={person.cover_thumb_url}
                    box={person.cover_box}
                    alt={person.name}
                    className="h-full w-full"
                  />
                </button>

                <div className="flex items-center justify-between gap-2 p-4">
                  {editingId === person.id ? (
                    <div className="flex flex-1 items-center gap-1.5">
                      <input
                        type="text"
                        value={editName}
                        onChange={(e) => setEditName(e.target.value)}
                        aria-label={`Rename ${person.name}`}
                        className="h-8 min-w-0 flex-1 rounded border border-[#E5A93B] bg-[#111214] px-2 text-[13px] text-white"
                      />
                      <button
                        type="button"
                        onClick={() => handleRename(person.id)}
                        className="h-8 rounded bg-[#E5A93B] px-2.5 text-[12px] font-semibold text-[#111214]"
                      >
                        Save
                      </button>
                      <button
                        type="button"
                        onClick={() => setEditingId(null)}
                        className="h-8 px-1.5 text-[12px] text-[#8B93A3]"
                      >
                        Cancel
                      </button>
                    </div>
                  ) : (
                    <>
                      <button
                        type="button"
                        onClick={() => onSelectPerson(person)}
                        className="min-w-0 flex-1 text-left"
                      >
                        <p className="truncate text-[15px] font-semibold text-white">
                          {person.name}
                        </p>
                        <p className="mt-0.5 font-mono text-[12px] tabular-nums text-[#8B93A3]">
                          {person.media_count} {person.media_count === 1 ? 'photo' : 'photos'}
                        </p>
                      </button>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => {
                            setEditingId(person.id);
                            setEditName(person.name);
                          }}
                          aria-label={`Rename ${person.name}`}
                          className="flex h-8 w-8 items-center justify-center rounded text-[#8B93A3] hover:bg-[#232730] hover:text-white"
                        >
                          <Pencil className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => onSlideshowPerson(person)}
                          aria-label={`Play slideshow of ${person.name}`}
                          className="flex h-8 items-center gap-1 rounded bg-[#242830] px-2.5 text-[12px] font-medium text-[#E5E7EB] hover:bg-[#313744]"
                        >
                          <Play className="h-3 w-3" />
                          Play
                        </button>
                      </div>
                    </>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
