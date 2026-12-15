//! One running instance: a lock file in the temp dir.
//! A lock is stale when its process no longer runs.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

pub struct LockFile {
    path: PathBuf,
}

pub fn lock_path() -> PathBuf {
    std::env::temp_dir().join("gmail-notifier.lock")
}

fn exe_name(pid: u32) -> Option<String> {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    Some(exe.file_name()?.to_string_lossy().into_owned())
}

fn is_stale(path: &PathBuf) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let mut lines = text.lines();
    let Some(pid) = lines.next().and_then(|l| l.trim().parse::<u32>().ok()) else {
        return true;
    };
    if !PathBuf::from(format!("/proc/{pid}")).exists() {
        return true;
    }
    // The pid was reused by another program.
    match (
        lines.next().map(str::trim).filter(|n| !n.is_empty()),
        exe_name(pid),
    ) {
        (Some(want), Some(have)) => want != have,
        _ => false,
    }
}

impl LockFile {
    pub fn try_lock() -> Option<LockFile> {
        let path = lock_path();
        for _ in 0..2 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut f) => {
                    let pid = std::process::id();
                    let name = exe_name(pid).unwrap_or_default();
                    let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
                    let _ = write!(f, "{pid}\n{name}\n{}\n", host.trim());
                    return Some(LockFile { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && is_stale(&path) => {
                    let _ = fs::remove_file(&path);
                }
                Err(_) => return None,
            }
        }
        None
    }

    /// Removes the lock file of another process ("Force Start").
    pub fn force_remove() {
        let _ = fs::remove_file(lock_path());
    }

    pub fn release(&self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Drop for LockFile {
    fn drop(&mut self) {
        self.release();
    }
}
