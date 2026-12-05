import React, { useEffect, useMemo, useRef, useState } from 'react';
import L from 'leaflet';
import { Check, Copy, Crosshair, MapPin, Play, X } from 'lucide-react';
import { assignMediaGps, getTileUrlTemplate } from '../api';
import { clusterGeoPoints } from '../lib/geoCluster';
import type { GeoCluster, MediaItem } from '../types';

interface MapViewProps {
  allMedia: MediaItem[];
  cachedTilesCount: number;
  onOpenViewer: (items: MediaItem[], startIndex: number) => void;
  onStartSlideshow: (items: MediaItem[]) => void;
  onGpsUpdated: () => Promise<void>;
}

export const MapView: React.FC<MapViewProps> = ({
  allMedia,
  cachedTilesCount,
  onOpenViewer,
  onStartSlideshow,
  onGpsUpdated,
}) => {
  const mapElRef = useRef<HTMLDivElement | null>(null);
  const mapRef = useRef<L.Map | null>(null);
  const layerGroupRef = useRef<L.LayerGroup | null>(null);

  const [zoom, setZoom] = useState(3);
  const [selectedCluster, setSelectedCluster] = useState<GeoCluster | null>(null);
  const [pickingMode, setPickingMode] = useState(false);
  const [selectedUntaggedIds, setSelectedUntaggedIds] = useState<Set<number>>(new Set());
  const [pickedCoords, setPickedCoords] = useState<{ lat: number; lon: number } | null>(null);
  const [locationLabel, setLocationLabel] = useState('');
  const [copySourceId, setCopySourceId] = useState<string>('');
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const geotagged = useMemo(
    () => allMedia.filter((m) => m.lat !== null && m.lon !== null),
    [allMedia]
  );
  const untagged = useMemo(
    () => allMedia.filter((m) => m.lat === null || m.lon === null),
    [allMedia]
  );

  const clusters = useMemo(() => {
    return clusterGeoPoints(
      geotagged.map((m) => ({
        id: m.id,
        lat: m.lat!,
        lon: m.lon!,
        thumb_url: m.thumb_url,
        location_name: m.location_name,
      })),
      zoom
    );
  }, [geotagged, zoom]);

  const mediaById = useMemo(() => new Map(allMedia.map((m) => [m.id, m])), [allMedia]);

  const selectedClusterMedia = useMemo(() => {
    if (!selectedCluster) return [];
    return selectedCluster.mediaIds
      .map((id) => mediaById.get(id))
      .filter((m): m is MediaItem => Boolean(m));
  }, [selectedCluster, mediaById]);

  const pickingModeRef = useRef(pickingMode);
  pickingModeRef.current = pickingMode;

  // Initialize Leaflet map with local offline cached tile protocol
  useEffect(() => {
    const el = mapElRef.current;
    if (!el || mapRef.current) return;

    const map = L.map(el, {
      center: [45, 22],
      zoom: 3,
      minZoom: 2,
      maxZoom: 18,
      zoomControl: true,
    });

    L.tileLayer(getTileUrlTemplate(), {
      maxZoom: 18,
      attribution: '© <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">OpenStreetMap</a> contributors · cached locally',
    }).addTo(map);

    const group = L.layerGroup().addTo(map);
    layerGroupRef.current = group;
    mapRef.current = map;

    map.on('zoomend', () => {
      setZoom(map.getZoom());
    });

    map.on('click', (e: L.LeafletMouseEvent) => {
      if (pickingModeRef.current) {
        setPickedCoords({ lat: e.latlng.lat, lon: e.latlng.lng });
      }
    });

    return () => {
      map.remove();
      mapRef.current = null;
      layerGroupRef.current = null;
    };
  }, []);

  // Render clustered markers
  useEffect(() => {
    const group = layerGroupRef.current;
    if (!group) return;
    group.clearLayers();

    for (const cluster of clusters) {
      const isSelected = selectedCluster?.id === cluster.id;
      const icon = L.divIcon({
        className: 'folio-cluster-icon',
        html: `<button type="button" aria-label="Cluster ${cluster.label} (${cluster.count} items)" style="
          display:flex;align-items:center;gap:6px;padding:3px 8px 3px 3px;
          border-radius:6px;background:${isSelected ? '#E5A93B' : '#181B21'};
          color:${isSelected ? '#111214' : '#F3F4F6'};
          border:1.5px solid ${isSelected ? '#FFF' : '#E5A93B'};
          box-shadow:0 4px 12px rgba(0,0,0,0.45);
          font-family:JetBrains Mono,monospace;font-size:11px;font-weight:600;
          white-space:nowrap;cursor:pointer;
        ">
          <img src="${cluster.coverThumbUrl}" alt="" style="width:24px;height:24px;border-radius:4px;object-fit:cover;" />
          <span>${cluster.count.toLocaleString()}</span>
        </button>`,
        iconSize: [64, 32],
        iconAnchor: [32, 16],
      });

      const marker = L.marker([cluster.lat, cluster.lon], { icon });
      marker.on('click', () => {
        if (!pickingModeRef.current) {
          setSelectedCluster(cluster);
        }
      });
      marker.addTo(group);
    }

    if (pickedCoords) {
      L.circleMarker([pickedCoords.lat, pickedCoords.lon], {
        radius: 9,
        color: '#FFFFFF',
        weight: 2,
        fillColor: '#E5A93B',
        fillOpacity: 0.95,
      }).addTo(group);
    }
  }, [clusters, selectedCluster, pickedCoords]);

  const toggleUntagged = (id: number) => {
    setSelectedUntaggedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleApplyPickedGps = async () => {
    if (!pickedCoords || selectedUntaggedIds.size === 0) return;
    setSaving(true);
    try {
      await assignMediaGps({
        mediaIds: Array.from(selectedUntaggedIds),
        lat: pickedCoords.lat,
        lon: pickedCoords.lon,
        locationName: locationLabel.trim() || undefined,
      });
      setNotice(`Assigned GPS to ${selectedUntaggedIds.size} item(s).`);
      setSelectedUntaggedIds(new Set());
      setPickedCoords(null);
      setLocationLabel('');
      setPickingMode(false);
      await onGpsUpdated();
    } finally {
      setSaving(false);
    }
  };

  const handleCopyFromPhoto = async () => {
    if (!copySourceId || selectedUntaggedIds.size === 0) return;
    setSaving(true);
    try {
      await assignMediaGps({
        mediaIds: Array.from(selectedUntaggedIds),
        copyFromMediaId: Number(copySourceId),
      });
      setNotice(`Copied GPS to ${selectedUntaggedIds.size} item(s).`);
      setSelectedUntaggedIds(new Set());
      setCopySourceId('');
      await onGpsUpdated();
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-[#111214]">
      {/* Map Top Controls Bar */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#242830] bg-[#14161A] px-5 py-2.5">
        <div className="flex items-center gap-3 text-[12px] text-[#A1A7B3]">
          <span className="font-medium text-white">OpenStreetMap</span>
          <span aria-hidden="true">·</span>
          <span className="font-mono tabular-nums">
            {geotagged.length.toLocaleString()} geotagged
          </span>
          <span aria-hidden="true">·</span>
          <span className="font-mono tabular-nums">
            {untagged.length.toLocaleString()} untagged
          </span>
          <span aria-hidden="true">·</span>
          <span className="font-mono tabular-nums text-[#7E8594]">
            {clusters.length} {clusters.length === 1 ? 'cluster' : 'clusters'}
          </span>
          {cachedTilesCount > 0 && (
            <>
              <span aria-hidden="true">·</span>
              <span className="font-mono tabular-nums text-[#7E8594]">
                {cachedTilesCount} cached tiles
              </span>
            </>
          )}
        </div>

        <div className="flex items-center gap-2">
          {notice && <span className="text-[12px] text-[#E5A93B]">{notice}</span>}
          <button
            type="button"
            onClick={() => {
              setPickingMode((v) => !v);
              setPickedCoords(null);
              setNotice(null);
            }}
            aria-pressed={pickingMode}
            className={`flex h-8 items-center gap-1.5 rounded-md px-3 text-[12px] font-medium transition-colors whitespace-nowrap ${
              pickingMode
                ? 'bg-[#E5A93B] text-[#111214]'
                : 'border border-[#2A2F3A] bg-[#1A1D23] text-[#E5E7EB] hover:bg-[#252932]'
            }`}
          >
            <Crosshair className="h-3.5 w-3.5" />
            {pickingMode ? 'Click Map to Drop Pin' : 'Assign GPS on Map'}
          </button>
        </div>
      </div>

      {/* Map + Cluster Side Drawer */}
      <div className="relative flex min-h-0 flex-1">
        <div
          ref={mapElRef}
          data-testid="osm-map-canvas"
          className={`flex-1 ${pickingMode ? 'cursor-crosshair' : ''}`}
        />

        {/* Selected Cluster Media Drawer */}
        {selectedCluster && (
          <aside
            aria-label="Cluster media"
            className="flex w-[320px] shrink-0 flex-col border-l border-[#242830] bg-[#16181C]"
          >
            <div className="flex items-center justify-between border-b border-[#242830] px-4 py-3">
              <div className="min-w-0">
                <h3 className="truncate text-[13px] font-semibold text-white">
                  {selectedCluster.label}
                </h3>
                <p className="font-mono text-[11px] tabular-nums text-[#8B93A3]">
                  {selectedClusterMedia.length} items · {selectedCluster.lat.toFixed(3)}°,{' '}
                  {selectedCluster.lon.toFixed(3)}°
                </p>
              </div>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => onStartSlideshow(selectedClusterMedia)}
                  aria-label="Play cluster slideshow"
                  className="flex h-7 items-center gap-1 rounded bg-[#252932] px-2 text-[11px] font-medium text-white hover:bg-[#323846]"
                >
                  <Play className="h-3 w-3" />
                  Play
                </button>
                <button
                  type="button"
                  onClick={() => setSelectedCluster(null)}
                  aria-label="Close cluster drawer"
                  className="flex h-7 w-7 items-center justify-center rounded text-[#8B93A3] hover:bg-[#252932] hover:text-white"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>

            <div className="grid flex-1 grid-cols-2 content-start gap-2 overflow-y-auto p-3">
              {selectedClusterMedia.map((item, idx) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => onOpenViewer(selectedClusterMedia, idx)}
                  aria-label={`Open ${item.filename}`}
                  className="group relative aspect-square overflow-hidden rounded bg-[#1D2028] ring-1 ring-[#272C36] hover:ring-[#E5A93B]"
                >
                  <img
                    src={item.thumb_url}
                    alt={item.filename}
                    referrerPolicy="no-referrer"
                    className="h-full w-full object-cover"
                  />
                  <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/80 to-transparent px-1.5 py-1 text-left">
                    <p className="truncate text-[10px] text-white">{item.filename}</p>
                  </div>
                </button>
              ))}
            </div>
          </aside>
        )}
      </div>

      {/* Bottom Untagged GPS Assignment Tray */}
      {untagged.length > 0 && (
        <div className="border-t border-[#242830] bg-[#16181C] px-5 py-3">
          <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-[12px]">
              <MapPin className="h-3.5 w-3.5 text-[#E5A93B]" />
              <span className="font-medium text-white">
                Untagged Media ({untagged.length})
              </span>
              <span className="text-[#8B93A3]">
                Select photos below, then click the map or copy GPS from a tagged photo.
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {selectedUntaggedIds.size > 0 && (
                <>
                  <select
                    aria-label="Copy GPS from geotagged photo"
                    value={copySourceId}
                    onChange={(e) => setCopySourceId(e.target.value)}
                    className="h-8 rounded-md border border-[#2A2F3A] bg-[#111214] px-2 text-[12px] text-[#D7DBE3]"
                  >
                    <option value="">Copy GPS from photo...</option>
                    {geotagged.slice(0, 40).map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.location_name || m.filename} ({m.lat?.toFixed(2)}, {m.lon?.toFixed(2)})
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    disabled={!copySourceId || saving}
                    onClick={handleCopyFromPhoto}
                    className="flex h-8 items-center gap-1 rounded-md bg-[#252932] px-3 text-[12px] font-medium text-white hover:bg-[#323846] disabled:opacity-40 whitespace-nowrap"
                  >
                    <Copy className="h-3.5 w-3.5" />
                    Copy to {selectedUntaggedIds.size}
                  </button>
                </>
              )}

              {pickedCoords && selectedUntaggedIds.size > 0 && (
                <>
                  <input
                    type="text"
                    value={locationLabel}
                    onChange={(e) => setLocationLabel(e.target.value)}
                    placeholder="Place name (optional)"
                    aria-label="Place name"
                    className="h-8 w-44 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
                  />
                  <button
                    type="button"
                    disabled={saving}
                    onClick={handleApplyPickedGps}
                    className="flex h-8 items-center gap-1 rounded-md bg-[#E5A93B] px-3 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] whitespace-nowrap"
                  >
                    <Check className="h-3.5 w-3.5" />
                    Assign ({pickedCoords.lat.toFixed(2)}°, {pickedCoords.lon.toFixed(2)}°) to{' '}
                    {selectedUntaggedIds.size}
                  </button>
                </>
              )}
            </div>
          </div>

          <div className="flex gap-2 overflow-x-auto pb-1">
            {untagged.slice(0, 30).map((item) => {
              const checked = selectedUntaggedIds.has(item.id);
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    toggleUntagged(item.id);
                    if (!pickingMode) setPickingMode(true);
                  }}
                  aria-pressed={checked}
                  aria-label={`Select untagged ${item.filename}`}
                  className={`relative h-14 w-14 shrink-0 overflow-hidden rounded transition-all ${
                    checked
                      ? 'ring-2 ring-[#E5A93B] ring-offset-2 ring-offset-[#16181C]'
                      : 'opacity-80 ring-1 ring-[#2A2F3A] hover:opacity-100'
                  }`}
                >
                  <img
                    src={item.thumb_url}
                    alt={item.filename}
                    referrerPolicy="no-referrer"
                    className="h-full w-full object-cover"
                  />
                </button>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
};
