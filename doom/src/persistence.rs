//! Small crash-resistant persistence helpers. Writes go to a sibling temp file,
//! are flushed to disk, then atomically renamed over the destination.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("state");
    for _ in 0..16 {
        let n = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), n));
        let opened = OpenOptions::new().write(true).create_new(true).open(&temp);
        let mut file = match opened {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = (|| {
            #[cfg(unix)] {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            replace_file(&temp, path)?;
            if let Ok(dir) = OpenOptions::new().read(true).open(parent) {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if result.is_err() { let _ = fs::remove_file(&temp); }
        return result;
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists, "could not allocate a unique temporary file"))
}

#[cfg(not(windows))]
fn replace_file(temp: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(temp, destination)
}

// Windows rename does not replace an existing destination. Keep a recoverable
// sibling backup during replacement so a failed second rename can be rolled back.
#[cfg(windows)]
fn replace_file(temp: &Path, destination: &Path) -> std::io::Result<()> {
    if !destination.exists() { return fs::rename(temp, destination); }
    let backup = destination.with_extension(format!("opendoom-{}.bak", std::process::id()));
    if backup.exists() { fs::remove_file(&backup)?; }
    fs::rename(destination, &backup)?;
    match fs::rename(temp, destination) {
        Ok(()) => { let _ = fs::remove_file(backup); Ok(()) }
        Err(error) => {
            let _ = fs::rename(&backup, destination);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn atomic_write_replaces_complete_contents() {
        let root = std::env::temp_dir().join(format!("opendoom-persist-{}", std::process::id()));
        let _ = fs::create_dir_all(&root);
        let path = root.join("state.json");
        atomic_write(&path, b"first").unwrap();
        atomic_write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        let _ = fs::remove_dir_all(root);
    }
}
