import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import type Database from 'better-sqlite3';
import exifr from 'exifr';
import { generateThumbnail } from './seedLibrary';
import type { RescanResult } from '../src/types';

const SUPPORTED_EXTS: Record<string, { format: 'JPG' | 'HEIC' | 'MP4'; mediaType: 'photo' | 'video' }> = {
  '.jpg': { format: 'JPG', mediaType: 'photo' },
  '.jpeg': { format: 'JPG', mediaType: 'photo' },
  '.heic': { format: 'HEIC', mediaType: 'photo' },
  '.mp4': { format: 'MP4', mediaType: 'video' },
};

function computeFileHash(filePath: string): string {
  const hash = crypto.createHash('sha256');
  const buf = fs.readFileSync(filePath);
  hash.update(buf);
  return hash.digest('hex');
}

function ensureFolderPath(db: Database.Database, rootId: number, relDir: string): number {
  const normalized = relDir === '.' ? '' : relDir.replace(/\\/g, '/');
  const select = db.prepare(`SELECT id FROM folders WHERE root_id = ? AND rel_path = ?`);
  const insert = db.prepare(
    `INSERT INTO folders (root_id, rel_path, name, parent_id) VALUES (?, ?, ?, ?)`
  );

  let rootRow = select.get(rootId, '') as { id: number } | undefined;
  if (!rootRow) {
    const wr = db.prepare(`SELECT label FROM watched_roots WHERE id = ?`).get(rootId) as {
      label: string;
    };
    const res = insert.run(rootId, '', wr.label, null);
    rootRow = { id: Number(res.lastInsertRowid) };
  }

  if (!normalized) return rootRow.id;

  const parts = normalized.split('/').filter(Boolean);
  let parentId = rootRow.id;
  let running = '';
  for (const part of parts) {
    running = running ? `${running}/${part}` : part;
    const found = select.get(rootId, running) as { id: number } | undefined;
    if (found) {
      parentId = found.id;
    } else {
      const res = insert.run(rootId, running, part, parentId);
      parentId = Number(res.lastInsertRowid);
    }
  }
  return parentId;
}

function walkFiles(dir: string, rootDir: string, out: { fullPath: string; relPath: string }[] = []) {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith('.')) continue;
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkFiles(fullPath, rootDir, out);
    } else {
      const ext = path.extname(entry.name).toLowerCase();
      if (SUPPORTED_EXTS[ext]) {
        const relPath = path.relative(rootDir, fullPath).replace(/\\/g, '/');
        out.push({ fullPath, relPath });
      }
    }
  }
  return out;
}

export async function rescanWatchedRoots(
  db: Database.Database,
  targetRootId?: number
): Promise<RescanResult> {
  const t0 = Date.now();
  const startedAt = new Date().toISOString();

  const roots = (
    targetRootId
      ? db.prepare(`SELECT id, path, label FROM watched_roots WHERE id = ?`).all(targetRootId)
      : db.prepare(`SELECT id, path, label FROM watched_roots`).all()
  ) as { id: number; path: string; label: string }[];

  let added = 0;
  let moved = 0;
  let deleted = 0;
  let unchanged = 0;

  for (const root of roots) {
    const existingRows = db
      .prepare(
        `SELECT m.id, m.content_hash, m.rel_path, m.mtime_ms, m.file_size, m.source_file
         FROM media m
         JOIN folders f ON m.folder_id = f.id
         WHERE f.root_id = ? AND m.is_benchmark = 0`
      )
      .all(root.id) as {
      id: number;
      content_hash: string;
      rel_path: string;
      mtime_ms: number;
      file_size: number;
      source_file: string;
    }[];

    const byRelPath = new Map(existingRows.map((r) => [r.rel_path, r]));
    const byHash = new Map(existingRows.map((r) => [r.content_hash, r]));
    const seenIds = new Set<number>();

    const diskFiles = walkFiles(root.path, root.path);

    for (const file of diskFiles) {
      const stat = fs.statSync(file.fullPath);
      const mtimeMs = Math.floor(stat.mtimeMs);
      const existingAtPath = byRelPath.get(file.relPath);

      // Fast incremental path: unchanged path + mtime + size -> skip hashing!
      if (
        existingAtPath &&
        existingAtPath.mtime_ms === mtimeMs &&
        existingAtPath.file_size === stat.size
      ) {
        seenIds.add(existingAtPath.id);
        unchanged++;
        continue;
      }

      const contentHash = computeFileHash(file.fullPath);
      const relDir = path.dirname(file.relPath);
      const filename = path.basename(file.relPath);
      const folderId = ensureFolderPath(db, root.id, relDir);

      // Match by content hash -> preserve all tags, ratings, GPS, and faces on moves/renames!
      const existingByHash = byHash.get(contentHash);
      if (existingByHash) {
        db.prepare(
          `UPDATE media
           SET folder_id = ?, rel_path = ?, filename = ?, source_file = ?, mtime_ms = ?, file_size = ?, is_missing = 0, updated_at = datetime('now')
           WHERE id = ?`
        ).run(folderId, file.relPath, filename, file.fullPath, mtimeMs, stat.size, existingByHash.id);
        seenIds.add(existingByHash.id);
        moved++;
        continue;
      }

      // Brand new file: extract EXIF/XMP metadata read-only and cache thumbnail
      const ext = path.extname(filename).toLowerCase();
      const spec = SUPPORTED_EXTS[ext];
      let takenAt = new Date(stat.mtimeMs).toISOString().slice(0, 19);
      let cameraMake: string | null = null;
      let cameraModel: string | null = null;
      let lensModel: string | null = null;
      let focalLength: string | null = null;
      let aperture: string | null = null;
      let shutterSpeed: string | null = null;
      let iso: number | null = null;
      let lat: number | null = null;
      let lon: number | null = null;
      let orientation = 1;
      let width = 1200;
      let height = 900;

      if (spec.mediaType === 'photo') {
        try {
          const parsed = await exifr.parse(file.fullPath, {
            tiff: true,
            exif: true,
            gps: true,
            iptc: true,
            xmp: true,
          });
          if (parsed) {
            if (parsed.DateTimeOriginal instanceof Date) {
              takenAt = parsed.DateTimeOriginal.toISOString().slice(0, 19);
            }
            cameraMake = parsed.Make ?? null;
            cameraModel = parsed.Model ?? null;
            lensModel = parsed.LensModel ?? null;
            if (parsed.FocalLength) focalLength = `${Math.round(parsed.FocalLength)}mm`;
            if (parsed.FNumber) aperture = `f/${parsed.FNumber}`;
            if (parsed.ExposureTime) {
              shutterSpeed =
                parsed.ExposureTime < 1
                  ? `1/${Math.round(1 / parsed.ExposureTime)}s`
                  : `${parsed.ExposureTime}s`;
            }
            if (parsed.ISO) iso = Number(parsed.ISO);
            if (typeof parsed.latitude === 'number' && typeof parsed.longitude === 'number') {
              lat = parsed.latitude;
              lon = parsed.longitude;
            }
            if (parsed.Orientation) orientation = Number(parsed.Orientation) || 1;
            if (parsed.ExifImageWidth) width = Number(parsed.ExifImageWidth);
            if (parsed.ExifImageHeight) height = Number(parsed.ExifImageHeight);
          }
        } catch {
          // Non-fatal: continue with file metadata defaults
        }
      }

      const thumbFile = generateThumbnail(file.fullPath, contentHash, spec.mediaType === 'video');

      db.prepare(
        `INSERT INTO media (
           content_hash, folder_id, rel_path, filename, format, media_type,
           file_size, mtime_ms, width, height, duration_sec, orientation,
           taken_at, camera_make, camera_model, lens_model, focal_length,
           aperture, shutter_speed, iso, lat, lon, rating, thumb_file, source_file, is_benchmark
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, 0)`
      ).run(
        contentHash,
        folderId,
        file.relPath,
        filename,
        spec.format,
        spec.mediaType,
        stat.size,
        mtimeMs,
        width,
        height,
        spec.mediaType === 'video' ? 4.0 : null,
        orientation,
        takenAt,
        cameraMake,
        cameraModel,
        lensModel,
        focalLength,
        aperture,
        shutterSpeed,
        iso,
        lat,
        lon,
        thumbFile,
        file.fullPath
      );
      added++;
    }

    // Detect deleted files
    for (const row of existingRows) {
      if (!seenIds.has(row.id)) {
        db.prepare(`DELETE FROM media WHERE id = ?`).run(row.id);
        deleted++;
      }
    }

    const finishedAt = new Date().toISOString();
    db.prepare(`UPDATE watched_roots SET last_scanned_at = ? WHERE id = ?`).run(finishedAt, root.id);
    db.prepare(
      `INSERT INTO rescan_log (root_id, started_at, finished_at, added_count, moved_count, deleted_count, unchanged_count)
       VALUES (?, ?, ?, ?, ?, ?, ?)`
    ).run(root.id, startedAt, finishedAt, added, moved, deleted, unchanged);
  }

  return {
    added,
    moved,
    deleted,
    unchanged,
    durationMs: Date.now() - t0,
    scannedAt: new Date().toISOString(),
  };
}

export function toggleBenchmark50k(db: Database.Database, enable: boolean): { totalMedia: number; durationMs: number } {
  const t0 = Date.now();
  if (!enable) {
    db.prepare(`DELETE FROM media WHERE is_benchmark = 1`).run();
    const total = (db.prepare(`SELECT COUNT(*) as c FROM media`).get() as { c: number }).c;
    return { totalMedia: total, durationMs: Date.now() - t0 };
  }

  const existingBench = (
    db.prepare(`SELECT COUNT(*) as c FROM media WHERE is_benchmark = 1`).get() as { c: number }
  ).c;
  if (existingBench > 0) {
    const total = (db.prepare(`SELECT COUNT(*) as c FROM media`).get() as { c: number }).c;
    return { totalMedia: total, durationMs: Date.now() - t0 };
  }

  // Clone metadata pointers across existing cached thumbnails to reach 50,000 SQLite rows in <350ms
  const templates = db
    .prepare(
      `SELECT folder_id, format, media_type, file_size, width, height, duration_sec,
              camera_make, camera_model, lens_model, focal_length, aperture, shutter_speed,
              iso, lat, lon, location_name, rating, thumb_file, source_file, rel_path
       FROM media WHERE is_benchmark = 0`
    )
    .all() as Record<string, any>[];

  if (templates.length === 0) {
    return { totalMedia: 0, durationMs: Date.now() - t0 };
  }

  const targetAdd = Math.max(0, 50000 - templates.length);
  const insert = db.prepare(`
    INSERT INTO media (
      content_hash, folder_id, rel_path, filename, format, media_type,
      file_size, mtime_ms, width, height, duration_sec, orientation,
      taken_at, camera_make, camera_model, lens_model, focal_length,
      aperture, shutter_speed, iso, lat, lon, location_name, rating,
      thumb_file, source_file, is_benchmark
    ) VALUES (
      ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1
    )
  `);

  const baseDate = new Date('2024-01-01T08:00:00Z').getTime();
  const tx = db.transaction(() => {
    for (let i = 0; i < targetAdd; i++) {
      const tpl = templates[i % templates.length];
      const ext = tpl.format === 'MP4' ? 'mp4' : tpl.format === 'HEIC' ? 'heic' : 'jpg';
      const num = String(i + 1001).padStart(5, '0');
      const filename = `ARC_${num}.${ext}`;
      const takenDate = new Date(baseDate - i * 4200000).toISOString().slice(0, 19);
      const jitterLat = tpl.lat !== null ? tpl.lat + (((i % 19) - 9) * 0.004) : null;
      const jitterLon = tpl.lon !== null ? tpl.lon + (((i % 23) - 11) * 0.004) : null;
      const rating = (i * 7) % 6;

      insert.run(
        `bench_sha256_${num}_${tpl.folder_id}`,
        tpl.folder_id,
        `Archive/${filename}`,
        filename,
        tpl.format,
        tpl.media_type,
        tpl.file_size,
        baseDate,
        tpl.width,
        tpl.height,
        tpl.duration_sec,
        takenDate,
        tpl.camera_make,
        tpl.camera_model,
        tpl.lens_model,
        tpl.focal_length,
        tpl.aperture,
        tpl.shutter_speed,
        tpl.iso,
        jitterLat,
        jitterLon,
        tpl.location_name,
        rating,
        tpl.thumb_file,
        tpl.source_file
      );
    }
  });
  tx();

  const total = (db.prepare(`SELECT COUNT(*) as c FROM media`).get() as { c: number }).c;
  return { totalMedia: total, durationMs: Date.now() - t0 };
}
