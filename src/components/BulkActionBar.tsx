import React, { useState } from 'react';
import { ClipboardPaste, MapPin, Play, Star, Tag, X } from 'lucide-react';
import type { MediaItem, TagNode } from '../types';

interface BulkActionBarProps {
  selectedCount: number;
  totalCount: number;
  allTagsFlat: TagNode[];
  copiedGpsSource: MediaItem | null;
  onBulkRate: (rating: number) => void;
  onBulkAddTag: (tagId: number) => void;
  onOpenAssignGps: () => void;
  onPasteCopiedGps: () => void;
  onStartSlideshow: () => void;
  onSelectAll: () => void;
  onClearSelection: () => void;
}

export const BulkActionBar: React.FC<BulkActionBarProps> = ({
  selectedCount,
  totalCount,
  allTagsFlat,
  copiedGpsSource,
  onBulkRate,
  onBulkAddTag,
  onOpenAssignGps,
  onPasteCopiedGps,
  onStartSlideshow,
  onSelectAll,
  onClearSelection,
}) => {
  const [selectedTagId, setSelectedTagId] = useState('');

  if (selectedCount === 0) return null;

  return (
    <div
      role="region"
      aria-label="Bulk selection actions"
      className="flex flex-wrap items-center justify-between gap-3 border-b border-[#2D3340] bg-[#1C2029] px-5 py-2"
    >
      <div className="flex items-center gap-3">
        <span className="font-mono text-[12px] font-medium tabular-nums text-[#E5A93B]">
          {selectedCount.toLocaleString()} selected
        </span>
        {selectedCount < totalCount && (
          <button
            type="button"
            onClick={onSelectAll}
            className="text-[12px] text-[#C4C9D4] underline-offset-2 hover:text-white hover:underline whitespace-nowrap"
          >
            Select all {totalCount.toLocaleString()}
          </button>
        )}
        <button
          type="button"
          onClick={onClearSelection}
          className="flex items-center gap-1 text-[12px] text-[#8B93A3] hover:text-white whitespace-nowrap"
        >
          <X className="h-3.5 w-3.5" />
          Clear
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2.5">
        {/* Bulk Rate */}
        <div className="flex items-center gap-0.5 rounded-md border border-[#2D3340] bg-[#14171D] px-1.5 py-1">
          <span className="px-1 text-[11px] text-[#8B93A3]">Rate</span>
          {[1, 2, 3, 4, 5].map((star) => (
            <button
              key={star}
              type="button"
              onClick={() => onBulkRate(star)}
              aria-label={`Set rating ${star} stars for selected`}
              className="flex h-6 w-6 items-center justify-center rounded hover:bg-[#252A35]"
            >
              <Star className="h-3.5 w-3.5 text-[#E5A93B]" />
            </button>
          ))}
          <button
            type="button"
            onClick={() => onBulkRate(0)}
            aria-label="Clear rating for selected"
            className="px-1.5 text-[11px] text-[#7E8594] hover:text-white"
          >
            0
          </button>
        </div>

        {/* Bulk Tag */}
        <div className="flex items-center gap-1.5">
          <select
            aria-label="Choose tag to apply to selection"
            value={selectedTagId}
            onChange={(e) => setSelectedTagId(e.target.value)}
            className="h-8 rounded-md border border-[#2D3340] bg-[#14171D] px-2.5 text-[12px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
          >
            <option value="">Bulk tag...</option>
            {allTagsFlat.map((t) => (
              <option key={t.id} value={t.id}>
                {t.full_path}
              </option>
            ))}
          </select>
          <button
            type="button"
            disabled={!selectedTagId}
            onClick={() => {
              if (!selectedTagId) return;
              onBulkAddTag(Number(selectedTagId));
              setSelectedTagId('');
            }}
            className="flex h-8 items-center gap-1.5 rounded-md bg-[#2A303D] px-3 text-[12px] font-medium text-white transition-colors hover:bg-[#363E4F] disabled:opacity-40 whitespace-nowrap"
          >
            <Tag className="h-3.5 w-3.5" />
            Apply Tag
          </button>
        </div>

        {/* Bulk Assign GPS */}
        <button
          type="button"
          onClick={onOpenAssignGps}
          className="flex h-8 items-center gap-1.5 rounded-md border border-[#2D3340] bg-[#14171D] px-3 text-[12px] font-medium text-[#E5E7EB] transition-colors hover:bg-[#252A35] whitespace-nowrap"
        >
          <MapPin className="h-3.5 w-3.5 text-[#E5A93B]" />
          Assign GPS
        </button>

        {copiedGpsSource && (
          <button
            type="button"
            onClick={onPasteCopiedGps}
            className="flex h-8 items-center gap-1.5 rounded-md border border-[#4ADE80]/50 bg-[#4ADE80]/10 px-3 text-[12px] font-medium text-[#4ADE80] transition-colors hover:bg-[#4ADE80]/20 whitespace-nowrap"
          >
            <ClipboardPaste className="h-3.5 w-3.5" />
            Paste GPS ({copiedGpsSource.location_name || copiedGpsSource.filename})
          </button>
        )}

        <button
          type="button"
          onClick={onStartSlideshow}
          className="flex h-8 items-center gap-1.5 rounded-md bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214] transition-colors hover:bg-[#F0B84C] whitespace-nowrap"
        >
          <Play className="h-3.5 w-3.5 fill-[#111214]" />
          Slideshow
        </button>
      </div>
    </div>
  );
};
