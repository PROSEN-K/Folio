# Third-Party Dependencies & License Attribution

Folio follows a strict permissive-licensing policy. **Zero code has been copied from AGPL projects** (such as Immich, PhotoPrism, or Photoview). All libraries, sidecars, and architectural references below use permissive or dynamically-invoked LGPL/Artistic licenses (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, BSL-1.0, ISC, CC0, LGPL-2.1+, or Perl Artistic).

---

## 1. Architectural Patterns Referenced (Design Ideas Only)

| Project | Repository | License | How Used |
| --- | --- | --- | --- |
| **Home Gallery** | `xemle/home-gallery` | **MIT** | Offline-drive retention pattern: unreachable storage roots keep SQLite metadata, tags, ratings, and cached preview thumbnails; moved files are re-linked by content hash; deletions happen only on explicit user action. |
| **LibrePhotos** | `LibrePhotos/librephotos` | **MIT** | High-level metadata ingestion architecture separating read-only media roots from local database + thumbnail cache. |

No source files were copied verbatim from either repository; all Rust and TypeScript code in Folio was authored directly against the mature libraries listed below.

---

## 2. External CLI / Sidecar Tools

| Tool | Source | License | Purpose |
| --- | --- | --- | --- |
| **ExifTool** (Phil Harvey) | `https://exiftool.org/` (CI downloads from official SourceForge release) | **Artistic License 1.0 / GPL-1.0-or-later** (dual-licensed under Perl's license; invoked as an external Tauri sidecar process, never statically linked, never committed to Git) | Persistent `-stay_open True -json -G -n -struct` batch metadata extraction: EXIF/QuickTime dates & timezone offsets, camera, lens, orientation, video rotation, ISO 6709 GPS, `XMP:Rating`, Lightroom (`XMP-lr:HierarchicalSubject`) & digiKam (`XMP-digiKam:TagsList`) hierarchical tags, IPTC/XMP keywords, MWG-RS (`RegionInfo`) and Microsoft Photo (`RegionInfoMP`) face regions, Apple `ContentIdentifier` (Live Photos), and Samsung Motion Photo XMP tags. |
| **FFmpeg / FFprobe** (Windows bundled fallback via `BtbN/FFmpeg-Builds` `win64-lgpl-shared`, or system install) | `https://ffmpeg.org/` & `https://github.com/BtbN/FFmpeg-Builds` | **LGPL-2.1-or-later** (shared/dynamic build — `.exe` + dynamically linked `.dll`s invoked as an external subprocess, strictly non-GPL/non-AGPL, never statically linked) | Video duration probing (`ffprobe`), 10%-duration poster frames, HDR-to-SDR tone-mapped thumbnails/previews, on-demand cached H.264 SDR video playback fallback, and HEIC decoding fallback on Windows (when Windows Imaging Component HEIF extensions are absent) and Linux. |

---

## 3. Rust Crates (`src-tauri/Cargo.toml` & `src-tauri/crates/folio-core/Cargo.toml`)

| Crate | Version | License | Purpose |
| --- | --- | --- | --- |
| `tauri` | `2` | **Apache-2.0 OR MIT** | Native desktop shell (WKWebView on macOS, WebView2 on Windows), IPC commands, custom `folio://` URI scheme protocol |
| `tauri-build` | `2` | **Apache-2.0 OR MIT** | Tauri v2 build-time code generation |
| `tauri-plugin-dialog` | `2` | **Apache-2.0 OR MIT** | Native OS folder picker dialog supporting any absolute local, external drive, or NAS path |
| `tauri-plugin-shell` | `2` | **Apache-2.0 OR MIT** | Tauri sidecar permission integration |
| `rusqlite` (`bundled`) | `0.32` | **MIT** (bundles SQLite 3, **Public Domain**) | Local single-file SQLite database in WAL mode |
| `xxhash-rust` (`xxh3`) | `0.8` | **BSL-1.0** | Fast read-only content hashing (`xxh3_64` of first 1 MB + last 1 MB + file size) for move/rename re-linking and cache keys |
| `notify` | `7` | **CC0-1.0** | Cross-platform live filesystem watcher (FSEvents on macOS, ReadDirectoryChangesW on Windows, inotify on Linux) |
| `walkdir` | `2` | **Unlicense OR MIT** | Fast recursive read-only directory traversal |
| `rayon` | `1` | **MIT OR Apache-2.0** | Work-stealing parallel thread pool (`CPU count - 1`) for hashing and background thumbnail generation |
| `image` | `0.25` | **MIT OR Apache-2.0** | Read-only JPEG/PNG decoding, EXIF orientation normalization, and cached 256px/1024px/2560px JPEG encoding |
| `windows` *(Windows target only)* | `0.58` | **MIT OR Apache-2.0** | Native Windows Imaging Component (WIC) COM bindings (`Win32_Graphics_Imaging`) for zero-dependency HEIC/HEIF decoding when Windows HEIF/HEVC extensions are installed |
| `serde` / `serde_json` | `1` | **MIT OR Apache-2.0** | Serialization for Tauri IPC commands and ExifTool JSON parsing |
| `chrono` | `0.4` | **MIT OR Apache-2.0** | UTC + timezone offset timestamp parsing and ISO-8601 formatting |
| `thiserror` | `2` | **MIT OR Apache-2.0** | Structured Rust error definitions |
| `urlencoding` | `2` | **MIT** | Safe URI path decoding in custom `folio://` protocol |

---

## 4. Frontend Packages (`package.json`)

| Package | License | Purpose |
| --- | --- | --- |
| `react` / `react-dom` (`19`) | **MIT** | UI component tree |
| `vite` / `@vitejs/plugin-react` | **MIT** | Frontend build toolchain |
| `tailwindcss` / `@tailwindcss/vite` | **MIT** | Styling |
| `@tauri-apps/api`, `@tauri-apps/cli`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-shell` | **Apache-2.0 OR MIT** | Tauri v2 JS bindings and build CLI |
| `leaflet` (`1.9`) | **BSD-2-Clause** | Interactive map view, mini-map, and GPS pin picker |
| `lucide-react` | **ISC** | Minimalist monochrome icons |
| `motion` | **MIT** | Lightweight transitions |
| `typescript`, `tsx` | **Apache-2.0** / **MIT** | Type checking and unit test runner |
