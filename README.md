# Folio — Local Offline Photo & Video Library (Tauri v2 + Rust + SQLite)

Folio is a lightweight, strictly offline, read-only desktop manager for personal photo and video archives (`JPG`, `HEIC`, `MP4`).

- **Strictly read-only**: Folio never modifies, moves, renames, or writes sidecars next to your media files.
- **Single local SQLite database (WAL mode)**: Stores all metadata, hierarchical tags, ratings, GPS overrides, and face regions in the OS app data directory (`folio.db`), with thumbnails and map tiles cached in the OS app cache directory.
- **Fast incremental scanning**: Uses `walkdir` + `rayon` + `xxHash3` (first 1 MB + last 1 MB + file size) to skip unchanged files via `mtime + size`, re-link moved/renamed files by hash, and extract metadata in batches via a persistent **ExifTool** sidecar (`-stay_open True -json -G -n -struct`).
- **Offline drive support**: Disconnected external drives or NAS shares are marked offline while preserving all metadata, tags, ratings, and cached previews. Records are only deleted when you explicitly purge offline files.

---

## Prerequisites

1. **Node.js 20+** (clean `npm install` — no `--legacy-peer-deps` required)
2. **Rust toolchain** via [rustup](https://rustup.rs/) (`rustc` 1.80+ and `cargo`)
3. **ExifTool** (Phil Harvey, [exiftool.org](https://exiftool.org/)) bundled into `src-tauri/binaries/` or installed in `PATH`
4. *(Optional)* **FFmpeg** in `PATH` for MP4 video frame thumbnails (and HEIC decoding on Windows; macOS uses built-in `sips`)

---

## Build Steps — macOS (Apple Silicon & Intel)

### 1. Install toolchain & dependencies
```bash
# Xcode Command Line Tools (provides clang + macOS SDK)
xcode-select --install

# Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# ExifTool (and optional FFmpeg for MP4 thumbnails)
brew install exiftool ffmpeg

# Clean Node dependency install
npm install
```

### 2. Place the ExifTool sidecar for Tauri bundling
Tauri v2 requires `src-tauri/binaries/exiftool-<target-triple>` before `tauri build` / `tauri dev`:

```bash
TRIPLE=$(rustc -vV | awk '/host:/ { print $2 }')
mkdir -p src-tauri/binaries

# Option A: Thin wrapper invoking Homebrew/system exiftool (smallest bundle)
cat << 'EOF' > "src-tauri/binaries/exiftool-${TRIPLE}"
#!/bin/sh
exec /opt/homebrew/bin/exiftool "$@"
EOF
chmod +x "src-tauri/binaries/exiftool-${TRIPLE}"

# Option B (self-contained app bundle): download Phil Harvey's Image-ExifTool tarball
# and copy the `exiftool` script to src-tauri/binaries/exiftool-${TRIPLE}
# along with its `lib/` folder into the app Resources directory.
```

*(Note: on Intel Macs replace `/opt/homebrew/bin/exiftool` with `/usr/local/bin/exiftool`.)*

### 3. Run or build the macOS `.app` / `.dmg`
```bash
# Development mode (hot Vite UI + native WKWebView + Rust backend)
npm run tauri:dev

# Release build (.app and .dmg in src-tauri/target/release/bundle/)
npm run tauri:build
```

---

## Build Steps — Windows 11 (x64)

### 1. Install toolchain & dependencies
1. Install **Visual Studio Build Tools 2022** with the **"Desktop development with C++"** workload (includes MSVC + Windows 11 SDK).
2. Install **Rust** from [rustup.rs](https://rustup.rs/) (choose the default `x86_64-pc-windows-msvc` toolchain).
3. Install **Node.js 20 LTS** (Windows 11 already includes Microsoft Edge WebView2 Runtime).
4. *(Optional)* Install FFmpeg for MP4/HEIC thumbnails:
   ```powershell
   winget install Gyan.FFmpeg
   ```
5. Install frontend packages cleanly (no flags needed):
   ```powershell
   npm install
   ```

### 2. Download & place the official ExifTool Windows 64-bit sidecar
```powershell
New-Item -ItemType Directory -Force -Path src-tauri\binaries | Out-Null

# Download Phil Harvey's official Windows 64-bit ExifTool zip from https://exiftool.org/
# Extract it, then copy exiftool(-k).exe -> src-tauri\binaries\exiftool-x86_64-pc-windows-msvc.exe
# and copy the extracted exiftool_files\ folder into src-tauri\binaries\exiftool_files\
# (and into src-tauri\target\release\exiftool_files\ next to the built exe, or add exiftool.exe to PATH).
```

### 3. Run or build the Windows `.msi` / `.exe` (NSIS) installer
```powershell
# Development mode
npm run tauri:dev

# Release installers (in src-tauri\target\release\bundle\msi\ and ...\nsis\)
npm run tauri:build
```

---

## Running the Rust Core Unit Tests & CLI Scanner Benchmark

The pure Rust indexing/database engine lives in `src-tauri/crates/folio-core` and can be tested and benchmarked directly from the command line without launching the GUI:

```bash
# Run Rust unit tests (xxHash3, ExifTool JSON parser, offline drive retention, move re-linking)
cargo test --manifest-path src-tauri/Cargo.toml -p folio-core

# Run Frontend pure logic tests
npm test

# Benchmark indexing a real folder of photos/videos
cargo run --release --manifest-path src-tauri/Cargo.toml -p folio-core --bin folio-scan-bench -- /path/to/your/photos
```

See `BENCHMARK_5000.log` for a real recorded indexing run across 5,020 genuine media files with ExifTool metadata, hierarchical tags, ratings, and named MWG-RS + Microsoft Photo face regions, and see `THIRD_PARTY.md` for full license attributions.
