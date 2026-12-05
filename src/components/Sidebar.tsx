import React, { useState } from 'react';
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Database,
  EyeOff,
  Folder,
  FolderOpen,
  MapPin,
  MapPinOff,
  Plus,
  RefreshCw,
  Star,
  Tag,
  Video,
  SlidersHorizontal,
} from 'lucide-react';
import type { FolderNode, LibraryStats, MediaFilter, TagNode } from '../types';

interface SidebarProps {
  folders: FolderNode[];
  tags: TagNode[];
  stats: LibraryStats | null;
  filter: MediaFilter;
  rescanning: boolean;
  onSelectFolder: (folderId: number | null) => void;
  onSelectTag: (tagId: number | null) => void;
  onQuickFilter: (patch: Partial<MediaFilter>) => void;
  onRescan: () => void;
  onOpenTagManager: () => void;
  onOpenLibraryModal: () => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  folders,
  tags,
  stats,
  filter,
  rescanning,
  onSelectFolder,
  onSelectTag,
  onQuickFilter,
  onRescan,
  onOpenTagManager,
  onOpenLibraryModal,
}) => {
  const [expandedFolders, setExpandedFolders] = useState<Set<number>>(new Set([1, 2, 3, 4, 5, 6]));
  const [expandedTags, setExpandedTags] = useState<Set<number>>(new Set([1, 2, 3, 4, 5, 6, 7, 8]));

  const toggleFolder = (id: number) => {
    setExpandedFolders((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const toggleTag = (id: number) => {
    setExpandedTags((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const renderFolder = (node: FolderNode, depth: number) => {
    const hasChildren = (node.children?.length ?? 0) > 0;
    const isExpanded = expandedFolders.has(node.id);
    const isSelected = filter.folderId === node.id;

    return (
      <div key={node.id}>
        <div
          className={`group flex items-center gap-1 rounded-md pr-2 transition-colors ${
            isSelected
              ? 'bg-[#252932] text-white'
              : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
          }`}
          style={{ paddingLeft: `${8 + depth * 14}px` }}
        >
          {hasChildren ? (
            <button
              type="button"
              onClick={() => toggleFolder(node.id)}
              aria-label={`${isExpanded ? 'Collapse' : 'Expand'} ${node.name}`}
              className="flex h-7 w-5 shrink-0 items-center justify-center text-[#7E8594] hover:text-white"
            >
              {isExpanded ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
            </button>
          ) : (
            <span className="w-5 shrink-0" />
          )}
          <button
            type="button"
            onClick={() => onSelectFolder(isSelected ? null : node.id)}
            aria-label={`Folder ${node.name}`}
            className="flex min-w-0 flex-1 items-center gap-2 py-1.5 text-left text-[13px]"
          >
            {isSelected || isExpanded ? (
              <FolderOpen className="h-3.5 w-3.5 shrink-0 text-[#E5A93B]" />
            ) : (
              <Folder className="h-3.5 w-3.5 shrink-0 text-[#8B93A3]" />
            )}
            <span className="truncate font-medium">{node.name}</span>
            {node.is_offline && (
              <span className="shrink-0 font-mono text-[10px] text-[#E5A93B]">offline</span>
            )}
          </button>
          <span className="shrink-0 font-mono text-[11px] tabular-nums text-[#7E8594]">
            {node.media_count.toLocaleString()}
          </span>
        </div>
        {hasChildren && isExpanded && (
          <div>{node.children!.map((child) => renderFolder(child, depth + 1))}</div>
        )}
      </div>
    );
  };

  const renderTag = (node: TagNode, depth: number) => {
    const hasChildren = (node.children?.length ?? 0) > 0;
    const isExpanded = expandedTags.has(node.id);
    const isSelected = filter.tagId === node.id;

    return (
      <div key={node.id}>
        <div
          className={`flex items-center gap-1 rounded-md pr-2 transition-colors ${
            isSelected
              ? 'bg-[#252932] text-white'
              : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
          }`}
          style={{ paddingLeft: `${8 + depth * 14}px` }}
        >
          {hasChildren ? (
            <button
              type="button"
              onClick={() => toggleTag(node.id)}
              aria-label={`${isExpanded ? 'Collapse' : 'Expand'} tag ${node.name}`}
              className="flex h-7 w-5 shrink-0 items-center justify-center text-[#7E8594] hover:text-white"
            >
              {isExpanded ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
            </button>
          ) : (
            <span className="w-5 shrink-0" />
          )}
          <button
            type="button"
            onClick={() => onSelectTag(isSelected ? null : node.id)}
            aria-label={`Tag ${node.full_path}`}
            className="flex min-w-0 flex-1 items-center gap-2 py-1.5 text-left text-[13px]"
          >
            <Tag className="h-3 w-3 shrink-0 text-[#7E8594]" />
            <span className="truncate">{node.name}</span>
          </button>
          <span className="shrink-0 font-mono text-[11px] tabular-nums text-[#7E8594]">
            {node.media_count}
          </span>
        </div>
        {hasChildren && isExpanded && (
          <div>{node.children!.map((child) => renderTag(child, depth + 1))}</div>
        )}
      </div>
    );
  };

  const isAllSelected =
    filter.folderId === null &&
    filter.tagId === null &&
    filter.personId === null &&
    filter.gps === 'all' &&
    filter.mediaType === 'all' &&
    filter.minRating === 0 &&
    !filter.missingOnly &&
    !filter.hiddenOnly;

  return (
    <aside
      aria-label="Library navigation"
      className="flex h-full w-[252px] shrink-0 flex-col border-r border-[#242830] bg-[#16181C]"
    >
      <div className="flex-1 overflow-y-auto px-3 py-4">
        {/* Quick Views */}
        <section className="mb-6">
          <div className="mb-1.5 flex items-center justify-between px-2">
            <h2 className="text-[12px] font-semibold tracking-tight text-[#8B93A3]">Catalog</h2>
          </div>
          <div className="space-y-0.5">
            <button
              type="button"
              onClick={() =>
                onQuickFilter({
                  folderId: null,
                  tagId: null,
                  personId: null,
                  gps: 'all',
                  mediaType: 'all',
                  format: 'all',
                  minRating: 0,
                  missingOnly: false,
                  hiddenOnly: false,
                  q: '',
                  dateFrom: '',
                  dateTo: '',
                })
              }
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                isAllSelected
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span>All Media</span>
              <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                {(stats?.totalMedia ?? 0).toLocaleString()}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onQuickFilter({ minRating: filter.minRating === 5 ? 0 : 5 })}
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                filter.minRating === 5
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span className="flex items-center gap-2">
                <Star className="h-3.5 w-3.5 text-[#E5A93B]" />
                Five Stars
              </span>
            </button>
            <button
              type="button"
              onClick={() =>
                onQuickFilter({ mediaType: filter.mediaType === 'video' ? 'all' : 'video' })
              }
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                filter.mediaType === 'video'
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span className="flex items-center gap-2">
                <Video className="h-3.5 w-3.5 text-[#8B93A3]" />
                Videos
              </span>
              <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                {(stats?.videosCount ?? 0).toLocaleString()}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onQuickFilter({ gps: filter.gps === 'has_gps' ? 'all' : 'has_gps' })}
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                filter.gps === 'has_gps'
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span className="flex items-center gap-2">
                <MapPin className="h-3.5 w-3.5 text-[#8B93A3]" />
                Has GPS
              </span>
              <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                {(stats?.hasGpsCount ?? 0).toLocaleString()}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onQuickFilter({ gps: filter.gps === 'no_gps' ? 'all' : 'no_gps' })}
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                filter.gps === 'no_gps'
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span className="flex items-center gap-2">
                <MapPinOff className="h-3.5 w-3.5 text-[#8B93A3]" />
                No GPS
              </span>
              <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                {(stats?.noGpsCount ?? 0).toLocaleString()}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onQuickFilter({ missingOnly: !filter.missingOnly })}
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                filter.missingOnly
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span className="flex items-center gap-2">
                <AlertTriangle
                  className={`h-3.5 w-3.5 ${
                    (stats?.missingCount ?? 0) > 0 ? 'text-[#E5A93B]' : 'text-[#8B93A3]'
                  }`}
                />
                Missing Files
              </span>
              <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                {(stats?.missingCount ?? 0).toLocaleString()}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onQuickFilter({ hiddenOnly: !filter.hiddenOnly })}
              className={`flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-[13px] transition-colors ${
                filter.hiddenOnly
                  ? 'bg-[#252932] font-medium text-white'
                  : 'text-[#C4C9D4] hover:bg-[#1C1F25] hover:text-white'
              }`}
            >
              <span className="flex items-center gap-2">
                <EyeOff className="h-3.5 w-3.5 text-[#8B93A3]" />
                Hidden
              </span>
              <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
                {(stats?.hiddenCount ?? 0).toLocaleString()}
              </span>
            </button>
          </div>
        </section>

        {/* Watched Folders Tree */}
        <section className="mb-6">
          <div className="mb-1.5 flex items-center justify-between px-2">
            <h2 className="text-[12px] font-semibold tracking-tight text-[#8B93A3]">Folders</h2>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={onRescan}
                disabled={rescanning}
                aria-label="Rescan watched folders"
                title="Incremental rescan"
                className="flex h-6 w-6 items-center justify-center rounded text-[#8B93A3] transition-colors hover:bg-[#232730] hover:text-white disabled:opacity-50"
              >
                <RefreshCw className={`h-3.5 w-3.5 ${rescanning ? 'animate-spin' : ''}`} />
              </button>
              <button
                type="button"
                onClick={onOpenLibraryModal}
                aria-label="Manage watched folders"
                title="Add or remove watched folders"
                className="flex h-6 w-6 items-center justify-center rounded text-[#8B93A3] transition-colors hover:bg-[#232730] hover:text-white"
              >
                <Plus className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
          <div className="space-y-0.5">{folders.map((f) => renderFolder(f, 0))}</div>
        </section>

        {/* Hierarchical Tags Tree */}
        <section>
          <div className="mb-1.5 flex items-center justify-between px-2">
            <h2 className="text-[12px] font-semibold tracking-tight text-[#8B93A3]">Tags</h2>
            <button
              type="button"
              onClick={onOpenTagManager}
              aria-label="Manage hierarchical tags"
              title="Add, rename, merge, or delete tags"
              className="flex h-6 items-center gap-1 rounded px-1.5 text-[11px] text-[#8B93A3] transition-colors hover:bg-[#232730] hover:text-white"
            >
              <SlidersHorizontal className="h-3 w-3" />
              <span>Edit</span>
            </button>
          </div>
          <div className="space-y-0.5">{tags.map((t) => renderTag(t, 0))}</div>
        </section>
      </div>

      {/* Bottom local SQLite & Architecture reference trigger */}
      <div className="border-t border-[#242830] p-3">
        <button
          type="button"
          onClick={onOpenLibraryModal}
          className="flex w-full items-center justify-between rounded-md px-2.5 py-2 text-[12px] text-[#A1A7B3] transition-colors hover:bg-[#1E2128] hover:text-white"
        >
          <span className="flex items-center gap-2 whitespace-nowrap">
            <Database className="h-3.5 w-3.5 text-[#8B93A3]" />
            Library &amp; Schema
          </span>
          <span className="font-mono text-[11px] tabular-nums text-[#7E8594]">
            {stats ? `${stats.dbSizeKb} KB` : ''}
          </span>
        </button>
      </div>
    </aside>
  );
};
