import React, { useEffect, useRef, useState } from 'react';
import L from 'leaflet';
import { Copy, MapPin, Trash2, X } from 'lucide-react';
import { assignMediaGps, getTileUrlTemplate } from '../api';
import type { MediaItem } from '../types';

interface GpsAssignModalProps {
  mediaIds: number[];
  geotaggedMedia: MediaItem[];
  onClose: () => void;
  onSaved: () => Promise<void>;
}

export const GpsAssignModal: React.FC<GpsAssignModalProps> = ({
  mediaIds,
  geotaggedMedia,
  onClose,
  onSaved,
}) => {
  const mapElRef = useRef<HTMLDivElement | null>(null);
  const mapRef = useRef<L.Map | null>(null);
  const markerRef = useRef<L.CircleMarker | null>(null);

  const [lat, setLat] = useState<string>('41.9028');
  const [lon, setLon] = useState<string>('12.4964');
  const [locationName, setLocationName] = useState<string>('');
  const [copySourceId, setCopySourceId] = useState<string>('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const el = mapElRef.current;
    if (!el || mapRef.current) return;

    const map = L.map(el, {
      center: [41.9028, 12.4964],
      zoom: 4,
    });

    L.tileLayer(getTileUrlTemplate(), { maxZoom: 18 }).addTo(map);

    const marker = L.circleMarker([41.9028, 12.4964], {
      radius: 8,
      color: '#FFFFFF',
      weight: 2,
      fillColor: '#E5A93B',
      fillOpacity: 1,
    }).addTo(map);
    markerRef.current = marker;

    map.on('click', (e: L.LeafletMouseEvent) => {
      setLat(e.latlng.lat.toFixed(5));
      setLon(e.latlng.lng.toFixed(5));
      marker.setLatLng(e.latlng);
    });

    mapRef.current = map;
    return () => {
      map.remove();
      mapRef.current = null;
      markerRef.current = null;
    };
  }, []);

  const handleSavePoint = async (e: React.FormEvent) => {
    e.preventDefault();
    const numLat = Number(lat);
    const numLon = Number(lon);
    if (!Number.isFinite(numLat) || !Number.isFinite(numLon) || numLat < -90 || numLat > 90 || numLon < -180 || numLon > 180) {
      setError('Enter valid coordinates (latitude -90 to 90, longitude -180 to 180).');
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await assignMediaGps({
        mediaIds,
        lat: numLat,
        lon: numLon,
        locationName: locationName.trim() || undefined,
      });
      await onSaved();
      onClose();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setSaving(false);
    }
  };

  const handleCopyFromPhoto = async () => {
    if (!copySourceId) return;
    setSaving(true);
    setError(null);
    try {
      await assignMediaGps({ mediaIds, copyFromMediaId: Number(copySourceId) });
      await onSaved();
      onClose();
    } catch (err: any) {
      setError(err.message);
    } finally {
      setSaving(false);
    }
  };

  const handleClearGps = async () => {
    setSaving(true);
    try {
      await assignMediaGps({ mediaIds, clear: true });
      await onSaved();
      onClose();
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Assign GPS location"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4"
    >
      <div className="w-full max-w-xl overflow-hidden rounded-lg border border-[#2A2F3A] bg-[#16181C] shadow-2xl">
        <div className="flex items-center justify-between border-b border-[#242830] px-5 py-3.5">
          <h2 className="text-[15px] font-semibold text-white">
            Assign GPS to {mediaIds.length} {mediaIds.length === 1 ? 'Item' : 'Items'}
          </h2>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close GPS dialog"
            className="flex h-8 w-8 items-center justify-center rounded-md text-[#8B93A3] hover:bg-[#232730] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 p-5">
          {error && (
            <div className="rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3 py-2 text-[12px] text-[#FCA5A5]">
              {error}
            </div>
          )}

          {/* Interactive OSM Map Picker */}
          <div>
            <p className="mb-2 text-[12px] text-[#8B93A3]">
              Click anywhere on the map to place a pin, or copy coordinates from another photo.
            </p>
            <div className="overflow-hidden rounded-md border border-[#2A2F3A]">
              <div ref={mapElRef} className="h-56 w-full cursor-crosshair" />
            </div>
          </div>

          <form onSubmit={handleSavePoint} className="space-y-3">
            <div className="grid grid-cols-3 gap-2.5">
              <label className="block">
                <span className="mb-1 block text-[11px] text-[#8B93A3]">Latitude</span>
                <input
                  type="text"
                  value={lat}
                  onChange={(e) => setLat(e.target.value)}
                  className="h-9 w-full rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 font-mono text-[12px] text-white"
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-[11px] text-[#8B93A3]">Longitude</span>
                <input
                  type="text"
                  value={lon}
                  onChange={(e) => setLon(e.target.value)}
                  className="h-9 w-full rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 font-mono text-[12px] text-white"
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-[11px] text-[#8B93A3]">Place Label</span>
                <input
                  type="text"
                  value={locationName}
                  onChange={(e) => setLocationName(e.target.value)}
                  placeholder="e.g. Rome, Italy"
                  className="h-9 w-full rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white"
                />
              </label>
            </div>

            <div className="flex items-center justify-between gap-2 pt-1">
              <button
                type="button"
                onClick={handleClearGps}
                disabled={saving}
                className="flex h-9 items-center gap-1.5 rounded-md px-3 text-[12px] text-[#9CA3AF] hover:bg-[#252932] hover:text-white"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Remove GPS
              </button>
              <button
                type="submit"
                disabled={saving}
                className="flex h-9 items-center gap-1.5 rounded-md bg-[#E5A93B] px-4 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-50"
              >
                <MapPin className="h-3.5 w-3.5" />
                Save Coordinates
              </button>
            </div>
          </form>

          {/* Copy from another photo */}
          {geotaggedMedia.length > 0 && (
            <div className="border-t border-[#242830] pt-4">
              <h3 className="mb-2 text-[12px] font-semibold text-[#8B93A3]">
                Or Copy GPS From Another Photo
              </h3>
              <div className="flex items-center gap-2">
                <select
                  aria-label="Source photo for GPS copy"
                  value={copySourceId}
                  onChange={(e) => setCopySourceId(e.target.value)}
                  className="h-9 min-w-0 flex-1 rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-[#D7DBE3]"
                >
                  <option value="">Choose a geotagged photo...</option>
                  {geotaggedMedia.slice(0, 50).map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.filename} — {m.location_name || `${m.lat?.toFixed(3)}, ${m.lon?.toFixed(3)}`}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  disabled={!copySourceId || saving}
                  onClick={handleCopyFromPhoto}
                  className="flex h-9 items-center gap-1.5 rounded-md bg-[#252932] px-3.5 text-[12px] font-medium text-white hover:bg-[#323846] disabled:opacity-40 whitespace-nowrap"
                >
                  <Copy className="h-3.5 w-3.5" />
                  Copy GPS
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
