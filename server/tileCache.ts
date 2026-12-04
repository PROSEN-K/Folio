import fs from 'node:fs';
import path from 'node:path';
import { TILE_DIR } from './db';

interface MapLabel {
  name: string;
  lat: number;
  lon: number;
  minZoom: number;
  kind: 'region' | 'city' | 'landmark';
}

const LABELS: MapLabel[] = [
  { name: 'EUROPE', lat: 50.5, lon: 14.0, minZoom: 2, kind: 'region' },
  { name: 'ASIA', lat: 44.0, lon: 92.0, minZoom: 2, kind: 'region' },
  { name: 'AFRICA', lat: 6.0, lon: 21.0, minZoom: 2, kind: 'region' },
  { name: 'NORTH AMERICA', lat: 46.0, lon: -102.0, minZoom: 2, kind: 'region' },
  { name: 'SOUTH AMERICA', lat: -16.0, lon: -59.0, minZoom: 2, kind: 'region' },
  { name: 'ITALY', lat: 43.0, lon: 12.6, minZoom: 4, kind: 'region' },
  { name: 'JAPAN', lat: 36.2, lon: 138.2, minZoom: 4, kind: 'region' },
  { name: 'ICELAND', lat: 64.9, lon: -18.5, minZoom: 4, kind: 'region' },
  { name: 'Rome', lat: 41.9028, lon: 12.4964, minZoom: 3, kind: 'city' },
  { name: 'Trastevere', lat: 41.8897, lon: 12.4694, minZoom: 11, kind: 'landmark' },
  { name: 'Campo de Fiori', lat: 41.8955, lon: 12.4728, minZoom: 12, kind: 'landmark' },
  { name: 'Florence', lat: 43.7696, lon: 11.2558, minZoom: 5, kind: 'city' },
  { name: 'Siena', lat: 43.3188, lon: 11.3308, minZoom: 6, kind: 'city' },
  { name: 'Val d Orcia', lat: 43.065, lon: 11.55, minZoom: 8, kind: 'landmark' },
  { name: 'Cortina · Dolomites', lat: 46.5405, lon: 12.1357, minZoom: 5, kind: 'city' },
  { name: 'Milan', lat: 45.4642, lon: 9.19, minZoom: 5, kind: 'city' },
  { name: 'Venice', lat: 45.4408, lon: 12.3155, minZoom: 6, kind: 'city' },
  { name: 'Kyoto', lat: 35.0116, lon: 135.7681, minZoom: 3, kind: 'city' },
  { name: 'Arashiyama', lat: 35.0156, lon: 135.6762, minZoom: 10, kind: 'landmark' },
  { name: 'Osaka', lat: 34.6937, lon: 135.5023, minZoom: 5, kind: 'city' },
  { name: 'Tokyo', lat: 35.6762, lon: 139.6503, minZoom: 3, kind: 'city' },
  { name: 'Reykjavik', lat: 64.1466, lon: -21.9426, minZoom: 3, kind: 'city' },
  { name: 'Jokulsarlon', lat: 64.0784, lon: -16.2306, minZoom: 5, kind: 'city' },
  { name: 'Diamond Beach', lat: 64.0443, lon: -16.1777, minZoom: 9, kind: 'landmark' },
  { name: 'London', lat: 51.5074, lon: -0.1278, minZoom: 3, kind: 'city' },
  { name: 'Paris', lat: 48.8566, lon: 2.3522, minZoom: 3, kind: 'city' },
  { name: 'Zurich', lat: 47.3769, lon: 8.5417, minZoom: 5, kind: 'city' },
  { name: 'New York', lat: 40.7128, lon: -74.006, minZoom: 2, kind: 'city' },
];

// Detailed coastline polygons (lon, lat) for crisp offline dark-mode cartography
const LAND_POLYS: [number, number][][] = [
  // Western & Central Europe (excluding Italian peninsula for crisp detail)
  [
    [-9.5, 37.0], [-5.5, 36.0], [-1.0, 37.6], [3.2, 42.4], [5.4, 43.3], [7.5, 43.8],
    [9.2, 44.4], [13.8, 45.6], [19.5, 40.4], [23.8, 37.9], [26.2, 40.6], [29.0, 41.2],
    [39.5, 47.2], [44.0, 56.0], [42.0, 66.5], [30.0, 69.8], [20.0, 69.5], [14.0, 67.5],
    [5.2, 61.5], [5.5, 58.9], [10.6, 59.9], [12.5, 55.6], [8.5, 55.0], [5.0, 53.2],
    [1.8, 50.9], [-4.5, 48.4], [-1.5, 43.4], [-9.2, 43.0],
  ],
  // Italian Peninsula
  [
    [7.5, 43.8], [9.2, 44.4], [10.4, 43.6], [11.2, 42.4], [12.3, 41.7], [13.7, 41.2],
    [15.6, 38.1], [16.6, 38.9], [18.4, 40.1], [16.1, 41.9], [14.2, 42.5], [12.6, 44.4],
    [13.6, 45.7], [12.1, 46.8], [9.5, 46.5], [7.0, 45.8],
  ],
  // Sicily & Sardinia
  [[12.4, 38.0], [15.6, 38.2], [15.1, 36.7], [13.5, 37.3]],
  [[8.2, 41.2], [9.8, 41.0], [9.6, 39.1], [8.4, 39.2]],
  // Great Britain & Ireland
  [[-5.5, 50.1], [1.4, 51.3], [1.7, 52.8], [-1.5, 55.5], [-3.0, 58.6], [-5.5, 57.5], [-4.8, 54.8], [-3.2, 53.3], [-5.2, 51.7]],
  [[-10.2, 51.8], [-6.1, 52.2], [-6.0, 55.2], [-8.5, 55.0], [-10.0, 53.5]],
  // Iceland (detailed coastline)
  [
    [-24.4, 65.5], [-22.4, 66.2], [-18.5, 66.1], [-15.2, 66.4], [-13.6, 65.1],
    [-14.3, 64.3], [-16.2, 64.0], [-19.1, 63.4], [-22.7, 63.8], [-22.0, 64.2], [-23.8, 64.8],
  ],
  // Japan — Honshu, Hokkaido, Kyushu, Shikoku
  [
    [130.9, 34.0], [133.2, 34.4], [135.4, 34.6], [135.8, 33.5], [137.0, 34.6],
    [139.7, 35.4], [140.8, 36.0], [141.6, 38.6], [141.3, 41.4], [140.2, 41.2],
    [139.8, 39.4], [137.2, 37.3], [135.6, 35.6], [133.0, 35.5], [131.0, 34.4],
  ],
  [[140.0, 41.8], [141.5, 42.3], [145.4, 43.4], [144.3, 44.3], [141.8, 45.4], [141.2, 43.3]],
  [[129.8, 31.2], [131.8, 31.8], [131.6, 33.7], [130.0, 33.4], [129.6, 32.5]],
  [[132.4, 33.3], [134.7, 33.8], [134.5, 34.3], [132.8, 34.1]],
  // Asia Mainland
  [
    [29.0, 41.2], [41.0, 41.5], [50.0, 40.0], [60.0, 25.0], [72.0, 20.0], [78.0, 8.2],
    [88.0, 22.0], [100.0, 13.5], [104.0, 1.5], [109.0, 12.0], [109.0, 21.5], [121.5, 24.5],
    [122.0, 31.0], [119.5, 39.5], [126.0, 35.0], [129.5, 35.2], [135.0, 44.0],
    [142.0, 54.0], [160.0, 60.0], [175.0, 66.0], [140.0, 72.0], [100.0, 73.0],
    [68.0, 70.0], [44.0, 66.5], [44.0, 56.0], [39.5, 47.2],
  ],
  // Africa
  [
    [-17.5, 14.8], [-13.2, 27.5], [-5.8, 35.8], [10.8, 37.2], [25.0, 31.6],
    [32.5, 31.2], [43.0, 12.5], [51.3, 11.8], [40.5, -10.5], [33.0, -26.0],
    [20.0, -34.8], [14.5, -22.5], [9.2, -1.0], [2.5, 6.4], [-8.0, 4.5], [-16.0, 11.5],
  ],
  // North America
  [
    [-166.0, 60.5], [-152.0, 60.0], [-136.0, 57.5], [-125.0, 49.0], [-124.2, 40.0],
    [-117.2, 32.5], [-105.0, 20.0], [-83.0, 9.0], [-87.0, 21.5], [-97.5, 25.5],
    [-89.5, 29.5], [-81.0, 25.2], [-75.5, 35.5], [-70.0, 42.0], [-60.0, 46.5],
    [-64.0, 60.0], [-82.0, 63.0], [-115.0, 69.0], [-156.0, 71.2], [-166.0, 65.5],
  ],
  // Greenland
  [[-52.0, 60.0], [-42.0, 60.5], [-20.0, 72.0], [-24.0, 81.5], [-55.0, 80.0], [-58.0, 72.0]],
  // South America
  [
    [-79.5, 9.0], [-62.0, 10.5], [-49.0, 0.0], [-35.0, -6.0], [-38.5, -15.0],
    [-48.5, -26.0], [-58.0, -38.0], [-68.0, -54.5], [-74.5, -46.0], [-71.5, -30.0],
    [-81.0, -5.0],
  ],
  // Australia
  [
    [114.0, -22.0], [129.0, -14.5], [142.5, -11.0], [153.5, -28.0], [149.5, -37.5],
    [138.5, -35.5], [128.0, -32.0], [115.2, -34.2],
  ],
];

// Stylized road/river/ridge paths for regional detail at higher zoom levels
const CORRIDORS: [number, number][][] = [
  // Italian spine: Milan -> Florence -> Siena -> Rome -> Naples
  [[9.19, 45.46], [11.25, 43.77], [11.33, 43.32], [12.49, 41.90], [14.26, 40.85]],
  // Dolomites -> Venice -> Florence
  [[12.13, 46.54], [12.31, 45.44], [11.25, 43.77]],
  // Kyoto -> Osaka -> Tokyo corridor
  [[135.50, 34.69], [135.76, 35.01], [136.90, 35.18], [139.65, 35.67]],
  // Iceland South Ring Road: Reykjavik -> Vik -> Jokulsarlon
  [[-21.94, 64.14], [-19.01, 63.42], [-16.23, 64.08], [-14.40, 64.95]],
];

function lonLatToTilePixel(lon: number, lat: number, z: number, tx: number, ty: number): [number, number] {
  const n = Math.pow(2, z);
  const worldX = ((lon + 180) / 360) * n;
  const latRad = (lat * Math.PI) / 180;
  const worldY = ((1 - Math.log(Math.tan(latRad) + 1 / Math.cos(latRad)) / Math.PI) / 2) * n;
  return [(worldX - tx) * 256, (worldY - ty) * 256];
}

function renderCartographicSvgTile(z: number, x: number, y: number): string {
  const landPaths: string[] = [];
  for (const poly of LAND_POLYS) {
    const pts = poly
      .map(([lon, lat]) => {
        const [px, py] = lonLatToTilePixel(lon, lat, z, x, y);
        return `${px.toFixed(1)},${py.toFixed(1)}`;
      })
      .join(' ');
    landPaths.push(`<polygon points="${pts}" fill="#222732" stroke="#394252" stroke-width="1.15" stroke-linejoin="round" />`);
  }

  const routePaths: string[] = [];
  if (z >= 4) {
    for (const line of CORRIDORS) {
      const pts = line
        .map(([lon, lat]) => {
          const [px, py] = lonLatToTilePixel(lon, lat, z, x, y);
          return `${px.toFixed(1)},${py.toFixed(1)}`;
        })
        .join(' ');
      routePaths.push(`<polyline points="${pts}" fill="none" stroke="#475267" stroke-width="${z >= 8 ? 1.6 : 1}" stroke-dasharray="4,3" />`);
    }
  }

  // Fine local street/topographic grid when zoomed in close (e.g. mini-map or street level)
  const localGrid: string[] = [];
  if (z >= 9) {
    for (let i = 32; i < 256; i += 32) {
      localGrid.push(
        `<line x1="${i}" y1="0" x2="${i}" y2="256" stroke="#2B3240" stroke-width="${i % 64 === 0 ? 1 : 0.5}" />`,
        `<line x1="0" y1="${i}" x2="256" y2="${i}" stroke="#2B3240" stroke-width="${i % 64 === 0 ? 1 : 0.5}" />`
      );
    }
  }

  const labelEls: string[] = [];
  for (const item of LABELS) {
    if (z < item.minZoom) continue;
    if (item.kind === 'region' && z > 6) continue;
    const [px, py] = lonLatToTilePixel(item.lon, item.lat, z, x, y);
    if (px < -60 || px > 316 || py < -20 || py > 276) continue;

    if (item.kind === 'region') {
      labelEls.push(
        `<text x="${px.toFixed(1)}" y="${py.toFixed(1)}" text-anchor="middle" fill="#59647A" font-family="Plus Jakarta Sans,sans-serif" font-size="9" font-weight="600" letter-spacing="1.8">${item.name}</text>`
      );
    } else if (item.kind === 'city') {
      labelEls.push(
        `<circle cx="${px.toFixed(1)}" cy="${py.toFixed(1)}" r="2.2" fill="#8B96AB" />`,
        `<text x="${(px + 6).toFixed(1)}" y="${(py + 3.5).toFixed(1)}" fill="#B2BAC9" font-family="Plus Jakarta Sans,sans-serif" font-size="10.5" font-weight="500">${item.name}</text>`
      );
    } else {
      labelEls.push(
        `<circle cx="${px.toFixed(1)}" cy="${py.toFixed(1)}" r="1.8" fill="#E5A93B" opacity="0.7" />`,
        `<text x="${(px + 5).toFixed(1)}" y="${(py + 3).toFixed(1)}" fill="#9BA4B5" font-family="Plus Jakarta Sans,sans-serif" font-size="9.5">${item.name}</text>`
      );
    }
  }

  return `<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
  <rect width="256" height="256" fill="#13171F" />
  <g opacity="0.35">
    <line x1="0" y1="0" x2="256" y2="0" stroke="#1F2531" stroke-width="0.7" />
    <line x1="0" y1="0" x2="0" y2="256" stroke="#1F2531" stroke-width="0.7" />
    <line x1="128" y1="0" x2="128" y2="256" stroke="#1A202B" stroke-width="0.5" stroke-dasharray="2,4" />
    <line x1="0" y1="128" x2="256" y2="128" stroke="#1A202B" stroke-width="0.5" stroke-dasharray="2,4" />
  </g>
  <g>${landPaths.join('')}</g>
  <g>${localGrid.join('')}</g>
  <g>${routePaths.join('')}</g>
  <g>${labelEls.join('')}</g>
</svg>`;
}

export async function getCachedTile(
  z: number,
  x: number,
  y: number
): Promise<{ contentType: string; data: Buffer; cacheState: 'HIT' | 'GENERATED-CACHED' }> {
  const safeZ = Math.max(0, Math.min(18, Math.floor(z)));
  const maxCoord = Math.pow(2, safeZ);
  const safeX = ((Math.floor(x) % maxCoord) + maxCoord) % maxCoord;
  const safeY = Math.max(0, Math.min(maxCoord - 1, Math.floor(y)));

  const tileDir = path.join(TILE_DIR, String(safeZ), String(safeX));
  const svgPath = path.join(tileDir, `${safeY}.svg`);

  if (fs.existsSync(svgPath)) {
    return {
      contentType: 'image/svg+xml',
      data: fs.readFileSync(svgPath),
      cacheState: 'HIT',
    };
  }

  const svg = renderCartographicSvgTile(safeZ, safeX, safeY);
  const buf = Buffer.from(svg, 'utf-8');
  fs.mkdirSync(tileDir, { recursive: true });
  fs.writeFileSync(svgPath, buf);

  return {
    contentType: 'image/svg+xml',
    data: buf,
    cacheState: 'GENERATED-CACHED',
  };
}

export function countCachedTiles(): number {
  if (!fs.existsSync(TILE_DIR)) return 0;
  let count = 0;
  const walk = (dir: string) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (entry.name.endsWith('.svg') || entry.name.endsWith('.png')) count++;
    }
  };
  walk(TILE_DIR);
  return count;
}
