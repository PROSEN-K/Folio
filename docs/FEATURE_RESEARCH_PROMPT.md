# Prompt for GPT / Gemini: what should Folio add next (while staying superlight)?

Copy everything inside the block below into GPT or Gemini (use a model with web browsing / deep research
turned on, because competitor feature sets change often).

```text
ROLE
You are a senior product analyst for desktop photo and video management software (DAM = digital asset
management). Research thoroughly and answer with evidence, not from memory alone.

CONTEXT: THE PRODUCT ("Folio")
Folio is a local, offline-first photo and video library for macOS (Apple Silicon) and Windows 11 (x64).
Stack: Tauri v2, Rust, SQLite, React. It is deliberately SUPERLIGHT: fast startup, small installer,
low RAM, handles tens of thousands of files, no cloud account, no background services.

HARD RULES (do not suggest anything that breaks these)
1. Originals are read-only. Folio never writes to photo/video files and never creates sidecar files
   (no XMP, no .json). All edits (ratings, tags, GPS, people) live in Folio's SQLite database only.
2. Offline-first. No mandatory network use. Optional, user-triggered lookups are acceptable
   (currently: OpenStreetMap map tiles and Nominatim address search).
3. Commercially usable, permissive licences only (MIT, Apache-2.0, BSD, ISC, LGPL if dynamically
   linked or run as a separate process). No AGPL/GPL code inside the app. No cloud AI APIs.
4. Superlight: anything proposed must say what it costs in installer size, RAM, CPU, and indexing time.
5. No Linux target. No subscription features. No mobile app.

CURRENT FEATURES (as of this prompt)
Library and import
- Add one or more watched folders (including external drives). Incremental rescans; filesystem watcher.
- Drive offline vs file missing are different states; offline drives never lose their records.
- Moved or renamed files are re-linked automatically by content hash (xxHash3).
- Metadata import through ExifTool: capture date with time-zone offset, camera/lens/exposure,
  orientation, video rotation, GPS (incl. QuickTime ISO 6709), star rating, hierarchical tags
  (Lightroom and digiKam styles), IPTC/XMP keywords, and face regions (MWG-RS and Microsoft Photo).
- Live Photos (still + MOV pairing), Samsung/Google Motion Photos (embedded video), HEIC, HEVC/HDR
  video previews, PNG screenshots, filename-date fallback.
- 256 px and 1024 px thumbnail caches, 2560 px full previews, orientation-correct.
Browse and organise
- Virtual (windowed) grid for very large libraries, filters, multi-select, bulk actions.
- Star ratings, hierarchical tag manager, merge/rename/delete tags, slideshow (photos + videos).
- Right-click menu: View, Open, Open with (detected editors), Show in folder, Copy/Paste/Assign GPS.
Places
- Map view with clustered markers and cached OpenStreetMap tiles (works offline for visited areas).
- GPS assignment: click on a large map, address search, reverse place name, copy GPS from one photo and
  paste to one or many, remove GPS. Edits are stored in the database only.
People
- Fully offline face detection (YuNet) and recognition (SFace) via ONNX Runtime.
- Imported face tags seed the people list; imported tags always win over detections (IoU > 0.5).
- Suggestions, confirm/reject with persistent rejection memory, clustering of unknown faces,
  name a whole cluster at once, pause/resume scan with progress, never re-scans scanned photos.
Provenance
- Each rating/GPS/tag is marked as coming from the file or from Folio, with timestamps.

NOT PRESENT YET (candidates, do not assume they are wanted)
Duplicate/similar-photo detection, search by text, albums/collections, smart albums, RAW development,
non-destructive editing, export/share, metadata write-back (forbidden by rule 1, but see Q5),
auto-tagging of scenes/objects, video trimming, calendar/timeline view, backup/verification tools,
import from other DAMs (digiKam, Lightroom, Apple Photos, Google Takeout).

TASKS
1. Research the CURRENT feature sets (state the version/date you used and cite sources) of:
   ACDSee Photo Studio, Apple Photos (macOS), Google Photos, digiKam, Adobe Lightroom Classic,
   Mylio Photos, XnView MP, Immich (as a reference only; do not copy AGPL code), PhotoPrism (reference
   only), and any other widely used DAM you think is relevant.
2. Build a comparison table: rows = feature areas (import, metadata, search, organisation, people/faces,
   places/maps, duplicates, video, RAW, editing, export/sharing, backup/safety, performance,
   privacy, price), columns = Folio plus each competitor. Mark each cell: yes / partial / no, with a
   short note. Be honest where Folio is behind or ahead.
3. Identify the 15 highest-value gaps for a user who has 50,000+ mixed photos and videos (family
   library, phone + camera + scans) and wants speed and privacy. For each gap give:
   - what it is and which competitors do it well (with links),
   - why it matters to this user,
   - a minimal "superlight" implementation (algorithms, libraries with licences, data stored),
   - estimated cost: installer size, RAM, indexing time per 10,000 photos,
   - risk or legal issue (licences, patents, privacy),
   - effort: S / M / L,
   - whether it respects the HARD RULES, and if not, a compliant alternative.
4. Rank the 15 gaps in a roadmap: "next 3 releases", "later", "never (conflicts with philosophy)".
5. Specific questions to answer:
   Q1. Duplicate and near-duplicate detection: best lightweight method (perceptual hash vs embeddings)?
   Q2. Natural-language / text search over a library without cloud AI: is a small local CLIP-style model
       worth the size, and which models have licences allowing commercial use?
   Q3. What do users of digiKam and ACDSee complain about most that a lighter app could fix?
   Q4. Which import-from-other-DAM paths (digiKam DB, Lightroom catalog, Apple Photos library,
       Google Takeout JSON) give the most value, and how hard is each?
   Q5. Since Folio must never write to originals: how do competitors handle "sidecar vs database"
       trade-offs, what do users lose, and is an OPTIONAL, explicit export (for example a one-click
       "write my edits to a copy" or "export XMP to a separate folder") compatible with the rules?
   Q6. Which features would make Folio a credible replacement for a family's Apple Photos / Google
       Photos library without any cloud?
6. Finish with a one-page summary: top 5 recommendations, top 3 things NOT to build, and 3 risks.

OUTPUT FORMAT
Markdown. Start with the one-page summary, then the comparison table, then the 15 gaps, then the roadmap,
then answers to Q1-Q6, then a list of all sources with dates. Separate verified facts (with a source)
from your own judgement, and say "unverified" where you could not confirm something.
```

## Tips for using the result

- Paste the answer back into a Folio session and ask for the roadmap to be turned into tracked tasks.
- Re-run with a different model and compare; keep only recommendations that both agree on or that cite
  concrete sources.
- Check any suggested library's licence yourself before adopting it.
