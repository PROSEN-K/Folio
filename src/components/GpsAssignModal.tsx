import React, { useEffect, useRef, useState } from 'react';
import L from 'leaflet';
import { ClipboardPaste, Copy, MapPin, Search, Trash2, X } from 'lucide-react';
import {
  assignMediaGps,
  geocodeReverse,
  geocodeSearch,
  getTileUrlTemplate,
  type GeoHit,
} from '../api';
import type { MediaItem } from '../types';

interface GpsAssignModalProps {
  mediaIds: number[];
  geotaggedMedia: MediaItem[];
  copiedGpsSource?: MediaItem | null;
  onClose: () => void;
  onSaved: () => Promise<void>;
}

const inputClass =
  'h-9 w-full rounded-md border border-[#2A2F3A] bg-[#111214] px-2.5 text-[12px] text-white placeholder:text-[#5B6272]';

export const GpsAssignModal: React.FC<GpsAssignModalProps> = ({
  mediaIds,
  geotaggedMedia,
  copiedGpsSource,
  onClose,
  onSaved,
}) => {
  const mapElRef = useRef<HTMLDivElement | null>(null);
  const mapRef = useRef<L.Map | null>(null);
  const markerRef = useRef<L.CircleMarker | null>(null);
  const labelIsAutoRef = useRef(true);

  const [lat, setLat] = useState<string>('41.9028');
  const [lon, setLon] = useState<string>('12.4964');
  const [locationName, setLocationName] = useState<string>('');
  const [address, setAddress] = useState('');
  const [hits, setHits] = useState<GeoHit[]>([]);
  const [searching, setSearching] = useState(false);
  const [searchNote, setSearchNote] = useState<string | null>(null);
  const [copySourceId, setCopySourceId] = useState<string>('');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const placePin = (la: number, lo: number, zoom?: number) => {
    setLat(la.toFixed(5));
    setLon(lo.toFixed(5));
    markerRef.current?.setLatLng([la, lo]);
    const map = mapRef.current;
    if (map) {
      if (zoom) map.setView([la, lo], zoom);
      else map.panTo([la, lo]);
    }
  };

  useEffect(() => {
    const el = mapElRef.current;
    if (!el || mapRef.current) return;

    const map = L.map(el, { center: [41.9028, 12.4964], zoom: 4 });
    L.tileLayer(getTileUrlTemplate(), {
      maxZoom: 18,
      attribution:
        '© <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">OpenStreetMap</a> contributors',
    }).addTo(map);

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
      // Fill the place label from the clicked spot unless the user typed their own.
      if (labelIsAutoRef.current) {
        geocodeReverse(e.latlng.lat, e.latlng.lng)
          .then((name) => {
            if (name && labelIsAutoRef.current) setLocationName(name);
          })
          .catch(() => undefined);
      }
    });

    mapRef.current = map;
    // The dialog is laid out after mount; make Leaflet measure the final size.
    const raf = requestAnimationFrame(() => map.invalidateSize());
    const ro = new ResizeObserver(() => map.invalidateSize());
    ro.observe(el);
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      map.remove();
      mapRef.current = null;
      markerRef.current = null;
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  // Typing coordinates moves the pin.
  useEffect(() => {
    const la = Number(lat);
    const lo = Number(lon);
    if (lat.trim() && lon.trim() && Number.isFinite(la) && Number.isFinite(lo) && Math.abs(la) <= 90 && Math.abs(lo) <= 180) {
      markerRef.current?.setLatLng([la, lo]);
    }
  }, [lat, lon]);

  const pickHit = (hit: GeoHit) => {
    placePin(hit.lat, hit.lon, 15);
    labelIsAutoRef.current = true;
    setLocationName(hit.display_name.split(',').slice(0, 3).join(',').trim());
    setHits([]);
    setSearchNote(null);
  };

  const runSearch = async () => {
    const q = address.trim();
    if (!q) return;
    setSearching(true);
    setSearchNote(null);
    setHits([]);
    try {
      const found = await geocodeSearch(q);
      setHits(found);
      if (found.length === 0) setSearchNote('No match found. Try adding the city or country.');
      else if (found.length === 1) pickHit(found[0]);
    } catch (err: any) {
      setSearchNote(String(err?.message ?? err));
    } finally {
      setSearching(false);
    }
  };

  const usePasted = () => {
    if (!copiedGpsSource || copiedGpsSource.lat === null || copiedGpsSource.lon === null) return;
    placePin(copiedGpsSource.lat, copiedGpsSource.lon, 14);
    if (copiedGpsSource.location_name) {
      labelIsAutoRef.current = false;
      setLocationName(copiedGpsSource.location_name);
    }
  };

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
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-3"
    >
      <div className="flex h-[92vh] w-full max-w-6xl flex-col overflow-hidden rounded-lg border border-[#2A2F3A] bg-[#16181C] shadow-2xl">
        <div className="flex shrink-0 items-center justify-between border-b border-[#242830] px-5 py-3">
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

        <div className="flex min-h-0 flex-1 flex-col gap-3 p-4">
          {error && (
            <div className="rounded-md border border-[#7F1D1D] bg-[#450A0A]/60 px-3 py-2 text-[12px] text-[#FCA5A5]">
              {error}
            </div>
          )}

          {/* Address search */}
          <div className="relative shrink-0">
            <div className="flex items-center gap-2">
              <input
                type="text"
                aria-label="Search an address or place"
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    runSearch();
                  }
                }}
                placeholder="Type an address or place (e.g. Colosseo, Rome) and press Enter"
                className={inputClass}
              />
              <button
                type="button"
                onClick={runSearch}
                disabled={searching || !address.trim()}
                className="flex h-9 items-center gap-1.5 whitespace-nowrap rounded-md bg-[#252932] px-3.5 text-[12px] font-medium text-white hover:bg-[#323846] disabled:opacity-40"
              >
                <Search className="h-3.5 w-3.5" />
                {searching ? 'Searching…' : 'Find'}
              </button>
            </div>
            {searchNote && <p className="mt-1 text-[11px] text-[#E5A93B]">{searchNote}</p>}
            {hits.length > 1 && (
              <ul className="absolute left-0 right-0 top-10 z-10 max-h-56 overflow-auto rounded-md border border-[#2A2F3A] bg-[#111214] shadow-xl">
                {hits.map((h, i) => (
                  <li key={`${h.lat},${h.lon},${i}`}>
                    <button
                      type="button"
                      onClick={() => pickHit(h)}
                      className="block w-full px-3 py-2 text-left text-[12px] text-[#D7DBE3] hover:bg-[#252932]"
                    >
                      {h.display_name}
                    </button>
                  </li>
                ))}
              </ul>
            )}
            <p className="mt-1 text-[10px] text-[#5B6272]">
              Address lookup uses OpenStreetMap Nominatim; only the text you submit is sent.
            </p>
          </div>

          {/* Large interactive map */}
          <div className="relative min-h-[280px] flex-1 overflow-hidden rounded-md border border-[#2A2F3A]">
            <div ref={mapElRef} className="absolute inset-0 cursor-crosshair" />
          </div>

          <form onSubmit={handleSavePoint} className="shrink-0 space-y-3">
            <div className="grid grid-cols-[1fr_1fr_2fr] gap-2.5">
              <label className="block">
                <span className="mb-1 block text-[11px] text-[#8B93A3]">Latitude</span>
                <input
                  type="text"
                  value={lat}
                  onChange={(e) => setLat(e.target.value)}
                  className={`${inputClass} font-mono`}
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-[11px] text-[#8B93A3]">Longitude</span>
                <input
                  type="text"
                  value={lon}
                  onChange={(e) => setLon(e.target.value)}
                  className={`${inputClass} font-mono`}
                />
              </label>
              <label className="block">
                <span className="mb-1 block text-[11px] text-[#8B93A3]">Place label</span>
                <input
                  type="text"
                  value={locationName}
                  onChange={(e) => {
                    labelIsAutoRef.current = e.target.value.trim() === '';
                    setLocationName(e.target.value);
                  }}
                  placeholder="Filled automatically from the pin or address"
                  className={inputClass}
                />
              </label>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={handleClearGps}
                  disabled={saving}
                  className="flex h-9 items-center gap-1.5 rounded-md px-3 text-[12px] text-[#9CA3AF] hover:bg-[#252932] hover:text-white"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  Remove GPS
                </button>
                {copiedGpsSource && copiedGpsSource.lat !== null && (
                  <button
                    type="button"
                    onClick={usePasted}
                    className="flex h-9 items-center gap-1.5 rounded-md border border-[#4ADE80]/50 bg-[#4ADE80]/10 px-3 text-[12px] font-medium text-[#4ADE80] hover:bg-[#4ADE80]/20"
                  >
                    <ClipboardPaste className="h-3.5 w-3.5" />
                    Paste copied GPS
                  </button>
                )}
                {geotaggedMedia.length > 0 && (
                  <div className="flex items-center gap-1.5">
                    <select
                      aria-label="Use GPS of another photo"
                      value={copySourceId}
                      onChange={(e) => setCopySourceId(e.target.value)}
                      className="h-9 w-56 rounded-md border border-[#2A2F3A] bg-[#111214] px-2 text-[12px] text-[#D7DBE3]"
                    >
                      <option value="">Use GPS of another photo…</option>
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
                      className="flex h-9 items-center gap-1.5 whitespace-nowrap rounded-md bg-[#252932] px-3 text-[12px] font-medium text-white hover:bg-[#323846] disabled:opacity-40"
                    >
                      <Copy className="h-3.5 w-3.5" />
                      Apply
                    </button>
                  </div>
                )}
              </div>
              <button
                type="submit"
                disabled={saving}
                className="flex h-9 items-center gap-1.5 rounded-md bg-[#E5A93B] px-4 text-[12px] font-semibold text-[#111214] hover:bg-[#F0B84C] disabled:opacity-50"
              >
                <MapPin className="h-3.5 w-3.5" />
                Save coordinates
              </button>
            </div>
          </form>
        </div>
      </div>
    </div>
  );
};
