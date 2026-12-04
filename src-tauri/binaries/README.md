# ExifTool Sidecar Binaries

Tauri v2 bundles external sidecar executables placed in this folder following the target-triple naming convention:

- **Windows 11 (x64)**: `exiftool-x86_64-pc-windows-msvc.exe` (and the accompanying `exiftool_files/` directory from Phil Harvey's official Windows 64-bit ExifTool zip placed alongside the executable).
- **macOS (Apple Silicon)**: `exiftool-aarch64-apple-darwin` (plus `lib/` directory from the official ExifTool distribution, or a thin shell wrapper invoking the bundled Perl script / Homebrew `/opt/homebrew/bin/exiftool`).
- **macOS (Intel)**: `exiftool-x86_64-apple-darwin`.
- **Linux (x64)**: `exiftool-x86_64-unknown-linux-gnu`.

See `README.md` at the repository root for exact one-command download/setup scripts on macOS and Windows 11.
At runtime, Folio checks:
1. The bundled sidecar executable next to the Folio binary,
2. `FOLIO_EXIFTOOL_PATH` environment variable,
3. System `PATH` (`exiftool`, `/opt/homebrew/bin/exiftool`, `/usr/local/bin/exiftool`).
