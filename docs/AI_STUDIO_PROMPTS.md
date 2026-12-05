# Prompts for Google AI Studio (Gemini): three Folio features

Use one prompt per chat. Each block is self-contained. Paste the answers back into a Folio session and ask for the
plan to be implemented step by step. Check any licence yourself before shipping: the models' answers are research,
not legal advice.

## Prompt A: smart search and automatic tags (check licences first)

Paste the whole block below into Google AI Studio (Gemini, with Grounding with Google Search switched ON so licences and versions are checked against live sources).

```text
ROLE
You are a senior Rust/Tauri engineer and open-source licence reviewer helping to design one feature for the desktop app "Folio". You research with live sources, you do not answer from memory alone.

PRODUCT AND ARCHITECTURE (facts from the code base; trust these)
Folio is a local, offline-first photo and video library for family and friends (not professionals), macOS Apple
Silicon + Windows 11 x64. Deliberately SUPERLIGHT: fast start, small installer, low RAM, no cloud, no background
services, 50,000+ files. Keep every UI simple: no jargon, few buttons, safe defaults.

Stack: Tauri v2 (Rust backend, React + Vite + Tailwind frontend). Rust workspace crate "folio-core" holds all
logic (db.rs, scanner.rs, thumbs.rs, faces.rs, ...), the Tauri app calls it through #[tauri::command] functions.
SQLite via rusqlite (WAL mode, one connection opened per call: FolioDb::connect()). ONNX Runtime is already used
through the Rust crate ort = 2.0.0-rc.11 (YuNet face detection, SFace embeddings; models live in <data>/models and
are downloaded on demand, with a status struct the UI reads). HTTP uses ureq 3. ExifTool and FFmpeg are
downloaded at build time (no binaries in git). CI builds macOS aarch64 and Windows x64 only.

Data model (SQLite, file folio.db in the app data dir):
- media(id, content_hash TEXT NOT NULL UNIQUE [xxHash3 of the file], folder_id, rel_path, filename, format,
  media_type 'photo'|'video', file_size, mtime_ms, width, height, duration_sec, taken_at (ISO text, indexed),
  lat, lon, rating, is_missing, is_offline, is_hidden, thumb_file, thumb_ready, source_file, ...)
- tags(id, name, parent_id, full_path UNIQUE) and media_tags(media_id, tag_id, source TEXT default 'folio',
  updated_at). Every metadata value carries provenance: 'file' (imported) or 'folio' (edited in the app).
- people, face_regions(embedding_blob, status, source, ...), face_rejections.
- Thumbnail caches on disk, named by content hash: cache/thumbs_256/{hash}.jpg, cache/thumbs_1024/{hash}.jpg,
  cache/previews_2560/. Map tiles in cache/tiles. Videos have a poster frame in the same thumb caches.
- The grid is virtualized and pages with SQL LIMIT/OFFSET; filters are built in one function (build_media_where).
- Moved/renamed files are re-linked by content_hash; offline drives keep their records.

HARD RULES (do not propose anything that breaks them)
1. Originals are read-only. Folio never writes to photo/video files and never creates sidecar files (no XMP, no
   .json). All edits live in the SQLite database. Anything written to disk goes only to Folio's own data/cache
   folder or to a folder the user explicitly picks outside the watched folders.
2. Offline-first. No mandatory network use. A one-time, user-triggered download of an optional component is OK.
3. Commercially usable, permissive licences only for code AND data/model weights (MIT, Apache-2.0, BSD, ISC; LGPL
   only if dynamically linked or run as a separate process). No GPL/AGPL, no non-commercial or research-only
   weights, no cloud AI APIs. Verify licences from the primary source (repository LICENSE file, model card) and
   quote the licence name and URL. If you cannot verify, write "UNVERIFIED".
4. Superlight: always state cost in installer size, download size, RAM, CPU, and time per 10,000 photos.
5. No Linux target, no subscription features, no mobile app.
6. Destructive actions need an explicit confirmation and must never touch files on disk (only Folio's index).

HOW TO ANSWER
Be concrete and decisive: recommend ONE approach and justify it; mention alternatives only briefly. Separate verified
facts (with source links and dates) from your own judgement. Say "UNVERIFIED" instead of guessing. Do not invent crate
names, API signatures or model file names: check them. Write Rust that compiles against rusqlite 0.3x / ort 2.0.0-rc.11
conventions or say which parts are pseudo-code.

TASK A: natural-language photo search and automatic tagging ("beach, sunset, table, birthday cake")

Goal: the user types or picks plain words and Folio finds matching photos, and can optionally add automatic suggested
tags. It must stay an OPTIONAL, separately downloaded feature so the base installer does not grow.

1. MODEL DECISION IS MADE: OpenCLIP ViT-B/32 (512-dim embeddings, 224 px input), int8 or fp16 ONNX, English text
   encoder. Rejected after audit: Apple MobileCLIP (research-only weights), SigLIP 2 (download too large for a
   superlight optional pack). Do not re-open that choice. Your job on the model is narrower:
   a) Choose the exact CHECKPOINT among OpenCLIP's ViT-B/32 weights (for example laion2b_s34b_b79k,
      datacomp_xl_s13b_b90k, and OpenAI's original weights loaded through OpenCLIP). For each: weights licence (MIT?),
      training-data concerns, accuracy (ImageNet zero-shot and a retrieval benchmark), and whether Folio may
      redistribute the weights and the BPE tokenizer vocabulary file. Recommend ONE checkpoint and explain why in 3 lines.
      Quote licence names and primary-source URLs (repository LICENSE, model card); write UNVERIFIED if you cannot confirm.
   b) Give reproducible export + quantisation commands (Python: open_clip -> torch.onnx.export, then onnxruntime
      quantization) producing TWO files: a vision encoder and a text encoder. State expected sizes (fp32/fp16/int8),
      the exact preprocessing (resize, centre-crop, mean/std values, RGB order) and the tokenizer details (context length
      77, BPE merges file, special tokens, lowercase/cleaning rules) so that the Rust side can reproduce them exactly.
      Say how to verify the ONNX output matches the PyTorch output (cosine similarity threshold) and how the Rust test
      can check a fixed image/text pair against a stored reference vector.
   c) Hosting: a Folio-owned GitHub release with SHA-256 checksums (preferred) versus a third-party Hugging Face repo.
      List the exact notice/attribution text the app must show (MIT copyright lines of OpenCLIP/OpenAI CLIP and ONNX
      Runtime).
2. FRENCH SUPPORT WITHOUT A MULTILINGUAL MODEL: the text encoder is English-only. Propose the lightest legal way to let a
   French-speaking family type French words: (a) a bundled French->English dictionary of everyday photo words
   (about 1,500-3,000 entries: objects, places, food, animals, family terms, colours, seasons, activities), written as
   data with a permissive licence or generated by you (give the format and the first 200 entries as a sample), (b) a
   French UI label for each auto-tag, (c) a fallback message when a word is unknown ("try an English word"). Do NOT add
   a translation neural network. Explain accuracy limits honestly.
3. DESIGN the feature for Folio:
   - Indexing: embed the existing 256 px or 1024 px thumbnail (never the original) once per photo, in the background,
     pausable with visible progress, skipping already-indexed photos (store model id/version per row so a model change
     triggers a re-index). Videos: embed the poster frame only. Throttle so the grid stays smooth.
   - Storage: SQLite table for embeddings (fp16 or int8 BLOB), schema SQL with indexes, size per 50,000 photos.
   - Search: text -> embedding -> cosine similarity. Show if brute force over 50,000 vectors is fast enough in Rust
     (give a measured/estimated millisecond figure and the SIMD approach), or whether an index is needed. Results are a
     ranked list with a "similarity" cut-off so unrelated photos are not shown. Combine with existing filters.
   - Optional auto-tags: a small curated label bank (about 150-300 everyday labels, French and English) matched by
     similarity. Tags must be stored with source = 'ai', shown visually distinct, filterable, removable in one click for
     all photos, and NEVER overwrite or merge into user/file tags. Provide the bank as data (list the labels).
   - Download manager: where files go (<data>/models), checksum verification, resumable, clear "Enable smart search
     (xxx MB)" button, delete button, offline behaviour.
   - UI sketch in words: search box behaviour, "smart" toggle, how suggestions appear, empty state, progress.
4. COST TABLE: installer delta, download size, RAM during indexing and during search, minutes per 10,000 photos on
   (a) Apple M-series, (b) a mid-range Windows laptop CPU without GPU, (c) with DirectML/CoreML.
5. RISKS: privacy (all local), bias or offensive auto-tags and how to filter them, accuracy limits, model update path.
6. DELIVERABLES: (a) licence table, (b) recommendation, (c) SQL schema, (d) Rust module outline for folio-core
   (structs, function signatures, ort session setup, preprocessing: resize/normalise values for the chosen model,
   tokenizer handling), (e) the list of Tauri commands and their JSON shapes, (f) a test plan (unit tests that need no
   model, plus one that does), (g) a step-by-step implementation plan in small commits, each independently testable.

OUTPUT FORMAT
Markdown. Start with a 10-line executive summary and your single recommendation, then the sections in the order of the deliverables. Finish with a short list of open questions for the product owner and a list of all sources with dates.
```

## Prompt B: duplicate and near-duplicate finder

Paste the whole block below into Google AI Studio (Gemini, with Grounding with Google Search switched ON so licences and versions are checked against live sources).

```text
ROLE
You are a senior Rust/Tauri engineer and open-source licence reviewer helping to design one feature for the desktop app "Folio". You research with live sources, you do not answer from memory alone.

PRODUCT AND ARCHITECTURE (facts from the code base; trust these)
Folio is a local, offline-first photo and video library for family and friends (not professionals), macOS Apple
Silicon + Windows 11 x64. Deliberately SUPERLIGHT: fast start, small installer, low RAM, no cloud, no background
services, 50,000+ files. Keep every UI simple: no jargon, few buttons, safe defaults.

Stack: Tauri v2 (Rust backend, React + Vite + Tailwind frontend). Rust workspace crate "folio-core" holds all
logic (db.rs, scanner.rs, thumbs.rs, faces.rs, ...), the Tauri app calls it through #[tauri::command] functions.
SQLite via rusqlite (WAL mode, one connection opened per call: FolioDb::connect()). ONNX Runtime is already used
through the Rust crate ort = 2.0.0-rc.11 (YuNet face detection, SFace embeddings; models live in <data>/models and
are downloaded on demand, with a status struct the UI reads). HTTP uses ureq 3. ExifTool and FFmpeg are
downloaded at build time (no binaries in git). CI builds macOS aarch64 and Windows x64 only.

Data model (SQLite, file folio.db in the app data dir):
- media(id, content_hash TEXT NOT NULL UNIQUE [xxHash3 of the file], folder_id, rel_path, filename, format,
  media_type 'photo'|'video', file_size, mtime_ms, width, height, duration_sec, taken_at (ISO text, indexed),
  lat, lon, rating, is_missing, is_offline, is_hidden, thumb_file, thumb_ready, source_file, ...)
- tags(id, name, parent_id, full_path UNIQUE) and media_tags(media_id, tag_id, source TEXT default 'folio',
  updated_at). Every metadata value carries provenance: 'file' (imported) or 'folio' (edited in the app).
- people, face_regions(embedding_blob, status, source, ...), face_rejections.
- Thumbnail caches on disk, named by content hash: cache/thumbs_256/{hash}.jpg, cache/thumbs_1024/{hash}.jpg,
  cache/previews_2560/. Map tiles in cache/tiles. Videos have a poster frame in the same thumb caches.
- The grid is virtualized and pages with SQL LIMIT/OFFSET; filters are built in one function (build_media_where).
- Moved/renamed files are re-linked by content_hash; offline drives keep their records.

HARD RULES (do not propose anything that breaks them)
1. Originals are read-only. Folio never writes to photo/video files and never creates sidecar files (no XMP, no
   .json). All edits live in the SQLite database. Anything written to disk goes only to Folio's own data/cache
   folder or to a folder the user explicitly picks outside the watched folders.
2. Offline-first. No mandatory network use. A one-time, user-triggered download of an optional component is OK.
3. Commercially usable, permissive licences only for code AND data/model weights (MIT, Apache-2.0, BSD, ISC; LGPL
   only if dynamically linked or run as a separate process). No GPL/AGPL, no non-commercial or research-only
   weights, no cloud AI APIs. Verify licences from the primary source (repository LICENSE file, model card) and
   quote the licence name and URL. If you cannot verify, write "UNVERIFIED".
4. Superlight: always state cost in installer size, download size, RAM, CPU, and time per 10,000 photos.
5. No Linux target, no subscription features, no mobile app.
6. Destructive actions need an explicit confirmation and must never touch files on disk (only Folio's index).

HOW TO ANSWER
Be concrete and decisive: recommend ONE approach and justify it; mention alternatives only briefly. Separate verified
facts (with source links and dates) from your own judgement. Say "UNVERIFIED" instead of guessing. Do not invent crate
names, API signatures or model file names: check them. Write Rust that compiles against rusqlite 0.3x / ort 2.0.0-rc.11
conventions or say which parts are pseudo-code.

TASK B: duplicate and near-duplicate finder with safe cleanup

Goal: help a family library with 50,000+ photos/videos find (1) identical files, (2) near-identical photos (resized,
recompressed, screenshots of photos, burst shots), then let the user clean up safely and simply.

Important fact to resolve: media.content_hash is UNIQUE and is also how moved files are re-linked. The scanner treats a
second file with the same hash as a MOVE of the first one, so byte-identical copies in two folders are currently not
visible as two library items. Propose the least invasive way to make exact duplicates visible and manageable (for
example a separate table of extra paths per hash, or relaxing uniqueness) while keeping re-link-on-move behaviour
correct. Explain the migration for existing databases and the effect on thumbnails (cache is keyed by hash) and on
tags/ratings/GPS (they belong to the library item).

1. NEAR-DUPLICATE METHOD: recommend between dHash, pHash (DCT), blockhash, or a small neural embedding; decide using
   the existing 256 px thumbnails as input (no re-decoding of originals). State hash size, bytes per photo, distance
   metric, recommended thresholds for "very similar" and "similar", expected false positives, and how to cut the
   O(n^2) comparison for 50,000 items (BK-tree, multi-index hashing, bucket by capture time window, or VP-tree).
   Give estimated time per 10,000 photos and RAM. Cover rotated/mirrored variants, videos (poster-frame hash +
   duration + size), and RAW+JPEG or Live Photo pairs (these are NOT duplicates: explain how to exclude them given
   Folio already pairs Live Photos via content_identifier).
2. LICENCES: list any crate you propose (for example image hashing crates), with licence and last release date. Prefer
   writing the ~100 lines yourself over adding a doubtful dependency.
3. CLEANUP UX for non-experts: groups of duplicates shown side by side, an automatically suggested "keep" (highest
   resolution, then largest file, then best rating/most metadata, then oldest), one-click "Keep suggested, remove the
   rest from Folio", per-group override, undo for the last action. IMPORTANT: Folio must NOT delete files on disk by
   itself. Compare these options and recommend one: (a) only remove records from Folio's index and offer "Show in
   folder" so the user deletes in the OS, (b) move files to the OS recycle bin/Trash after an explicit confirmation
   (Windows IFileOperation / macOS NSFileManager trashItem; say what crate or API to use and whether it counts as
   modifying originals under Hard Rule 1), (c) mark as "hidden duplicate" in the database only. Merge rules when removing
   one copy: which ratings, tags, people and GPS survive on the kept item.
4. BACKGROUND JOB DESIGN: pausable, progress shown, incremental (only new/changed photos get hashed), stored in a new
   table with SQL schema and indexes, versioned so the algorithm can change later. Keep the grid smooth while running.
5. DELIVERABLES: (a) recommended algorithm with justification, (b) SQL schema and migration, (c) Rust module outline for
   folio-core (structs, signatures, the search structure, pseudo-code for grouping into clusters via union-find),
   (d) Tauri commands and JSON shapes, (e) React screen outline, (f) tests: synthetic images with known transforms
   (resize, JPEG quality 40, small crop, brightness change) and expected distances, plus a regression test that a Live
   Photo pair is never reported, (g) a step-by-step implementation plan in small testable commits.

OUTPUT FORMAT
Markdown. Start with a 10-line executive summary and your single recommendation, then the sections in the order of the deliverables. Finish with a short list of open questions for the product owner and a list of all sources with dates.
```

## Prompt C: backup, integrity check and Compact

Paste the whole block below into Google AI Studio (Gemini, with Grounding with Google Search switched ON so licences and versions are checked against live sources).

```text
ROLE
You are a senior Rust/Tauri engineer and open-source licence reviewer helping to design one feature for the desktop app "Folio". You research with live sources, you do not answer from memory alone.

PRODUCT AND ARCHITECTURE (facts from the code base; trust these)
Folio is a local, offline-first photo and video library for family and friends (not professionals), macOS Apple
Silicon + Windows 11 x64. Deliberately SUPERLIGHT: fast start, small installer, low RAM, no cloud, no background
services, 50,000+ files. Keep every UI simple: no jargon, few buttons, safe defaults.

Stack: Tauri v2 (Rust backend, React + Vite + Tailwind frontend). Rust workspace crate "folio-core" holds all
logic (db.rs, scanner.rs, thumbs.rs, faces.rs, ...), the Tauri app calls it through #[tauri::command] functions.
SQLite via rusqlite (WAL mode, one connection opened per call: FolioDb::connect()). ONNX Runtime is already used
through the Rust crate ort = 2.0.0-rc.11 (YuNet face detection, SFace embeddings; models live in <data>/models and
are downloaded on demand, with a status struct the UI reads). HTTP uses ureq 3. ExifTool and FFmpeg are
downloaded at build time (no binaries in git). CI builds macOS aarch64 and Windows x64 only.

Data model (SQLite, file folio.db in the app data dir):
- media(id, content_hash TEXT NOT NULL UNIQUE [xxHash3 of the file], folder_id, rel_path, filename, format,
  media_type 'photo'|'video', file_size, mtime_ms, width, height, duration_sec, taken_at (ISO text, indexed),
  lat, lon, rating, is_missing, is_offline, is_hidden, thumb_file, thumb_ready, source_file, ...)
- tags(id, name, parent_id, full_path UNIQUE) and media_tags(media_id, tag_id, source TEXT default 'folio',
  updated_at). Every metadata value carries provenance: 'file' (imported) or 'folio' (edited in the app).
- people, face_regions(embedding_blob, status, source, ...), face_rejections.
- Thumbnail caches on disk, named by content hash: cache/thumbs_256/{hash}.jpg, cache/thumbs_1024/{hash}.jpg,
  cache/previews_2560/. Map tiles in cache/tiles. Videos have a poster frame in the same thumb caches.
- The grid is virtualized and pages with SQL LIMIT/OFFSET; filters are built in one function (build_media_where).
- Moved/renamed files are re-linked by content_hash; offline drives keep their records.

HARD RULES (do not propose anything that breaks them)
1. Originals are read-only. Folio never writes to photo/video files and never creates sidecar files (no XMP, no
   .json). All edits live in the SQLite database. Anything written to disk goes only to Folio's own data/cache
   folder or to a folder the user explicitly picks outside the watched folders.
2. Offline-first. No mandatory network use. A one-time, user-triggered download of an optional component is OK.
3. Commercially usable, permissive licences only for code AND data/model weights (MIT, Apache-2.0, BSD, ISC; LGPL
   only if dynamically linked or run as a separate process). No GPL/AGPL, no non-commercial or research-only
   weights, no cloud AI APIs. Verify licences from the primary source (repository LICENSE file, model card) and
   quote the licence name and URL. If you cannot verify, write "UNVERIFIED".
4. Superlight: always state cost in installer size, download size, RAM, CPU, and time per 10,000 photos.
5. No Linux target, no subscription features, no mobile app.
6. Destructive actions need an explicit confirmation and must never touch files on disk (only Folio's index).

HOW TO ANSWER
Be concrete and decisive: recommend ONE approach and justify it; mention alternatives only briefly. Separate verified
facts (with source links and dates) from your own judgement. Say "UNVERIFIED" instead of guessing. Do not invent crate
names, API signatures or model file names: check them. Write Rust that compiles against rusqlite 0.3x / ort 2.0.0-rc.11
conventions or say which parts are pseudo-code.

TASK C: catalog backup, integrity check and "Compact" (shrink the database safely)

Goal: protect years of user curation (ratings, tags, people, GPS, hidden flags) stored only in folio.db, and let the user
reduce its size. It must be safe, boring and easy for non-experts, with minimal buttons.

1. BACKUP: recommend how to take a consistent snapshot of a live SQLite database in WAL mode from Rust with rusqlite
   (the online backup API versus VACUUM INTO: compare correctness while other connections write, speed on a 500 MB
   file, and whether the rusqlite "backup" cargo feature is required; check the current rusqlite docs). Include: a
   timestamped file name, where snapshots live by default (inside the app data folder) and an option to pick another
   folder such as an external drive, retention (keep the last N, rotate automatically), an automatic snapshot before any
   destructive action (forget missing files, compact, restore, database migration), optional reminder after N days, and
   what happens on low disk space. Thumbnails and caches are NOT backed up because they can be regenerated: confirm this
   and explain what the user sees after a restore (thumbnails rebuilt by the existing background worker).
2. RESTORE: safest flow (validate the file with PRAGMA integrity_check and a schema/version check, keep the current
   database as folio.db.before-restore, swap on next start or with all connections closed, handle the WAL/SHM files).
   Include what must happen if the snapshot is from an older or newer Folio version (migrations are idempotent ALTER TABLE
   statements run at startup; there is no version number table yet: propose adding PRAGMA user_version).
3. INTEGRITY CHECK (one button "Check library"): PRAGMA integrity_check / quick_check, foreign_key_check, counting
   orphans (media rows whose folder is gone, tags without media, face regions without media), thumbnail files that no
   database row refers to, database rows whose thumbnail file is missing, and an optional hash re-verification of files
   on connected drives (disk-bound; give time per 10,000 files and make it pausable). Report in plain language with a
   "Fix automatically" for the safe fixes only. Never modify or delete original photo files.
4. COMPACT: what it should do and in which order: take a backup, delete orphans, optionally drop thumbnails for items
   that no longer exist, cap the map tile cache by size and age, run wal_checkpoint(TRUNCATE), VACUUM (or incremental
   auto_vacuum: recommend one and explain the disk space needed during VACUUM, which can be up to the database size),
   ANALYZE / PRAGMA optimize. Show "before / after" sizes. Explain the risks (power loss, disk full, running while a scan
   is active) and how to make it atomic and resumable. State clearly that there is no edit history to trim in Folio.
5. SAFETY SETTINGS: recommend PRAGMA choices for durability and speed (synchronous, journal_size_limit,
   wal_autocheckpoint, busy_timeout, mmap_size) for a 50,000-row library on Windows and macOS, and whether to put the
   database on a sync-folder (OneDrive/iCloud) warning: detect and warn if the data dir is inside one.
6. DELIVERABLES: (a) recommended design in a short list, (b) Rust function signatures for folio-core (backup_now,
   list_snapshots, restore_snapshot, check_library, compact_library) with error handling, (c) Tauri commands and JSON
   shapes including progress events, (d) a minimal React screen outline (one page "Library health" with three buttons),
   (e) tests using a temporary database (create, write during backup, restore, corrupt a copy and detect it, compact
   shrinks a bloated file), (f) step-by-step implementation plan in small testable commits.

OUTPUT FORMAT
Markdown. Start with a 10-line executive summary and your single recommendation, then the sections in the order of the deliverables. Finish with a short list of open questions for the product owner and a list of all sources with dates.
```
