import React, { useState } from 'react';
import { GitMerge, Pencil, Plus, Trash2, X } from 'lucide-react';
import { createTag, deleteTag, mergeTags, renameTag } from '../api';
import type { TagNode } from '../types';

interface TagManagerModalProps {
  allTagsFlat: TagNode[];
  onClose: () => void;
  onChanged: () => Promise<void>;
}

export const TagManagerModal: React.FC<TagManagerModalProps> = ({
  allTagsFlat,
  onClose,
  onChanged,
}) => {
  const [newName, setNewName] = useState('');
  const [parentId, setParentId] = useState<string>('');
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editingName, setEditingName] = useState('');
  const [mergeSourceId, setMergeSourceId] = useState<string>('');
  const [mergeTargetId, setMergeTargetId] = useState<string>('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newName.trim()) {
      setError('Enter a tag name.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await createTag(newName.trim(), parentId ? Number(parentId) : null);
      setNewName('');
      await onChanged();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setBusy(false);
    }
  };

  const handleRename = async (id: number) => {
    if (!editingName.trim()) return;
    setBusy(true);
    setError(null);
    try {
      await renameTag(id, editingName.trim());
      setEditingId(null);
      await onChanged();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setBusy(false);
    }
  };

  const handleMerge = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!mergeSourceId || !mergeTargetId) {
      setError('Select both source and target tags to merge.');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await mergeTags(Number(mergeSourceId), Number(mergeTargetId));
      setMergeSourceId('');
      setMergeTargetId('');
      await onChanged();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (id: number) => {
    setBusy(true);
    setError(null);
    try {
      await deleteTag(id);
      await onChanged();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Manage hierarchical tags"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4"
    >
      <div className="flex max-h-[86vh] w-full max-w-2xl flex-col overflow-hidden rounded-lg border border-[#2A2F3A] bg-[#16181C] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[#242830] px-5 py-3.5">
          <h2 className="text-[15px] font-semibold text-white">Hierarchical Tags</h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close tag manager"
            className="flex h-8 w-8 items-center justify-center rounded-md text-[#8B93A3] hover:bg-[#232730] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 space-y-6 overflow-y-auto p-5">
          {error && (
            <div className="rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3 py-2 text-[12px] text-[#FCA5A5]">
              {error}
            </div>
          )}

          {/* Create Tag */}
          <form onSubmit={handleCreate} className="space-y-2.5">
            <h3 className="text-[12px] font-semibold text-[#8B93A3]">Add Tag</h3>
            <div className="flex flex-wrap items-center gap-2">
              <select
                aria-label="Parent tag"
                value={parentId}
                onChange={(e) => setParentId(e.target.value)}
                className="h-9 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[13px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
              >
                <option value="">Top-level tag</option>
                {allTagsFlat.map((t) => (
                  <option key={t.id} value={t.id}>
                    Under: {t.full_path}
                  </option>
                ))}
              </select>
              <input
                type="text"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                placeholder="New tag name (e.g. Venice)"
                aria-label="New tag name"
                className="h-9 min-w-[180px] flex-1 rounded-md border border-[#2A2F3A] bg-[#111214] px-3 text-[13px] text-white placeholder-[#6E7584] focus:border-[#E5A93B] focus:outline-none"
              />
              <button
                type="submit"
                disabled={busy}
                className="flex h-9 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3.5 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-50 whitespace-nowrap"
              >
                <Plus className="h-3.5 w-3.5" />
                Add Tag
              </button>
            </div>
          </form>

          {/* Merge Tags */}
          <form onSubmit={handleMerge} className="space-y-2.5 border-t border-[#242830] pt-5">
            <h3 className="text-[12px] font-semibold text-[#8B93A3]">Merge Tags</h3>
            <div className="flex flex-wrap items-center gap-2">
              <select
                aria-label="Source tag to merge from"
                value={mergeSourceId}
                onChange={(e) => setMergeSourceId(e.target.value)}
                className="h-9 min-w-[160px] flex-1 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[13px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
              >
                <option value="">Merge from...</option>
                {allTagsFlat.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.full_path}
                  </option>
                ))}
              </select>
              <span className="text-[12px] text-[#7E8594]">into</span>
              <select
                aria-label="Target tag to merge into"
                value={mergeTargetId}
                onChange={(e) => setMergeTargetId(e.target.value)}
                className="h-9 min-w-[160px] flex-1 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[13px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
              >
                <option value="">Target tag...</option>
                {allTagsFlat.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.full_path}
                  </option>
                ))}
              </select>
              <button
                type="submit"
                disabled={busy}
                className="flex h-9 items-center gap-1.5 rounded-md bg-[#252932] px-3.5 text-[12px] font-medium text-white hover:bg-[#323846] disabled:opacity-50 whitespace-nowrap"
              >
                <GitMerge className="h-3.5 w-3.5" />
                Merge
              </button>
            </div>
          </form>

          {/* Existing Tags List */}
          <div className="border-t border-[#242830] pt-5">
            <h3 className="mb-2.5 text-[12px] font-semibold text-[#8B93A3]">
              All Tags ({allTagsFlat.length})
            </h3>
            <div className="divide-y divide-[#22262E] rounded-md border border-[#242830] bg-[#121417]">
              {allTagsFlat.map((tag) => (
                <div key={tag.id} className="flex items-center justify-between gap-3 px-3.5 py-2">
                  {editingId === tag.id ? (
                    <div className="flex flex-1 items-center gap-2">
                      <input
                        type="text"
                        value={editingName}
                        onChange={(e) => setEditingName(e.target.value)}
                        aria-label={`Rename tag ${tag.name}`}
                        className="h-8 flex-1 rounded border border-[#E5A93B] bg-[#1A1D23] px-2.5 text-[13px] text-white focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => handleRename(tag.id)}
                        className="h-8 rounded bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214]"
                      >
                        Save
                      </button>
                      <button
                        type="button"
                        onClick={() => setEditingId(null)}
                        className="h-8 rounded px-2 text-[12px] text-[#8B93A3] hover:text-white"
                      >
                        Cancel
                      </button>
                    </div>
                  ) : (
                    <>
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-[13px] text-[#E5E7EB]">{tag.full_path}</p>
                      </div>
                      <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                        {tag.media_count} items
                      </span>
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          onClick={() => {
                            setEditingId(tag.id);
                            setEditingName(tag.name);
                          }}
                          aria-label={`Rename ${tag.full_path}`}
                          className="flex h-7 w-7 items-center justify-center rounded text-[#8B93A3] hover:bg-[#232730] hover:text-white"
                        >
                          <Pencil className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => handleDelete(tag.id)}
                          aria-label={`Delete ${tag.full_path}`}
                          className="flex h-7 w-7 items-center justify-center rounded text-[#8B93A3] hover:bg-[#3A1B1E] hover:text-[#FCA5A5]"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </>
                  )}
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
