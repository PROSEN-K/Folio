import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ChevronRight, ClipboardPaste, Copy, ExternalLink, FolderOpen, EyeOff, MapPin, Maximize2, Trash2 } from 'lucide-react';
import {
  listOpenWithApps,
  openMediaExternal,
  pickOtherApp,
  revealMediaInFolder,
  type OpenWithApp,
} from '../api';
import type { MediaItem } from '../types';

interface ItemContextMenuProps {
  x: number;
  y: number;
  item: MediaItem;
  selectedCount: number;
  copiedGpsLabel: string | null;
  onClose: () => void;
  onView: () => void;
  onCopyGps: () => void;
  onPasteGps: () => void;
  onAssignGps: () => void;
  onNotify: (message: string) => void;
  onForget: () => void;
  /** True when the item is being shown in the Hidden view. */
  hiddenView: boolean;
  onToggleHidden: () => void;
}

let cachedApps: OpenWithApp[] | null = null;

const rowClass =
  'flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-left text-[12px] text-[#D7DBE3] hover:bg-[#252932] disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent';

export const ItemContextMenu: React.FC<ItemContextMenuProps> = ({
  x,
  y,
  item,
  selectedCount,
  copiedGpsLabel,
  onClose,
  onView,
  onCopyGps,
  onPasteGps,
  onAssignGps,
  onNotify,
  onForget,
  hiddenView,
  onToggleHidden,
}) => {
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState({ left: x, top: y });
  const [showApps, setShowApps] = useState(false);
  const [apps, setApps] = useState<OpenWithApp[] | null>(cachedApps);
  const unavailable = item.is_offline || item.is_missing;
  const canForget = item.is_missing && !item.is_offline;
  const visibleApps = (apps ?? []).filter((a) => a.kind === 'both' || a.kind === item.media_type);
  const hasGps = item.lat !== null && item.lon !== null;

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    setPos({
      left: Math.max(4, Math.min(x, window.innerWidth - r.width - 4)),
      top: Math.max(4, Math.min(y, window.innerHeight - r.height - 4)),
    });
  }, [x, y, showApps, apps]);

  useEffect(() => {
    const close = () => onClose();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onDown, true);
    window.addEventListener('resize', close);
    window.addEventListener('blur', close);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mousedown', onDown, true);
      window.removeEventListener('resize', close);
      window.removeEventListener('blur', close);
    };
  }, [onClose]);

  useEffect(() => {
    if (!showApps || apps) return;
    listOpenWithApps()
      .then((list) => {
        cachedApps = list;
        setApps(list);
      })
      .catch(() => setApps([]));
  }, [showApps, apps]);

  const run = async (label: string, fn: () => Promise<void>) => {
    onClose();
    try {
      await fn();
    } catch (err: any) {
      onNotify(`${label}: ${err?.message ?? err}`);
    }
  };

  return (
    <div
      ref={ref}
      role="menu"
      aria-label={`Actions for ${item.filename}`}
      style={{ left: pos.left, top: pos.top }}
      className="fixed z-[80] w-60 rounded-md border border-[#2A2F3A] bg-[#16181C] p-1 shadow-2xl"
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className="truncate px-2.5 pb-1 pt-1.5 font-mono text-[10px] uppercase tracking-wide text-[#6E7584]">
        {selectedCount > 1 ? `${selectedCount} selected` : item.filename}
      </div>

      <button type="button" role="menuitem" className={rowClass} onClick={() => { onClose(); onView(); }}>
        <Maximize2 className="h-3.5 w-3.5" /> View
      </button>
      <button
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={showApps}
        disabled={unavailable}
        className={rowClass}
        onClick={() => setShowApps((v) => !v)}
      >
        <ExternalLink className="h-3.5 w-3.5" /> Open with
        <ChevronRight className={`ml-auto h-3.5 w-3.5 transition-transform ${showApps ? 'rotate-90' : ''}`} />
      </button>
      {showApps && !unavailable && (
        <div className="mb-1 ml-3 border-l border-[#2A2F3A] pl-1.5">
          <button
            type="button"
            role="menuitem"
            className={rowClass}
            onClick={() => run('Open', () => openMediaExternal(item.id))}
          >
            Default app
          </button>
          {!apps && <div className="px-2.5 py-1.5 text-[11px] text-[#6E7584]">Looking for apps…</div>}
          {visibleApps.map((app) => (
            <button
              key={app.id}
              type="button"
              role="menuitem"
              title={app.id}
              className={rowClass}
              onClick={() => run(`Open with ${app.name}`, () => openMediaExternal(item.id, app.id))}
            >
              <span className="truncate">{app.name}</span>
            </button>
          ))}
          <button
            type="button"
            role="menuitem"
            className={rowClass}
            onClick={() =>
              run('Open with', async () => {
                const picked = await pickOtherApp();
                if (picked) await openMediaExternal(item.id, picked);
              })
            }
          >
            Or choose another app…
          </button>
        </div>
      )}
      <button
        type="button"
        role="menuitem"
        className={rowClass}
        onClick={() => run('Show in folder', () => revealMediaInFolder(item.id))}
      >
        <FolderOpen className="h-3.5 w-3.5" /> Show in folder
      </button>
      <button type="button" role="menuitem" className={rowClass} onClick={() => { onClose(); onToggleHidden(); }}>
        <EyeOff className="h-3.5 w-3.5" />
        {hiddenView ? 'Unhide' : 'Hide'}
        {selectedCount > 1 ? ` ${selectedCount} items` : ''}
      </button>
      {canForget && (
        <button
          type="button"
          role="menuitem"
          className={`${rowClass} text-[#F0B35B]`}
          onClick={() => { onClose(); onForget(); }}
        >
          <Trash2 className="h-3.5 w-3.5" />
          {selectedCount > 1 ? 'Remove missing from Folio…' : 'Remove from Folio…'}
        </button>
      )}

      <div className="my-1 h-px bg-[#242830]" />

      <button type="button" role="menuitem" disabled={!hasGps} className={rowClass} onClick={() => { onClose(); onCopyGps(); }}>
        <Copy className="h-3.5 w-3.5" /> Copy GPS
      </button>
      <button
        type="button"
        role="menuitem"
        disabled={!copiedGpsLabel}
        className={rowClass}
        onClick={() => { onClose(); onPasteGps(); }}
      >
        <ClipboardPaste className="h-3.5 w-3.5 text-[#4ADE80]" />
        <span className="truncate">
          {copiedGpsLabel
            ? `Paste GPS (${copiedGpsLabel}) to ${selectedCount > 1 ? `${selectedCount} items` : 'this item'}`
            : 'Paste GPS'}
        </span>
      </button>
      <button type="button" role="menuitem" className={rowClass} onClick={() => { onClose(); onAssignGps(); }}>
        <MapPin className="h-3.5 w-3.5" /> {hasGps && selectedCount <= 1 ? 'Edit GPS…' : 'Assign GPS…'}
      </button>
    </div>
  );
};
