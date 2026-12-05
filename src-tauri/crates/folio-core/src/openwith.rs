//! "Open", "Open with" and "Show in folder" for library files.
//!
//! Folio itself never modifies photo files. Opening a file in an external editor hands the original
//! path to that program (arguments are passed directly, never through a shell), and whatever that
//! editor does is outside Folio's control.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Special app id on Windows: show the system "Open with" chooser.
pub const CHOOSE_APP_ID: &str = "__choose__";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct InstalledApp {
    pub name: String,
    /// Full path of the `.app` bundle (macOS) or `.exe` (Windows).
    pub id: String,
}

const KNOWN_APP_HINTS: &[&str] = &[
    "photoshop",
    "lightroom",
    "photocraft",
    "lightcraft",
    "affinity photo",
    "pixelmator",
    "capture one",
    "gimp",
    "dxo",
    "luminar",
    "acdsee",
    "paint.net",
    "irfanview",
    "xnview",
    "darktable",
    "rawtherapee",
    "topaz",
    "on1",
];

/// True for photo-editing / viewing apps worth listing in the "Open with" menu.
pub fn is_known_photo_app(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "photos" || n == "preview" || KNOWN_APP_HINTS.iter().any(|h| n.contains(h))
}

/// An app id must be an existing `.app` bundle (macOS) or `.exe` (Windows), or the chooser marker.
pub fn validate_app_id(id: &str) -> Result<(), String> {
    if id == CHOOSE_APP_ID {
        return if cfg!(windows) {
            Ok(())
        } else {
            Err("The app chooser is only available on Windows".into())
        };
    }
    let p = Path::new(id);
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        if ext == "app" && p.is_dir() {
            return Ok(());
        }
    } else if ext == "exe" && p.is_file() {
        return Ok(());
    } else if !cfg!(windows) && p.is_file() {
        return Ok(());
    }
    Err(format!("'{}' is not a valid application", id))
}

#[cfg(target_os = "macos")]
pub fn list_installed_apps() -> Vec<InstalledApp> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    let mut out: Vec<InstalledApp> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().map(|x| x == "app").unwrap_or(false) {
                let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if is_known_photo_app(&name) && !out.iter().any(|a| a.name == name) {
                    out.push(InstalledApp { name, id: path.to_string_lossy().to_string() });
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[cfg(windows)]
pub fn list_installed_apps() -> Vec<InstalledApp> {
    const EXE_HINTS: &[&str] = &[
        "photoshop", "lightroom", "photo", "gimp", "paintdotnet", "i_view", "xnview", "acdsee",
        "darktable", "rawtherapee", "captureone", "dxo", "pixelmator", "photocraft", "lightcraft",
    ];
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(v) = std::env::var_os(var) {
            roots.push(PathBuf::from(v));
        }
    }
    if let Some(v) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(v).join("Programs"));
    }
    let mut out: Vec<InstalledApp> = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for vendor in rd.flatten() {
            let vendor_path = vendor.path();
            if !vendor_path.is_dir() {
                continue;
            }
            let vendor_name = vendor.file_name().to_string_lossy().to_string();
            // Adobe / Affinity / ACD Systems keep apps one level deeper; others are the app dir itself.
            let candidates: Vec<PathBuf> = if is_known_photo_app(&vendor_name)
                || ["adobe", "affinity", "acd systems"].contains(&vendor_name.to_ascii_lowercase().as_str())
            {
                walkdir::WalkDir::new(&vendor_path)
                    .max_depth(2)
                    .into_iter()
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_file())
                    .map(|e| e.into_path())
                    .collect()
            } else {
                Vec::new()
            };
            for exe in candidates {
                let is_exe = exe.extension().map(|x| x.eq_ignore_ascii_case("exe")).unwrap_or(false);
                let stem = exe.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if is_exe
                    && EXE_HINTS.iter().any(|h| stem.starts_with(h))
                    && !stem.contains("uninst")
                    && !stem.contains("update")
                {
                    let parent_name = exe
                        .parent()
                        .and_then(|p| p.file_name())
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let name = if is_known_photo_app(&parent_name) { parent_name } else { vendor_name.clone() };
                    let id = exe.to_string_lossy().to_string();
                    if !out.iter().any(|a| a.id == id) {
                        out.push(InstalledApp { name, id });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn list_installed_apps() -> Vec<InstalledApp> {
    Vec::new()
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

/// Open `path` with the OS default app, or with `app` (an id from [`list_installed_apps`], a
/// user-picked app, or [`CHOOSE_APP_ID`] on Windows).
pub fn open_path(path: &Path, app: Option<&str>) -> Result<(), String> {
    if !path.is_file() {
        return Err("The file is offline or missing".into());
    }
    if let Some(a) = app {
        validate_app_id(a)?;
    }
    let spawned = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        if let Some(a) = app {
            c.arg("-a").arg(a);
        }
        c.arg(path);
        c.spawn()
    } else if cfg!(windows) {
        match app {
            None => quiet(Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(path)).spawn(),
            Some(CHOOSE_APP_ID) => quiet(Command::new("rundll32").arg("shell32.dll,OpenAs_RunDLL").arg(path)).spawn(),
            Some(exe) => quiet(Command::new(exe).arg(path)).spawn(),
        }
    } else {
        Command::new("xdg-open").arg(path).spawn()
    };
    spawned.map(|_| ()).map_err(|e| format!("Could not open the file: {}", e))
}

/// Show `path` selected in Finder / Explorer.
pub fn reveal_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err("The file is offline or missing".into());
    }
    let spawned = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(path).spawn()
    } else if cfg!(windows) {
        quiet(Command::new("explorer.exe").arg(format!("/select,{}", path.display()))).spawn()
    } else {
        Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()
    };
    spawned.map(|_| ()).map_err(|e| format!("Could not open the folder: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_photo_apps_only() {
        for n in ["Adobe Photoshop 2025", "Adobe Lightroom Classic", "Affinity Photo 2", "Photos", "Preview", "Pixelmator Pro", "PhotoCraft", "Lightcraft"] {
            assert!(is_known_photo_app(n), "{n}");
        }
        for n in ["Safari", "Calculator", "Terminal", "Mail"] {
            assert!(!is_known_photo_app(n), "{n}");
        }
    }

    #[test]
    fn app_id_validation_rejects_arbitrary_paths() {
        assert!(validate_app_id("").is_err());
        assert!(validate_app_id("/definitely/not/an/app.app").is_err());
        assert!(validate_app_id("C:\\nope\\missing.exe").is_err());
        assert!(validate_app_id("rm -rf /").is_err());
        assert_eq!(validate_app_id(CHOOSE_APP_ID).is_ok(), cfg!(windows));
    }

    #[test]
    fn open_and_reveal_refuse_missing_files() {
        let missing = std::env::temp_dir().join("folio_definitely_missing_file.jpg");
        assert!(open_path(&missing, None).is_err());
        assert!(reveal_path(&missing).is_err());
    }
}
