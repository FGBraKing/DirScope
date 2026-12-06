//! Logging setup: writes only to a file in the data directory, without polluting stdout or stderr.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use tracing_subscriber::fmt::MakeWriter;

/// Maximum size of the active log file; older records are kept in one backup.
const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;

/// Log file path.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("dirscope.log")
}

/// Initializes logging. `--verbose` enables DEBUG; otherwise only INFO and above are recorded.
///
/// Gives up silently if the file cannot be opened: logging must not make the CLI unusable. The subscriber can be installed only once;
/// repeated calls (from tests or multiple entry points in one process) keep the first installation.
pub fn init(data_dir: &Path, verbose: bool) {
    let path = path(data_dir);
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(writer) = RotatingFile::open(path, MAX_LOG_BYTES) else {
        return;
    };
    let level = if verbose {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    let _ = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_ansi(false)
        .with_writer(writer)
        .try_init();
}

/// Append-only writer that moves the current log to one backup before it can grow past the limit.
struct RotatingFile {
    path: PathBuf,
    backup: PathBuf,
    max_bytes: u64,
    file: Mutex<File>,
}

impl RotatingFile {
    fn open(path: PathBuf, max_bytes: u64) -> io::Result<Self> {
        let backup = path.with_extension("log.1");
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            path,
            backup,
            max_bytes,
            file: Mutex::new(file),
        })
    }

    /// Rotation is best effort: if it fails, keep writing to the existing file rather than losing
    /// records. A lock file serializes rotation across processes sharing the data directory.
    fn rotate(&self, file: &mut File) {
        let lock_path = self.path.with_extension("log.lock");
        let Ok(lock) = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)
        else {
            return;
        };
        if lock.try_lock().is_err() {
            return;
        }
        if std::fs::rename(&self.path, &self.backup).is_err() {
            return;
        }
        match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            Ok(reopened) => *file = reopened,
            Err(_) => {
                // Restore the old active file: never keep writing to a renamed descriptor.
                let _ = std::fs::rename(&self.backup, &self.path);
            }
        }
    }
}

impl<'a> MakeWriter<'a> for RotatingFile {
    type Writer = LogWriter<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        let mut file = self
            .file
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if file
            .metadata()
            .is_ok_and(|metadata| metadata.len() >= self.max_bytes)
        {
            self.rotate(&mut file);
        }
        LogWriter(file)
    }
}

/// Holds the file lock for one formatted log record.
struct LogWriter<'a>(MutexGuard<'a, File>);

impl io::Write for LogWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn log_rotates_at_limit_and_keeps_one_backup() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("logs")).expect("logs dir");
        let active = path(dir.path());
        let backup = active.with_extension("log.1");
        let writer = RotatingFile::open(active.clone(), 20).expect("writer");

        for line in [
            b"aaaaaaaaaa\n".as_slice(),
            b"bbbbbbbbbb\n".as_slice(),
            b"cccccccccc\n".as_slice(),
        ] {
            writer.make_writer().write_all(line).expect("write");
        }
        assert_eq!(
            std::fs::read_to_string(&active).expect("active log"),
            "cccccccccc\n"
        );
        assert_eq!(
            std::fs::read_to_string(&backup).expect("backup log"),
            "aaaaaaaaaa\nbbbbbbbbbb\n"
        );

        for line in [
            b"dddddddddd\n".as_slice(),
            b"eeeeeeeeee\n".as_slice(),
            b"ffffffffff\n".as_slice(),
            b"gggggggggg\n".as_slice(),
        ] {
            writer.make_writer().write_all(line).expect("write");
        }
        assert_eq!(
            std::fs::read_to_string(&active).expect("active log"),
            "gggggggggg\n"
        );
        assert_eq!(
            std::fs::read_to_string(&backup).expect("backup log"),
            "eeeeeeeeee\nffffffffff\n",
            "the previous backup must be replaced, not accumulated"
        );
        assert!(
            !active.with_extension("log.2").exists(),
            "only one backup is kept"
        );
    }
}
