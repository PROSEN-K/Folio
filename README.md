# Folio — Local Offline Photo & Video Library (Tauri v2 + Rust + SQLite)

Folio is a lightweight, strictly offline, read-only desktop manager for personal photo and video archives (`JPG`, `HEIC`, `PNG`, `MP4`, `MOV`), including straight-from-phone iPhone and Samsung exports.

- **Strictly read-only**: Folio never modifies, moves, renames, or writes sidecars next to your media files.
- **Single local SQLite database (WAL mode)**: Stores all metadata, hierarchical tags, ratings, GPS overrides, and face regions in the OS app data directory (`folio.db`), with hash-keyed thumbnail/preview/map caches stored in `cache/` inside the app data directory.
- **HEIC everywhere**: Uses native macOS `sips`, native Windows Imaging Component (WIC via `windows` crate) with a bundled dynamic **LGPL FFmpeg** fallback, and serves on-demand cached **2560px quality-85 EXIF-oriented JPEG previews** to the full-size viewer via `folio://localhost/preview/<id>`.
- **Thumbnails & paging at scale**: Background `CPU count - 1` worker pool generates `256px` grid + `1024px` preview thumbnails (and 10%-duration video poster frames) without blocking the scan or UI, while the virtual grid pages directly from SQLite via `LIMIT/OFFSET`.
- **Phone-native formats**: Handles iPhone Live Photos (paired by `ContentIdentifier` or basename, played on hover/press), Samsung Motion Photos (read-only embedded MP4 extraction to cache), HEVC/HDR tone-mapped thumbnails + cached H.264 SDR playback fallback, EXIF/QuickTime rotation, UTC + capture timezone offsets, filename date fallbacks, and ISO 6709 video GPS.
- **Offline drives vs. missing files**: Disconnected drives stay marked **Offline** with browsable cached previews and editable metadata; files removed from online drives are flagged **Missing** with a dedicated filter and explicit `"Forget Missing Files"` confirmation dialog.

---

## Automated Desktop Builds (GitHub Actions)

`.github/workflows/build-desktop.yml` builds and packages Folio on both **macOS (`macos-latest`, arm64 `.dmg`)** and **Windows 11 (`windows-latest`, x64 `.msi` / NSIS)**. The workflow:
1. Runs `cargo test --manifest-path src-tauri/Cargo.toml -p folio-core` and `npm test`.
2. Downloads official **ExifTool** (and on Windows, **BtbN LGPL shared FFmpeg**) at build time — binaries are never committed to Git.
3. Builds the Tauri v2 desktop bundle and uploads `.dmg` and `.msi` installers as workflow artifacts.

---

## Prerequisites (Local Builds)

1. **Node.js 20+** (clean `npm install` — no `--legacy-peer-deps` required)
2. **Rust toolchain** via [rustup](https://rustup.rs/) (`rustc` 1.80+ and `cargo`)
3. **ExifTool** (Phil Harvey, [exiftool.org](https://exiftool.org/)) bundled into `src-tauri/binaries/` or installed in `PATH`
4. **FFmpeg / FFprobe** (LGPL shared build bundled into `src-tauri/resources/ffmpeg/` on Windows, or installed in `PATH`) for MP4/MOV duration, 10% poster frames, HDR tone-mapping, and HEIC/H.264 fallback

---

## Build Steps — macOS (Apple Silicon & Intel)

### 1. Install toolchain & dependencies
```bash
# Xcode Command Line Tools (provides clang + macOS SDK)
xcode-select --install

# Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# ExifTool & FFmpeg
brew install exiftool ffmpeg

# Clean Node dependency install
npm install
```

### 2. Place the ExifTool sidecar for Tauri bundling
```bash
TRIPLE=$(rustc -vV | awk '/host:/ { print $2 }')
mkdir -p src-tauri/binaries src-tauri/resources

cat << 'EOF' > "src-tauri/binaries/exiftool-${TRIPLE}"
#!/bin/sh
exec /opt/homebrew/bin/exiftool "$@"
EOF
chmod +x "src-tauri/binaries/exiftool-${TRIPLE}"
```
*(On Intel Macs replace `/opt/homebrew/bin/exiftool` with `/usr/local/bin/exiftool`, or bundle the standalone Image-ExifTool tarball as in `.github/workflows/build-desktop.yml`.)*

### 3. Run or build the macOS `.app` / `.dmg`
```bash
npm run tauri:dev
npm run tauri:build
```

---

## Build Steps — Windows 11 (x64)

### 1. Install toolchain & dependencies
1. Install **Visual Studio Build Tools 2022** with **"Desktop development with C++"** (MSVC + Windows 11 SDK).
2. Install **Rust** (`x86_64-pc-windows-msvc`) from [rustup.rs](https://rustup.rs/).
3. Install **Node.js 20 LTS** (Windows 11 includes Edge WebView2 Runtime).
4. Install frontend dependencies cleanly:
   ```powershell
   npm install
   ```

### 2. Place ExifTool sidecar & LGPL shared FFmpeg
1. Download the official Windows 64-bit ExifTool zip from [exiftool.org](https://exiftool.org/).
   - Copy `exiftool(-k).exe` to `src-tauri\binaries\exiftool-x86_64-pc-windows-msvc.exe`
   - Copy `exiftool_files\` to `src-tauri\resources\exiftool_files\`
2. Download the dynamic LGPL FFmpeg build (`ffmpeg-master-latest-win64-lgpl-shared.zip`) from [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases) and extract its `bin\` (`ffmpeg.exe`, `ffprobe.exe`, `*.dll`) into `src-tauri\resources\ffmpeg\`.

### 3. Run or build the Windows `.msi` / `.exe` installer
```powershell
npm run tauri:dev
npm run tauri:build
```

---

## Running Core Tests & 5,000-File Benchmark

```bash
# Rust core tests (xxHash3, ExifTool metadata, phone formats, offline vs missing, move re-linking)
cargo test --manifest-path src-tauri/Cargo.toml -p folio-core

# Frontend unit tests
npm test

# Benchmark indexing + background thumbnail pool + incremental rescan on a real folder
cargo run --release --manifest-path src-tauri/Cargo.toml -p folio-core --bin folio-scan-bench -- /path/to/your/photos
```

See `BENCHMARK_5000.log` for a recorded benchmark across 5,000+ real mixed files (including first scan time, CPU-1 thumbnail pool time, incremental rescan time, DB size, thumbnail cache size, and HEIC count), and `THIRD_PARTY.md` for complete license attributions.

## Proof

Verified by GitHub Actions run [47532874246](https://github.com/PROSEN-K/Folio/actions/runs/47532874246) on commit pushed to `main` (macOS arm64 and Windows x64, both green):

- `npm ci`, `tsc --noEmit` and the frontend unit tests pass (TypeScript pinned to 5.9).
- `cargo test -p folio-core` passes on both OSes: unit tests, the three integration tests (read-only scan with move/offline/missing handling, phone formats incl. Live Photo / Motion Photo / HEVC MOV / HEIC / PNG, face rejection + clustering + provenance) and four model-free face-logic tests (matching threshold, persisted rejection, unknown-face clustering, IoU > 0.5 imported-wins rule).
- `tauri build` succeeds and uploads installers as run artifacts: `folio-macos-arm64` (`.dmg`, `.app`) and `folio-windows-x64` (`.msi`, NSIS `-setup.exe`).
- Tests use small synthetic fixtures (`src-tauri/crates/folio-core/tests/fixtures/`, regenerated by `scripts/gen-fixtures.sh`). ExifTool and FFmpeg are downloaded at build time and are not committed.

## Honest status

- The installers were built by CI but have **not been installed or launched** by anyone yet. The UI, face-scan pause/resume and progress banner exist in the code but were not exercised at runtime.
- The ONNX face pipeline (YuNet + SFace) is **skipped in CI** because the models are not present there; detection accuracy is unmeasured (see the smoke-test note below).
- Test fixtures are synthetic (test patterns, hand-written metadata), not real phone photos. macOS HEIC orientation handling was verified only on a synthetic file.
- Installers are unsigned and not notarized; macOS Gatekeeper and Windows SmartScreen will warn.
- App icons were generated by a script (PNG-based `.ico`/`.icns`), not by `tauri icon`.
- `BENCHMARK_FACES.log` is a real run on one Windows PC over 25 mixed photos with no ground truth: it shows the pipeline runs end to end (about 12 photos/s, 28 faces found, 6 unknown clusters, rescan skips all 25) but says nothing about accuracy.
- `BENCHMARK_5000.log` predates this work and was not re-run here.
- Folio never writes to photo files and creates no sidecars; edits stay in the database. This is covered by the read-only assertions (mtime/hash unchanged) in the integration test for the scan path; other write paths were not audited here.
