import React from 'react';
import { Calendar, Search, X } from 'lucide-react';
import type { MediaFilter } from '../types';

interface FilterBarProps {
  filter: MediaFilter;
  totalCount: number;
  queryMs: number;
  thumbSize: number;
  activeContextLabel: string | null;
  onChangeFilter: (patch: Partial<MediaFilter>) => void;
  onClearAll: () => void;
  onChangeThumbSize: (size: number) => void;
}

export const FilterBar: React.FC<FilterBarProps> = ({
  filter,
  totalCount,
  queryMs,
  thumbSize,
  activeContextLabel,
  onChangeFilter,
  onClearAll,
  onChangeThumbSize,
}) => {
  const hasActiveFilters =
    Boolean(filter.q) ||
    filter.folderId !== null ||
    filter.tagId !== null ||
    filter.personId !== null ||
    filter.minRating > 0 ||
    filter.mediaType !== 'all' ||
    filter.format !== 'all' ||
    filter.gps !== 'all' ||
    filter.missingOnly ||
    Boolean(filter.dateFrom) ||
    Boolean(filter.dateTo);

  return (
    <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#242830] bg-[#14161A] px-4 py-2 xl:flex-nowrap">
      {/* Left: Search + Combinable Filters */}
      <div className="flex min-w-0 flex-wrap items-center gap-2 xl:flex-nowrap">
        <div className="relative flex items-center">
          <Search className="pointer-events-none absolute left-2.5 h-3.5 w-3.5 text-[#7E8594]" />
          <input
            type="search"
            value={filter.q}
            onChange={(e) => onChangeFilter({ q: e.target.value })}
            placeholder="Search files, tags, people, place..."
            aria-label="Search library"
            className="h-8 w-48 rounded-md border border-[#2A2F3A] bg-[#1A1D23] pl-8 pr-2.5 text-[12px] text-[#F3F4F6] placeholder-[#6E7584] focus:border-[#E5A93B] focus:outline-none 2xl:w-60"
          />
        </div>

        <select
          aria-label="Minimum star rating"
          value={filter.minRating}
          onChange={(e) => onChangeFilter({ minRating: Number(e.target.value) })}
          className="h-8 rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-2 text-[12px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
        >
          <option value={0}>Any rating</option>
          <option value={1}>1★+</option>
          <option value={2}>2★+</option>
          <option value={3}>3★+</option>
          <option value={4}>4★+</option>
          <option value={5}>5★ only</option>
        </select>

        <select
          aria-label="Filter by format"
          value={filter.format}
          onChange={(e) => {
            const nextFmt = e.target.value as MediaFilter['format'];
            onChangeFilter({
              format: nextFmt,
              mediaType: nextFmt === 'MP4' || nextFmt === 'MOV' ? 'video' : 'all',
            });
          }}
          className="h-8 rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-2 text-[12px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
        >
          <option value="all">All formats</option>
          <option value="JPG">JPG</option>
          <option value="HEIC">HEIC / HEIF</option>
          <option value="PNG">PNG</option>
          <option value="MP4">MP4 Video</option>
          <option value="MOV">MOV Video</option>
        </select>

        <select
          aria-label="Filter by GPS"
          value={filter.gps}
          onChange={(e) => onChangeFilter({ gps: e.target.value as MediaFilter['gps'] })}
          className="h-8 rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-2 text-[12px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
        >
          <option value="all">GPS: Any</option>
          <option value="has_gps">Has GPS</option>
          <option value="no_gps">No GPS</option>
        </select>

        <div className="hidden items-center gap-1 xl:flex">
          <Calendar className="h-3.5 w-3.5 shrink-0 text-[#7E8594]" />
          <input
            type="date"
            aria-label="Date from"
            value={filter.dateFrom}
            onChange={(e) => onChangeFilter({ dateFrom: e.target.value })}
            className="h-8 w-[114px] rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-1.5 text-[11px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
          />
          <span className="text-[11px] text-[#6E7584]">–</span>
          <input
            type="date"
            aria-label="Date to"
            value={filter.dateTo}
            onChange={(e) => onChangeFilter({ dateTo: e.target.value })}
            className="h-8 w-[114px] rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-1.5 text-[11px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
          />
        </div>

        <select
          aria-label="Sort order"
          value={filter.sortBy}
          onChange={(e) => onChangeFilter({ sortBy: e.target.value as MediaFilter['sortBy'] })}
          className="h-8 rounded-md border border-[#2A2F3A] bg-[#1A1D23] px-2 text-[12px] text-[#D7DBE3] focus:border-[#E5A93B] focus:outline-none"
        >
          <option value="taken_desc">Newest</option>
          <option value="taken_asc">Oldest</option>
          <option value="rating_desc">Top rated</option>
          <option value="name_asc">Name A–Z</option>
        </select>

        {hasActiveFilters && (
          <button
            type="button"
            onClick={onClearAll}
            className="flex h-8 items-center gap-1 rounded-md px-2 text-[12px] text-[#E5A93B] transition-colors hover:bg-[#232730] whitespace-nowrap shrink-0"
          >
            <X className="h-3.5 w-3.5" />
            Clear
          </button>
        )}
      </div>

      {/* Right: Context Count + Thumbnail Size Slider */}
      <div className="flex items-center gap-3 shrink-0">
        <div className="flex items-center gap-1.5 text-[12px] text-[#8B93A3] whitespace-nowrap">
          {activeContextLabel && (
            <>
              <span className="max-w-[130px] truncate font-medium text-[#E5E7EB]">
                {activeContextLabel}
              </span>
              <span aria-hidden="true">·</span>
            </>
          )}
          <span className="font-mono tabular-nums text-[#D7DBE3]">
            {totalCount.toLocaleString()} {totalCount === 1 ? 'item' : 'items'}
          </span>
          <span aria-hidden="true" className="hidden 2xl:inline">·</span>
          <span className="hidden font-mono text-[11px] tabular-nums text-[#6E7584] 2xl:inline">
            {queryMs}ms
          </span>
        </div>

        <label className="flex items-center gap-1.5 text-[11px] text-[#8B93A3]">
          <span className="sr-only">Thumbnail size</span>
          <input
            type="range"
            min={120}
            max={320}
            step={16}
            value={thumbSize}
            onChange={(e) => onChangeThumbSize(Number(e.target.value))}
            aria-label="Thumbnail size"
            className="h-1 w-16 cursor-pointer accent-[#E5A93B]"
          />
        </label>
      </div>
    </div>
  );
};
