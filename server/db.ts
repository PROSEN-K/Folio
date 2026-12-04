import Database from 'better-sqlite3';
import fs from 'node:fs';
import path from 'node:path';

export const DATA_DIR = path.resolve(process.cwd(), 'folio-data');
export const CACHE_DIR = path.resolve(process.cwd(), '.folio-cache');
export const THUMB_DIR = path.join(CACHE_DIR, 'thumbs');
export const TILE_DIR = path.join(CACHE_DIR, 'tiles');
export const SAMPLE_LIBRARY_DIR = path.resolve(process.cwd(), 'folio-library');
export const DB_PATH = path.join(DATA_DIR, 'folio.db');

export const SCHEMA_SQL = `-- Folio Local SQLite Schema (WAL mode, zero sidecars, read-only media files)
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS watched_roots (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  path TEXT NOT NULL UNIQUE,
  label TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  last_scanned_at TEXT
);

CREATE TABLE IF NOT EXISTS folders (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  root_id INTEGER NOT NULL REFERENCES watched_roots(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL,
  name TEXT NOT NULL,
  parent_id INTEGER REFERENCES folders(id) ON DELETE CASCADE,
  UNIQUE(root_id, rel_path)
);

CREATE TABLE IF NOT EXISTS media (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  content_hash TEXT NOT NULL UNIQUE,
  folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  rel_path TEXT NOT NULL,
  filename TEXT NOT NULL,
  format TEXT NOT NULL CHECK(format IN ('JPG', 'HEIC', 'MP4')),
  media_type TEXT NOT NULL CHECK(media_type IN ('photo', 'video')),
  file_size INTEGER NOT NULL DEFAULT 0,
  mtime_ms INTEGER NOT NULL DEFAULT 0,
  width INTEGER NOT NULL DEFAULT 0,
  height INTEGER NOT NULL DEFAULT 0,
  duration_sec REAL,
  orientation INTEGER NOT NULL DEFAULT 1,
  taken_at TEXT NOT NULL,
  camera_make TEXT,
  camera_model TEXT,
  lens_model TEXT,
  focal_length TEXT,
  aperture TEXT,
  shutter_speed TEXT,
  iso INTEGER,
  lat REAL,
  lon REAL,
  location_name TEXT,
  rating INTEGER NOT NULL DEFAULT 0 CHECK(rating BETWEEN 0 AND 5),
  is_missing INTEGER NOT NULL DEFAULT 0,
  thumb_file TEXT NOT NULL,
  source_file TEXT NOT NULL,
  is_benchmark INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS tags (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  parent_id INTEGER REFERENCES tags(id) ON DELETE CASCADE,
  full_path TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS media_tags (
  media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  source TEXT NOT NULL DEFAULT 'user',
  PRIMARY KEY (media_id, tag_id)
);

CREATE TABLE IF NOT EXISTS people (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE,
  cover_face_id INTEGER,
  embedding_json TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS face_regions (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
  person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
  suggested_person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
  status TEXT NOT NULL CHECK(status IN ('confirmed', 'suggested', 'unassigned', 'rejected')),
  confidence REAL NOT NULL DEFAULT 0,
  x REAL NOT NULL,
  y REAL NOT NULL,
  w REAL NOT NULL,
  h REAL NOT NULL,
  embedding_json TEXT,
  source TEXT NOT NULL CHECK(source IN ('xmp_mwg', 'ms_photo', 'local_onnx', 'manual')),
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS rescan_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  root_id INTEGER REFERENCES watched_roots(id) ON DELETE CASCADE,
  started_at TEXT NOT NULL,
  finished_at TEXT NOT NULL,
  added_count INTEGER NOT NULL DEFAULT 0,
  moved_count INTEGER NOT NULL DEFAULT 0,
  deleted_count INTEGER NOT NULL DEFAULT 0,
  unchanged_count INTEGER NOT NULL DEFAULT 0
);

-- Covering & selective indexes for sub-5ms queries at 50,000+ rows
CREATE INDEX IF NOT EXISTS idx_media_taken_at ON media(taken_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_media_folder ON media(folder_id);
CREATE INDEX IF NOT EXISTS idx_media_hash ON media(content_hash);
CREATE INDEX IF NOT EXISTS idx_media_rating ON media(rating);
CREATE INDEX IF NOT EXISTS idx_media_type_fmt ON media(media_type, format);
CREATE INDEX IF NOT EXISTS idx_media_gps ON media(lat, lon) WHERE lat IS NOT NULL AND lon IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_media_benchmark ON media(is_benchmark);
CREATE INDEX IF NOT EXISTS idx_media_tags_tag ON media_tags(tag_id, media_id);
CREATE INDEX IF NOT EXISTS idx_faces_media ON face_regions(media_id);
CREATE INDEX IF NOT EXISTS idx_faces_person ON face_regions(person_id);
CREATE INDEX IF NOT EXISTS idx_faces_status ON face_regions(status, confidence DESC);
`;

let dbInstance: Database.Database | null = null;

export function getDb(): Database.Database {
  if (dbInstance) return dbInstance;
  fs.mkdirSync(DATA_DIR, { recursive: true });
  fs.mkdirSync(THUMB_DIR, { recursive: true });
  fs.mkdirSync(TILE_DIR, { recursive: true });
  fs.mkdirSync(SAMPLE_LIBRARY_DIR, { recursive: true });

  const db = new Database(DB_PATH);
  db.exec(SCHEMA_SQL);
  dbInstance = db;
  return db;
}

export function getDescendantFolderIds(db: Database.Database, folderId: number): number[] {
  const rows = db
    .prepare(
      `WITH RECURSIVE sub(id) AS (
         SELECT id FROM folders WHERE id = ?
         UNION ALL
         SELECT f.id FROM folders f JOIN sub s ON f.parent_id = s.id
       )
       SELECT id FROM sub`
    )
    .all(folderId) as { id: number }[];
  return rows.map((r) => r.id);
}

export function getDescendantTagIds(db: Database.Database, tagId: number): number[] {
  const rows = db
    .prepare(
      `WITH RECURSIVE sub(id) AS (
         SELECT id FROM tags WHERE id = ?
         UNION ALL
         SELECT t.id FROM tags t JOIN sub s ON t.parent_id = s.id
       )
       SELECT id FROM sub`
    )
    .all(tagId) as { id: number }[];
  return rows.map((r) => r.id);
}

export function rebuildTagFullPaths(db: Database.Database): void {
  const all = db
    .prepare(`SELECT id, name, parent_id FROM tags`)
    .all() as { id: number; name: string; parent_id: number | null }[];
  const byId = new Map(all.map((t) => [t.id, t]));
  const update = db.prepare(`UPDATE tags SET full_path = ? WHERE id = ?`);

  const tx = db.transaction(() => {
    for (const tag of all) {
      const parts: string[] = [tag.name];
      let cur = tag.parent_id;
      const seen = new Set<number>([tag.id]);
      while (cur !== null && !seen.has(cur)) {
        seen.add(cur);
        const parent = byId.get(cur);
        if (!parent) break;
        parts.unshift(parent.name);
        cur = parent.parent_id;
      }
      update.run(parts.join(' > '), tag.id);
    }
  });
  tx();
}
