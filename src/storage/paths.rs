use std::env;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const APP_DIR_NAME: &str = "TinyASR-FA";
/// Pre-fork (RU build) data dir name; migrated on first run (see below).
const LEGACY_APP_DIR_NAME: &str = "TinyASR Desktop";
static NEXT_TEMP_FILE: AtomicU64 = AtomicU64::new(0);
static MIGRATED: std::sync::Once = std::sync::Once::new();
static EFFECTIVE_DIR: std::sync::OnceLock<AppDirStatus> = std::sync::OnceLock::new();

/// Outcome of resolving the effective app data dir (see `ensure_app_data_dir`).
#[derive(Clone, Debug)]
pub struct AppDirStatus {
    /// Dir actually used for all app files (primary, or %TEMP% fallback).
    pub effective: PathBuf,
    /// APPDATA-based dir that would be used without fallback.
    pub primary: PathBuf,
    /// True when the primary dir could not be created and TEMP is used.
    pub used_fallback: bool,
    /// Why the primary failed (kind + message), for logging/UI.
    pub primary_error: Option<String>,
}

/// Returns the user data storage directory.
/// On Windows: `%APPDATA%\TinyASR-FA\`.
/// On macOS: `~/Library/Application Support/TinyASR-FA/`.
/// Never uses the executable file location.
pub fn app_data_dir() -> io::Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = env::var_os("APPDATA")
            .or_else(|| env::var_os("LOCALAPPDATA"))
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA is not set"))?;
        Ok(base.join(APP_DIR_NAME))
    }

    #[cfg(target_os = "macos")]
    {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        Ok(home
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME))
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        Ok(base.join(APP_DIR_NAME))
    }
}

fn legacy_app_data_dir() -> io::Result<PathBuf> {
    let current = app_data_dir()?;
    Ok(current
        .parent()
        .map(|p| p.join(LEGACY_APP_DIR_NAME))
        .unwrap_or(current))
}

/// Move legacy `TinyASR Desktop` data into `TinyASR-FA` (once per process).
/// Renames the whole old dir when the new one doesn't exist yet; otherwise
/// moves only files the new dir doesn't already have (never clobbers).
fn migrate_legacy_dir() {
    let (new_dir, old_dir) = match (app_data_dir(), legacy_app_data_dir()) {
        (Ok(n), Ok(o)) => (n, o),
        _ => return,
    };
    if !old_dir.is_dir() {
        return;
    }
    if !new_dir.exists() {
        // Fast path: wholesale rename.
        if fs::rename(&old_dir, &new_dir).is_ok() {
            return;
        }
    }
    let _ = fs::create_dir_all(&new_dir);
    move_missing(&old_dir, &new_dir);
}

fn move_missing(src: &Path, dst: &Path) {
    let Ok(entries) = fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            let _ = fs::create_dir_all(&to);
            move_missing(&from, &to);
        } else if !to.exists() {
            let _ = fs::rename(&from, &to);
        }
    }
}

/// Ensure the app data dir exists (fresh-machine safe) and migrate legacy
/// data. Call at startup before ANY write (config/history/log/checkpoint);
/// idempotent and cheap to repeat.
///
/// Resolution order: `%APPDATA%\TinyASR-FA`, then `%TEMP%\TinyASR-FA` if
/// creating/writing the primary fails (e.g. wrong-profile APPDATA when
/// launched elevated — suspect (a) in the bug report). The chosen dir is
/// cached and returned by every subsequent call (and by `app_data_dir_resolved`).
pub fn ensure_app_data_dir() -> io::Result<PathBuf> {
    if let Some(status) = EFFECTIVE_DIR.get() {
        return Ok(status.effective.clone());
    }
    MIGRATED.call_once(migrate_legacy_dir);
    let primary = app_data_dir()?;
    let status = match fs::create_dir_all(&primary) {
        Ok(()) => AppDirStatus {
            effective: primary.clone(),
            primary,
            used_fallback: false,
            primary_error: None,
        },
        Err(error) => {
            let fallback = temp_app_data_dir();
            let _ = fs::create_dir_all(&fallback);
            AppDirStatus {
                effective: fallback,
                primary,
                used_fallback: true,
                primary_error: Some(format!("{error}")),
            }
        }
    };
    let _ = EFFECTIVE_DIR.set(status);
    Ok(EFFECTIVE_DIR.get().unwrap().effective.clone())
}

/// `%TEMP%\TinyASR-FA` (fallback root when the APPDATA dir is unusable).
fn temp_app_data_dir() -> PathBuf {
    std::env::temp_dir().join(APP_DIR_NAME)
}

/// The effective dir chosen by `ensure_app_data_dir` (resolves lazily).
pub fn app_data_dir_status() -> AppDirStatus {
    let _ = ensure_app_data_dir();
    EFFECTIVE_DIR.get().unwrap().clone()
}

/// Effective app data dir (primary or TEMP fallback, already ensured).
pub fn app_data_dir_resolved() -> PathBuf {
    app_data_dir_status().effective
}

pub fn config_file_path() -> io::Result<PathBuf> {
    Ok(app_data_dir_resolved().join("config.json"))
}

pub fn history_file_path() -> io::Result<PathBuf> {
    Ok(app_data_dir_resolved().join("history.json"))
}

pub fn draft_file_path() -> io::Result<PathBuf> {
    Ok(app_data_dir_resolved().join("draft.json"))
}

pub fn log_file_path() -> io::Result<PathBuf> {
    Ok(app_data_dir_resolved().join("app.log"))
}

pub fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Atomically writes a file via a temporary file in the same directory.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Reuse the startup ensure: migrate + create the app dir first (on fresh
    // machines the parent may not exist yet and the first write would fail
    // with os error 5), then create the specific parent (e.g. Recordings/).
    let _ = ensure_app_data_dir();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let id = NEXT_TEMP_FILE.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{id}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("tinyasr_paths_{tag}_{nanos}"))
    }

    #[test]
    fn move_missing_never_clobbers_and_recurses() {
        let root = temp_root("move");
        let old = root.join("TinyASR Desktop");
        let new = root.join("TinyASR-FA");
        fs::create_dir_all(old.join("Recordings")).unwrap();
        fs::create_dir_all(new.join("Recordings")).unwrap();
        fs::write(old.join("config.json"), b"old").unwrap();
        fs::write(old.join("history.json"), b"hist").unwrap();
        fs::write(new.join("config.json"), b"new").unwrap();
        fs::write(old.join("Recordings").join("a.wav"), b"wav").unwrap();

        move_missing(&old, &new);

        assert_eq!(fs::read(new.join("config.json")).unwrap(), b"new");
        assert_eq!(fs::read(new.join("history.json")).unwrap(), b"hist");
        assert_eq!(
            fs::read(new.join("Recordings").join("a.wav")).unwrap(),
            b"wav"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn atomic_write_creates_missing_parent_dirs() {
        let root = temp_root("atomic");
        let target = root.join("TinyASR-FA").join("nested").join("config.json");
        atomic_write(&target, b"{}").expect("write into fresh dirs");
        assert_eq!(fs::read(&target).unwrap(), b"{}");
        let _ = fs::remove_dir_all(&root);
    }
}
