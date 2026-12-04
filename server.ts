import express from 'express';
import fs from 'node:fs';
import path from 'node:path';
import { createServer as createViteServer } from 'vite';
import {
  DB_PATH,
  SAMPLE_LIBRARY_DIR,
  SCHEMA_SQL,
  THUMB_DIR,
  getDb,
  getDescendantFolderIds,
  getDescendantTagIds,
  rebuildTagFullPaths,
} from './server/db';
import { rescanWatchedRoots, toggleBenchmark50k } from './server/indexer';
import { seedInitialLibraryIfNeeded } from './server/seedLibrary';
import { countCachedTiles, getCachedTile } from './server/tileCache';
import { computeCentroid, matchFaceToPeople } from './src/lib/faceMath';
import type { FolderNode, MediaItem, PersonItem, TagNode } from './src/types';

const PORT = 3000;

function hydrateMediaRows(db: ReturnType<typeof getDb>, rows: any[]): MediaItem[] {
  if (rows.length === 0) return [];
  const ids = rows.map((r) => r.id);
  const placeholders = ids.map(() => '?').join(',');

  const tagRows = db
    .prepare(
      `SELECT mt.media_id, t.id, t.name, t.full_path
       FROM media_tags mt
       JOIN tags t ON mt.tag_id = t.id
       WHERE mt.media_id IN (${placeholders})
       ORDER BY t.full_path ASC`
    )
    .all(...ids) as { media_id: number; id: number; name: string; full_path: string }[];

  const faceRows = db
    .prepare(
      `SELECT fr.id, fr.media_id, fr.person_id, p.name as person_name,
              fr.suggested_person_id, sp.name as suggested_person_name,
              fr.status, fr.confidence, fr.x, fr.y, fr.w, fr.h, fr.source
       FROM face_regions fr
       LEFT JOIN people p ON fr.person_id = p.id
       LEFT JOIN people sp ON fr.suggested_person_id = sp.id
       WHERE fr.media_id IN (${placeholders})`
    )
    .all(...ids) as any[];

  const tagsByMedia = new Map<number, { id: number; name: string; full_path: string }[]>();
  for (const t of tagRows) {
    const arr = tagsByMedia.get(t.media_id) ?? [];
    arr.push({ id: t.id, name: t.name, full_path: t.full_path });
    tagsByMedia.set(t.media_id, arr);
  }

  const facesByMedia = new Map<number, any[]>();
  for (const f of faceRows) {
    const arr = facesByMedia.get(f.media_id) ?? [];
    arr.push(f);
    facesByMedia.set(f.media_id, arr);
  }

  return rows.map((r) => ({
    id: r.id,
    content_hash: r.content_hash,
    folder_id: r.folder_id,
    folder_path: r.folder_rel_path || r.root_label,
    root_label: r.root_label,
    rel_path: r.rel_path,
    filename: r.filename,
    format: r.format,
    media_type: r.media_type,
    file_size: r.file_size,
    width: r.width,
    height: r.height,
    duration_sec: r.duration_sec,
    orientation: r.orientation,
    taken_at: r.taken_at,
    camera_make: r.camera_make,
    camera_model: r.camera_model,
    lens_model: r.lens_model,
    focal_length: r.focal_length,
    aperture: r.aperture,
    shutter_speed: r.shutter_speed,
    iso: r.iso,
    lat: r.lat,
    lon: r.lon,
    location_name: r.location_name,
    rating: r.rating,
    thumb_url: `/api/thumbs/${encodeURIComponent(r.thumb_file)}`,
    media_url: `/api/files/${r.id}`,
    tags: tagsByMedia.get(r.id) ?? [],
    faces: facesByMedia.get(r.id) ?? [],
  }));
}

function buildFolderTree(db: ReturnType<typeof getDb>): FolderNode[] {
  const rows = db
    .prepare(
      `SELECT f.id, f.root_id, f.rel_path, f.name, f.parent_id,
              (SELECT COUNT(*) FROM media m WHERE m.folder_id = f.id) as direct_count
       FROM folders f
       ORDER BY f.root_id ASC, f.rel_path ASC`
    )
    .all() as (FolderNode & { direct_count: number })[];

  const map = new Map<number, FolderNode>();
  const roots: FolderNode[] = [];

  for (const r of rows) {
    map.set(r.id, {
      id: r.id,
      root_id: r.root_id,
      rel_path: r.rel_path,
      name: r.name,
      parent_id: r.parent_id,
      media_count: r.direct_count,
      children: [],
    });
  }

  for (const node of map.values()) {
    if (node.parent_id && map.has(node.parent_id)) {
      map.get(node.parent_id)!.children!.push(node);
    } else {
      roots.push(node);
    }
  }

  // Roll up recursive media counts
  const rollUp = (node: FolderNode): number => {
    let total = node.media_count;
    for (const child of node.children ?? []) {
      total += rollUp(child);
    }
    node.media_count = total;
    return total;
  };
  roots.forEach(rollUp);

  return roots;
}

function buildTagTree(db: ReturnType<typeof getDb>): TagNode[] {
  const rows = db
    .prepare(
      `SELECT t.id, t.name, t.parent_id, t.full_path,
              (SELECT COUNT(DISTINCT mt.media_id) FROM media_tags mt WHERE mt.tag_id = t.id) as direct_count
       FROM tags t
       ORDER BY t.full_path ASC`
    )
    .all() as (TagNode & { direct_count: number })[];

  const map = new Map<number, TagNode>();
  const roots: TagNode[] = [];

  for (const r of rows) {
    map.set(r.id, {
      id: r.id,
      name: r.name,
      parent_id: r.parent_id,
      full_path: r.full_path,
      media_count: r.direct_count,
      children: [],
    });
  }

  for (const node of map.values()) {
    if (node.parent_id && map.has(node.parent_id)) {
      map.get(node.parent_id)!.children!.push(node);
    } else {
      roots.push(node);
    }
  }

  // Compute unique media count across tag subtree
  const computeSubtreeCount = (node: TagNode) => {
    const ids = getDescendantTagIds(db, node.id);
    const placeholders = ids.map(() => '?').join(',');
    const countRow = db
      .prepare(`SELECT COUNT(DISTINCT media_id) as c FROM media_tags WHERE tag_id IN (${placeholders})`)
      .get(...ids) as { c: number };
    node.media_count = countRow.c;
    for (const child of node.children ?? []) computeSubtreeCount(child);
  };
  roots.forEach(computeSubtreeCount);

  return roots;
}

function buildPeopleList(db: ReturnType<typeof getDb>): PersonItem[] {
  const rows = db
    .prepare(
      `SELECT p.id, p.name, p.cover_face_id,
              (SELECT COUNT(DISTINCT fr.media_id) FROM face_regions fr WHERE fr.person_id = p.id AND fr.status = 'confirmed') as media_count
       FROM people p
       ORDER BY media_count DESC, p.name ASC`
    )
    .all() as any[];

  return rows.map((p) => {
    const face = db
      .prepare(
        `SELECT fr.id, fr.media_id, fr.x, fr.y, fr.w, fr.h, m.thumb_file
         FROM face_regions fr
         JOIN media m ON fr.media_id = m.id
         WHERE fr.person_id = ? AND fr.status = 'confirmed'
         ORDER BY CASE WHEN fr.id = ? THEN 0 ELSE 1 END, fr.id ASC
         LIMIT 1`
      )
      .get(p.id, p.cover_face_id ?? -1) as any;

    return {
      id: p.id,
      name: p.name,
      cover_face_id: face?.id ?? null,
      cover_media_id: face?.media_id ?? null,
      cover_thumb_url: face ? `/api/thumbs/${encodeURIComponent(face.thumb_file)}` : null,
      cover_box: face ? { x: face.x, y: face.y, w: face.w, h: face.h } : null,
      media_count: p.media_count,
    };
  });
}

function recalcPersonCentroid(db: ReturnType<typeof getDb>, personId: number) {
  const rows = db
    .prepare(
      `SELECT embedding_json FROM face_regions WHERE person_id = ? AND status = 'confirmed' AND embedding_json IS NOT NULL`
    )
    .all(personId) as { embedding_json: string }[];
  const vectors = rows
    .map((r) => {
      try {
        return JSON.parse(r.embedding_json) as number[];
      } catch {
        return null;
      }
    })
    .filter((v): v is number[] => Array.isArray(v) && v.length > 0);
  if (vectors.length > 0) {
    const centroid = computeCentroid(vectors);
    db.prepare(`UPDATE people SET embedding_json = ? WHERE id = ?`).run(
      JSON.stringify(centroid),
      personId
    );
  }
}

async function startServer() {
  const db = getDb();
  seedInitialLibraryIfNeeded(db);

  const app = express();
  app.use(express.json({ limit: '4mb' }));

  // 1. Bootstrap (stats, roots, folder tree, tag tree, people, schema)
  app.get('/api/bootstrap', (_req, res) => {
    const roots = db
      .prepare(
        `SELECT wr.id, wr.path, wr.label, wr.created_at, wr.last_scanned_at,
                (SELECT COUNT(*) FROM media m JOIN folders f ON m.folder_id = f.id WHERE f.root_id = wr.id) as media_count
         FROM watched_roots wr
         ORDER BY wr.id ASC`
      )
      .all();

    const statsRow = db
      .prepare(
        `SELECT
           COUNT(*) as totalMedia,
           SUM(CASE WHEN media_type = 'photo' THEN 1 ELSE 0 END) as photosCount,
           SUM(CASE WHEN media_type = 'video' THEN 1 ELSE 0 END) as videosCount,
           SUM(CASE WHEN lat IS NOT NULL AND lon IS NOT NULL THEN 1 ELSE 0 END) as hasGpsCount,
           SUM(CASE WHEN lat IS NULL OR lon IS NULL THEN 1 ELSE 0 END) as noGpsCount,
           SUM(CASE WHEN is_benchmark = 1 THEN 1 ELSE 0 END) as benchmarkCount
         FROM media`
      )
      .get() as any;

    const pendingFacesCount = (
      db
        .prepare(`SELECT COUNT(*) as c FROM face_regions WHERE status IN ('suggested', 'unassigned')`)
        .get() as { c: number }
    ).c;

    const people = buildPeopleList(db);
    const tagsCount = (db.prepare(`SELECT COUNT(*) as c FROM tags`).get() as { c: number }).c;
    const dbSizeKb = fs.existsSync(DB_PATH) ? Math.round(fs.statSync(DB_PATH).size / 1024) : 0;

    const recentScans = db
      .prepare(
        `SELECT rl.*, wr.label as root_label
         FROM rescan_log rl
         LEFT JOIN watched_roots wr ON rl.root_id = wr.id
         ORDER BY rl.id DESC LIMIT 6`
      )
      .all();

    res.json({
      roots,
      folders: buildFolderTree(db),
      tags: buildTagTree(db),
      people,
      recentScans,
      schemaSql: SCHEMA_SQL,
      stats: {
        totalMedia: statsRow.totalMedia ?? 0,
        photosCount: statsRow.photosCount ?? 0,
        videosCount: statsRow.videosCount ?? 0,
        hasGpsCount: statsRow.hasGpsCount ?? 0,
        noGpsCount: statsRow.noGpsCount ?? 0,
        pendingFacesCount,
        peopleCount: people.length,
        tagsCount,
        cachedTilesCount: countCachedTiles(),
        dbSizeKb,
        benchmarkMode: (statsRow.benchmarkCount ?? 0) > 0,
      },
    });
  });

  // 2. Combinable Media Query (supports 50k+ rows cleanly)
  app.get('/api/media', (req, res) => {
    const q = String(req.query.q ?? '').trim();
    const folderId = req.query.folderId ? Number(req.query.folderId) : null;
    const tagId = req.query.tagId ? Number(req.query.tagId) : null;
    const personId = req.query.personId ? Number(req.query.personId) : null;
    const minRating = req.query.minRating ? Number(req.query.minRating) : 0;
    const mediaType = String(req.query.mediaType ?? 'all');
    const format = String(req.query.format ?? 'all');
    const gps = String(req.query.gps ?? 'all');
    const dateFrom = String(req.query.dateFrom ?? '').trim();
    const dateTo = String(req.query.dateTo ?? '').trim();
    const sortBy = String(req.query.sortBy ?? 'taken_desc');
    const lite = req.query.lite === '1';

    const where: string[] = [];
    const params: any[] = [];

    if (folderId && Number.isFinite(folderId)) {
      const fIds = getDescendantFolderIds(db, folderId);
      if (fIds.length > 0) {
        where.push(`m.folder_id IN (${fIds.map(() => '?').join(',')})`);
        params.push(...fIds);
      }
    }

    if (tagId && Number.isFinite(tagId)) {
      const tIds = getDescendantTagIds(db, tagId);
      if (tIds.length > 0) {
        where.push(
          `EXISTS (SELECT 1 FROM media_tags mt WHERE mt.media_id = m.id AND mt.tag_id IN (${tIds.map(() => '?').join(',')}))`
        );
        params.push(...tIds);
      }
    }

    if (personId && Number.isFinite(personId)) {
      where.push(
        `EXISTS (SELECT 1 FROM face_regions fr WHERE fr.media_id = m.id AND fr.person_id = ? AND fr.status = 'confirmed')`
      );
      params.push(personId);
    }

    if (minRating > 0 && minRating <= 5) {
      where.push(`m.rating >= ?`);
      params.push(minRating);
    }

    if (mediaType === 'photo' || mediaType === 'video') {
      where.push(`m.media_type = ?`);
      params.push(mediaType);
    }

    if (format === 'JPG' || format === 'HEIC' || format === 'MP4') {
      where.push(`m.format = ?`);
      params.push(format);
    }

    if (gps === 'has_gps') {
      where.push(`m.lat IS NOT NULL AND m.lon IS NOT NULL`);
    } else if (gps === 'no_gps') {
      where.push(`(m.lat IS NULL OR m.lon IS NULL)`);
    }

    if (dateFrom) {
      where.push(`m.taken_at >= ?`);
      params.push(dateFrom);
    }
    if (dateTo) {
      where.push(`m.taken_at <= ?`);
      params.push(`${dateTo}T23:59:59`);
    }

    if (q) {
      const like = `%${q}%`;
      where.push(`(
        m.filename LIKE ?
        OR m.rel_path LIKE ?
        OR COALESCE(m.camera_model, '') LIKE ?
        OR COALESCE(m.location_name, '') LIKE ?
        OR EXISTS (
          SELECT 1 FROM media_tags mt JOIN tags t ON mt.tag_id = t.id
          WHERE mt.media_id = m.id AND t.full_path LIKE ?
        )
        OR EXISTS (
          SELECT 1 FROM face_regions fr JOIN people p ON fr.person_id = p.id
          WHERE fr.media_id = m.id AND fr.status = 'confirmed' AND p.name LIKE ?
        )
      )`);
      params.push(like, like, like, like, like, like);
    }

    const whereClause = where.length > 0 ? `WHERE ${where.join(' AND ')}` : '';

    let orderClause = 'ORDER BY m.taken_at DESC, m.id DESC';
    if (sortBy === 'taken_asc') orderClause = 'ORDER BY m.taken_at ASC, m.id ASC';
    else if (sortBy === 'rating_desc') orderClause = 'ORDER BY m.rating DESC, m.taken_at DESC';
    else if (sortBy === 'name_asc') orderClause = 'ORDER BY m.filename ASC';

    const t0 = Date.now();
    const rows = db
      .prepare(
        `SELECT m.*, f.rel_path as folder_rel_path, wr.label as root_label
         FROM media m
         JOIN folders f ON m.folder_id = f.id
         JOIN watched_roots wr ON f.root_id = wr.id
         ${whereClause}
         ${orderClause}`
      )
      .all(...params) as any[];

    // For very large benchmark results (>500 rows), return lightweight grid rows & hydrate details on demand
    if (lite || rows.length > 400) {
      const items = rows.map((r) => ({
        id: r.id,
        content_hash: r.content_hash,
        folder_id: r.folder_id,
        folder_path: r.folder_rel_path || r.root_label,
        root_label: r.root_label,
        rel_path: r.rel_path,
        filename: r.filename,
        format: r.format,
        media_type: r.media_type,
        file_size: r.file_size,
        width: r.width,
        height: r.height,
        duration_sec: r.duration_sec,
        orientation: r.orientation,
        taken_at: r.taken_at,
        camera_make: r.camera_make,
        camera_model: r.camera_model,
        lens_model: r.lens_model,
        focal_length: r.focal_length,
        aperture: r.aperture,
        shutter_speed: r.shutter_speed,
        iso: r.iso,
        lat: r.lat,
        lon: r.lon,
        location_name: r.location_name,
        rating: r.rating,
        thumb_url: `/api/thumbs/${encodeURIComponent(r.thumb_file)}`,
        media_url: `/api/files/${r.id}`,
        tags: [],
        faces: [],
      }));
      res.json({ items, total: items.length, queryMs: Date.now() - t0 });
      return;
    }

    const items = hydrateMediaRows(db, rows);
    res.json({ items, total: items.length, queryMs: Date.now() - t0 });
  });

  // 3. Single Media Detail
  app.get('/api/media/:id', (req, res) => {
    const id = Number(req.params.id);
    if (!Number.isFinite(id)) return res.status(400).json({ error: 'Invalid media ID' });
    const row = db
      .prepare(
        `SELECT m.*, f.rel_path as folder_rel_path, wr.label as root_label
         FROM media m
         JOIN folders f ON m.folder_id = f.id
         JOIN watched_roots wr ON f.root_id = wr.id
         WHERE m.id = ?`
      )
      .get(id);
    if (!row) return res.status(404).json({ error: 'Media not found' });
    res.json(hydrateMediaRows(db, [row])[0]);
  });

  // 4. Cached Thumbnail Serving
  app.get('/api/thumbs/:file', (req, res) => {
    const safeName = path.basename(req.params.file);
    const fullPath = path.join(THUMB_DIR, safeName);
    if (!fs.existsSync(fullPath)) return res.status(404).end();
    res.setHeader('Cache-Control', 'public, max-age=31536000, immutable');
    res.sendFile(fullPath);
  });

  // 5. Original Media File Streaming (read-only from disk, Range-enabled for MP4 video)
  app.get('/api/files/:id', (req, res) => {
    const id = Number(req.params.id);
    if (!Number.isFinite(id)) return res.status(400).end();
    const row = db
      .prepare(`SELECT source_file, media_type, format FROM media WHERE id = ?`)
      .get(id) as { source_file: string; media_type: string; format: string } | undefined;
    if (!row || !fs.existsSync(row.source_file)) return res.status(404).end();

    const stat = fs.statSync(row.source_file);
    const contentType = row.media_type === 'video' ? 'video/mp4' : 'image/jpeg';

    const range = req.headers.range;
    if (range && row.media_type === 'video') {
      const parts = range.replace(/bytes=/, '').split('-');
      const start = parseInt(parts[0], 10);
      const end = parts[1] ? parseInt(parts[1], 10) : stat.size - 1;
      const chunkSize = end - start + 1;
      res.writeHead(206, {
        'Content-Range': `bytes ${start}-${end}/${stat.size}`,
        'Accept-Ranges': 'bytes',
        'Content-Length': chunkSize,
        'Content-Type': contentType,
      });
      fs.createReadStream(row.source_file, { start, end }).pipe(res);
      return;
    }

    res.writeHead(200, {
      'Content-Length': stat.size,
      'Content-Type': contentType,
      'Accept-Ranges': 'bytes',
      'Cache-Control': 'public, max-age=86400',
    });
    fs.createReadStream(row.source_file).pipe(res);
  });

  // 6. Offline-Caching OpenStreetMap Tile Proxy
  app.get('/api/tiles/:z/:x/:y.png', async (req, res) => {
    const z = Number(req.params.z);
    const x = Number(req.params.x);
    const y = Number(req.params.y);
    if (![z, x, y].every(Number.isFinite)) return res.status(400).end();
    const tile = await getCachedTile(z, x, y);
    res.setHeader('Content-Type', tile.contentType);
    res.setHeader('X-Tile-Cache', tile.cacheState);
    res.setHeader('Cache-Control', 'public, max-age=604800');
    res.send(tile.data);
  });

  // 7. Watched Roots & Incremental Rescan
  app.post('/api/roots', async (req, res) => {
    const label = String(req.body?.label ?? '').trim();
    const inputPath = String(req.body?.path ?? '').trim();
    if (!label) return res.status(400).json({ error: 'Folder label is required' });

    // Create or mount a local subfolder under the project workspace so it works safely cross-platform
    const safeSlug = label.replace(/[^a-zA-Z0-9_-]+/g, '-').replace(/^-+|-+$/g, '') || 'Folder';
    const resolvedPath =
      inputPath && inputPath.startsWith(SAMPLE_LIBRARY_DIR)
        ? path.resolve(inputPath)
        : path.join(SAMPLE_LIBRARY_DIR, safeSlug);

    if (!resolvedPath.startsWith(SAMPLE_LIBRARY_DIR)) {
      return res.status(400).json({ error: 'Watched root must be inside the local library volume' });
    }

    fs.mkdirSync(resolvedPath, { recursive: true });
    try {
      const r = db
        .prepare(`INSERT INTO watched_roots (path, label) VALUES (?, ?)`)
        .run(resolvedPath, label);
      const rootId = Number(r.lastInsertRowid);
      const scan = await rescanWatchedRoots(db, rootId);
      res.status(201).json({ id: rootId, path: resolvedPath, label, scan });
    } catch {
      res.status(409).json({ error: 'This folder path is already watched' });
    }
  });

  app.delete('/api/roots/:id', (req, res) => {
    const id = Number(req.params.id);
    if (!Number.isFinite(id)) return res.status(400).json({ error: 'Invalid root ID' });
    db.prepare(`DELETE FROM watched_roots WHERE id = ?`).run(id);
    res.json({ ok: true });
  });

  app.post('/api/rescan', async (req, res) => {
    const rootId = req.body?.rootId ? Number(req.body.rootId) : undefined;
    const result = await rescanWatchedRoots(db, rootId);
    res.json(result);
  });

  app.post('/api/benchmark', (req, res) => {
    const enable = Boolean(req.body?.enable);
    const result = toggleBenchmark50k(db, enable);
    res.json(result);
  });

  // 8. Star Ratings (single or bulk)
  app.patch('/api/media/rating', (req, res) => {
    const mediaIds: number[] = Array.isArray(req.body?.mediaIds)
      ? req.body.mediaIds.map(Number).filter(Number.isFinite)
      : [];
    const rating = Number(req.body?.rating);
    if (mediaIds.length === 0 || !Number.isInteger(rating) || rating < 0 || rating > 5) {
      return res.status(400).json({ error: 'Valid mediaIds and rating (0-5) required' });
    }
    const placeholders = mediaIds.map(() => '?').join(',');
    db.prepare(
      `UPDATE media SET rating = ?, updated_at = datetime('now') WHERE id IN (${placeholders})`
    ).run(rating, ...mediaIds);
    res.json({ updated: mediaIds.length, rating });
  });

  // 9. Hierarchical Tags CRUD + Bulk Tagging
  app.post('/api/tags', (req, res) => {
    const name = String(req.body?.name ?? '').trim();
    const parentId = req.body?.parentId ? Number(req.body.parentId) : null;
    if (!name) return res.status(400).json({ error: 'Tag name is required' });

    let fullPath = name;
    if (parentId) {
      const parent = db.prepare(`SELECT full_path FROM tags WHERE id = ?`).get(parentId) as
        | { full_path: string }
        | undefined;
      if (!parent) return res.status(404).json({ error: 'Parent tag not found' });
      fullPath = `${parent.full_path} > ${name}`;
    }

    try {
      const r = db
        .prepare(`INSERT INTO tags (name, parent_id, full_path) VALUES (?, ?, ?)`)
        .run(name, parentId, fullPath);
      res.status(201).json({ id: Number(r.lastInsertRowid), name, parent_id: parentId, full_path: fullPath });
    } catch {
      res.status(409).json({ error: 'Tag already exists at this hierarchy level' });
    }
  });

  app.patch('/api/tags/:id', (req, res) => {
    const id = Number(req.params.id);
    const name = String(req.body?.name ?? '').trim();
    if (!Number.isFinite(id) || !name) return res.status(400).json({ error: 'Valid tag ID and name required' });

    const existing = db.prepare(`SELECT id FROM tags WHERE id = ?`).get(id);
    if (!existing) return res.status(404).json({ error: 'Tag not found' });

    try {
      db.prepare(`UPDATE tags SET name = ? WHERE id = ?`).run(name, id);
      rebuildTagFullPaths(db);
      res.json({ ok: true });
    } catch {
      res.status(409).json({ error: 'A sibling tag with that name already exists' });
    }
  });

  app.post('/api/tags/merge', (req, res) => {
    const sourceTagId = Number(req.body?.sourceTagId);
    const targetTagId = Number(req.body?.targetTagId);
    if (!Number.isFinite(sourceTagId) || !Number.isFinite(targetTagId) || sourceTagId === targetTagId) {
      return res.status(400).json({ error: 'Select two distinct tags to merge' });
    }

    const descendants = getDescendantTagIds(db, sourceTagId);
    if (descendants.includes(targetTagId)) {
      return res.status(400).json({ error: 'Cannot merge a parent tag into its own child' });
    }

    const tx = db.transaction(() => {
      db.prepare(
        `INSERT OR IGNORE INTO media_tags (media_id, tag_id, source)
         SELECT media_id, ?, source FROM media_tags WHERE tag_id = ?`
      ).run(targetTagId, sourceTagId);
      db.prepare(`UPDATE tags SET parent_id = ? WHERE parent_id = ?`).run(targetTagId, sourceTagId);
      db.prepare(`DELETE FROM tags WHERE id = ?`).run(sourceTagId);
      rebuildTagFullPaths(db);
    });
    tx();
    res.json({ ok: true });
  });

  app.delete('/api/tags/:id', (req, res) => {
    const id = Number(req.params.id);
    if (!Number.isFinite(id)) return res.status(400).json({ error: 'Invalid tag ID' });
    db.prepare(`DELETE FROM tags WHERE id = ?`).run(id);
    res.json({ ok: true });
  });

  app.post('/api/media/tags', (req, res) => {
    const mediaIds: number[] = Array.isArray(req.body?.mediaIds)
      ? req.body.mediaIds.map(Number).filter(Number.isFinite)
      : [];
    const tagId = Number(req.body?.tagId);
    if (mediaIds.length === 0 || !Number.isFinite(tagId)) {
      return res.status(400).json({ error: 'mediaIds and tagId required' });
    }
    const stmt = db.prepare(
      `INSERT OR IGNORE INTO media_tags (media_id, tag_id, source) VALUES (?, ?, 'user')`
    );
    const tx = db.transaction(() => {
      for (const mid of mediaIds) stmt.run(mid, tagId);
    });
    tx();
    res.json({ ok: true, count: mediaIds.length });
  });

  app.delete('/api/media/tags', (req, res) => {
    const mediaIds: number[] = Array.isArray(req.body?.mediaIds)
      ? req.body.mediaIds.map(Number).filter(Number.isFinite)
      : [];
    const tagId = Number(req.body?.tagId);
    if (mediaIds.length === 0 || !Number.isFinite(tagId)) {
      return res.status(400).json({ error: 'mediaIds and tagId required' });
    }
    const placeholders = mediaIds.map(() => '?').join(',');
    db.prepare(`DELETE FROM media_tags WHERE tag_id = ? AND media_id IN (${placeholders})`).run(
      tagId,
      ...mediaIds
    );
    res.json({ ok: true });
  });

  // 10. GPS Assignment (pick point on map OR copy GPS from another photo; bulk supported)
  app.patch('/api/media/gps', (req, res) => {
    const mediaIds: number[] = Array.isArray(req.body?.mediaIds)
      ? req.body.mediaIds.map(Number).filter(Number.isFinite)
      : [];
    if (mediaIds.length === 0) return res.status(400).json({ error: 'mediaIds required' });

    let lat: number | null = null;
    let lon: number | null = null;
    let locationName: string | null = null;

    if (req.body?.copyFromMediaId) {
      const src = db
        .prepare(`SELECT lat, lon, location_name FROM media WHERE id = ?`)
        .get(Number(req.body.copyFromMediaId)) as
        | { lat: number | null; lon: number | null; location_name: string | null }
        | undefined;
      if (!src || src.lat === null || src.lon === null) {
        return res.status(400).json({ error: 'Source photo does not have GPS coordinates' });
      }
      lat = src.lat;
      lon = src.lon;
      locationName = src.location_name;
    } else if (req.body?.clear === true) {
      lat = null;
      lon = null;
      locationName = null;
    } else {
      lat = Number(req.body?.lat);
      lon = Number(req.body?.lon);
      if (!Number.isFinite(lat) || !Number.isFinite(lon) || lat < -90 || lat > 90 || lon < -180 || lon > 180) {
        return res.status(400).json({ error: 'Valid latitude (-90..90) and longitude (-180..180) required' });
      }
      locationName =
        String(req.body?.locationName ?? '').trim() ||
        `${lat.toFixed(4)}°, ${lon.toFixed(4)}°`;
    }

    const placeholders = mediaIds.map(() => '?').join(',');
    db.prepare(
      `UPDATE media SET lat = ?, lon = ?, location_name = ?, updated_at = datetime('now') WHERE id IN (${placeholders})`
    ).run(lat, lon, locationName, ...mediaIds);

    res.json({ updated: mediaIds.length, lat, lon, location_name: locationName });
  });

  // 11. Offline Face Review & People Management
  app.get('/api/faces/review', (req, res) => {
    const threshold = req.query.threshold ? Number(req.query.threshold) : 0.6;
    const rows = db
      .prepare(
        `SELECT fr.id, fr.media_id, fr.person_id, p.name as person_name,
                fr.suggested_person_id, sp.name as suggested_person_name,
                fr.status, fr.confidence, fr.x, fr.y, fr.w, fr.h, fr.source,
                m.filename as media_filename, m.thumb_file, m.taken_at as media_taken_at
         FROM face_regions fr
         JOIN media m ON fr.media_id = m.id
         LEFT JOIN people p ON fr.person_id = p.id
         LEFT JOIN people sp ON fr.suggested_person_id = sp.id
         WHERE fr.status IN ('suggested', 'unassigned')
           AND (fr.status = 'unassigned' OR fr.confidence >= ?)
         ORDER BY fr.confidence DESC, fr.id ASC`
      )
      .all(threshold) as any[];

    res.json(
      rows.map((r) => ({
        ...r,
        media_thumb_url: `/api/thumbs/${encodeURIComponent(r.thumb_file)}`,
        media_url: `/api/files/${r.media_id}`,
      }))
    );
  });

  app.post('/api/faces/:id/decision', (req, res) => {
    const faceId = Number(req.params.id);
    const action = String(req.body?.action ?? '');
    if (!Number.isFinite(faceId)) return res.status(400).json({ error: 'Invalid face ID' });

    const face = db.prepare(`SELECT * FROM face_regions WHERE id = ?`).get(faceId) as any;
    if (!face) return res.status(404).json({ error: 'Face region not found' });

    if (action === 'confirm') {
      const targetPersonId = Number(req.body?.personId ?? face.suggested_person_id);
      if (!Number.isFinite(targetPersonId)) {
        return res.status(400).json({ error: 'No person specified to confirm' });
      }
      db.prepare(
        `UPDATE face_regions SET person_id = ?, status = 'confirmed', confidence = 1.0 WHERE id = ?`
      ).run(targetPersonId, faceId);
      db.prepare(`UPDATE people SET cover_face_id = COALESCE(cover_face_id, ?) WHERE id = ?`).run(
        faceId,
        targetPersonId
      );
      recalcPersonCentroid(db, targetPersonId);
      return res.json({ ok: true, status: 'confirmed', personId: targetPersonId });
    }

    if (action === 'assign_new') {
      const newName = String(req.body?.newPersonName ?? '').trim();
      if (!newName) return res.status(400).json({ error: 'Person name is required' });

      let person = db.prepare(`SELECT id FROM people WHERE name = ?`).get(newName) as
        | { id: number }
        | undefined;
      let personId: number;
      if (person) {
        personId = person.id;
      } else {
        const r = db
          .prepare(`INSERT INTO people (name, cover_face_id, embedding_json) VALUES (?, ?, ?)`)
          .run(newName, faceId, face.embedding_json ?? null);
        personId = Number(r.lastInsertRowid);
      }

      db.prepare(
        `UPDATE face_regions SET person_id = ?, suggested_person_id = ?, status = 'confirmed', confidence = 1.0 WHERE id = ?`
      ).run(personId, personId, faceId);
      recalcPersonCentroid(db, personId);
      return res.json({ ok: true, status: 'confirmed', personId });
    }

    if (action === 'reject') {
      db.prepare(
        `UPDATE face_regions SET status = 'rejected', suggested_person_id = NULL WHERE id = ?`
      ).run(faceId);
      return res.json({ ok: true, status: 'rejected' });
    }

    res.status(400).json({ error: 'Unknown action' });
  });

  app.post('/api/faces/scan', (req, res) => {
    const threshold = req.body?.threshold ? Number(req.body.threshold) : 0.62;
    const knownRows = db
      .prepare(`SELECT id, name, embedding_json FROM people WHERE embedding_json IS NOT NULL`)
      .all() as { id: number; name: string; embedding_json: string }[];

    const prototypes = knownRows
      .map((p) => {
        try {
          return { personId: p.id, name: p.name, centroid: JSON.parse(p.embedding_json) as number[] };
        } catch {
          return null;
        }
      })
      .filter((x): x is { personId: number; name: string; centroid: number[] } => Boolean(x));

    const candidates = db
      .prepare(
        `SELECT id, embedding_json FROM face_regions WHERE status IN ('unassigned', 'suggested', 'rejected') AND embedding_json IS NOT NULL`
      )
      .all() as { id: number; embedding_json: string }[];

    let matched = 0;
    const update = db.prepare(
      `UPDATE face_regions SET suggested_person_id = ?, confidence = ?, status = ? WHERE id = ?`
    );

    const tx = db.transaction(() => {
      for (const c of candidates) {
        const emb = JSON.parse(c.embedding_json) as number[];
        const best = matchFaceToPeople(emb, prototypes, threshold);
        if (best) {
          update.run(best.personId, Number(best.confidence.toFixed(3)), 'suggested', c.id);
          matched++;
        } else {
          update.run(null, 0, 'unassigned', c.id);
        }
      }
    });
    tx();

    res.json({ scanned: candidates.length, matched, threshold });
  });

  app.patch('/api/people/:id', (req, res) => {
    const id = Number(req.params.id);
    const name = String(req.body?.name ?? '').trim();
    if (!Number.isFinite(id) || !name) return res.status(400).json({ error: 'Valid person ID and name required' });
    try {
      db.prepare(`UPDATE people SET name = ? WHERE id = ?`).run(name, id);
      res.json({ ok: true });
    } catch {
      res.status(409).json({ error: 'A person with that name already exists' });
    }
  });

  app.post('/api/people/merge', (req, res) => {
    const sourceId = Number(req.body?.sourcePersonId);
    const targetId = Number(req.body?.targetPersonId);
    if (!Number.isFinite(sourceId) || !Number.isFinite(targetId) || sourceId === targetId) {
      return res.status(400).json({ error: 'Select two distinct people to merge' });
    }
    const tx = db.transaction(() => {
      db.prepare(`UPDATE face_regions SET person_id = ? WHERE person_id = ?`).run(targetId, sourceId);
      db.prepare(`UPDATE face_regions SET suggested_person_id = ? WHERE suggested_person_id = ?`).run(
        targetId,
        sourceId
      );
      db.prepare(`DELETE FROM people WHERE id = ?`).run(sourceId);
      recalcPersonCentroid(db, targetId);
    });
    tx();
    res.json({ ok: true });
  });

  // Mount Vite middleware in development, static dist in production
  if (process.env.NODE_ENV !== 'production') {
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  } else {
    const distDir = path.resolve(process.cwd(), 'dist');
    app.use(express.static(distDir));
    app.get('*', (_req, res) => {
      res.sendFile(path.join(distDir, 'index.html'));
    });
  }

  app.listen(PORT, '0.0.0.0', () => {
    console.log(`Folio local library running on http://localhost:${PORT}`);
  });
}

startServer().catch((err) => {
  console.error('Failed to start Folio server:', err);
  process.exit(1);
});
