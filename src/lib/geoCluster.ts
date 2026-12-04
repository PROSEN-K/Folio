import type { GeoCluster } from '../types';

export interface GeoPointInput {
  id: number;
  lat: number;
  lon: number;
  thumb_url: string;
  location_name: string | null;
}

/**
 * Fast O(N) zoom-adaptive spatial grid clustering for up to 50,000 geotagged media points.
 */
export function clusterGeoPoints(points: GeoPointInput[], zoom: number): GeoCluster[] {
  if (points.length === 0) return [];
  const safeZoom = Math.max(1, Math.min(18, zoom));
  // Grid cell size in degrees shrinks exponentially with zoom
  const cellDeg = safeZoom >= 14 ? 0.002 : 120 / Math.pow(2, safeZoom);

  const buckets = new Map<
    string,
    {
      sumLat: number;
      sumLon: number;
      mediaIds: number[];
      coverThumbUrl: string;
      label: string;
    }
  >();

  for (const pt of points) {
    if (!Number.isFinite(pt.lat) || !Number.isFinite(pt.lon)) continue;
    const gx = Math.floor((pt.lon + 180) / cellDeg);
    const gy = Math.floor((pt.lat + 90) / cellDeg);
    const key = `${gx}:${gy}`;

    const existing = buckets.get(key);
    if (existing) {
      existing.sumLat += pt.lat;
      existing.sumLon += pt.lon;
      existing.mediaIds.push(pt.id);
      if (!existing.label && pt.location_name) existing.label = pt.location_name;
    } else {
      buckets.set(key, {
        sumLat: pt.lat,
        sumLon: pt.lon,
        mediaIds: [pt.id],
        coverThumbUrl: pt.thumb_url,
        label: pt.location_name || `${pt.lat.toFixed(2)}°, ${pt.lon.toFixed(2)}°`,
      });
    }
  }

  const clusters: GeoCluster[] = [];
  for (const [key, b] of buckets.entries()) {
    const count = b.mediaIds.length;
    clusters.push({
      id: key,
      lat: b.sumLat / count,
      lon: b.sumLon / count,
      count,
      mediaIds: b.mediaIds,
      coverThumbUrl: b.coverThumbUrl,
      label: b.label,
    });
  }

  return clusters.sort((a, b) => b.count - a.count);
}
