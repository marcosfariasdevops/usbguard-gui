//! One small file root alone owns, in a directory root alone owns (ADR 0025): the Helper's hold in
//! `/run/usbguard-gui` and its state in `/var/lib/usbguard-gui`.
//!
//! A directory that is a symbolic link, is not root's or is writable by group or others is refused
//! whole, as the preset store refuses one (ADR 0020); one that others can only read or enter is made
//! 0700 again. A missing directory is made, mode 0700: without systemd nothing else makes it. The
//! file is opened without following a link and must be a regular file owned by root that only root
//! can write, of at most [`MAX_BYTES`]; one that is not is unreadable. Writes go to a temporary file
//! in the same directory, flushed and renamed (ADR 0009).
//!
//! why: the file is reached by path, not with `openat` on a held directory, for the reason the
//! preset store gives: no one but root can swap a part of the path, and the directory is checked
//! before each use.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::daemon::{Error, Result, Unreadable};

/// The most a file of the Helper's may hold: far more than a hold with every device of a machine.
pub const MAX_BYTES: u64 = 64 * 1024;

/// Makes each write's temporary file name its own.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A file of the Helper's: `name` in `dir`, both to be owned by `owner` (root; the tests' own user).
#[derive(Clone, Debug)]
pub struct RootFile {
    dir: PathBuf,
    name: &'static str,
    owner: u32,
}

fn io_error(path: &Path, error: &io::Error) -> Error {
    Error::Other(format!("{}: {error}", path.display()))
}

fn unsafe_dir(path: &Path, why: &str) -> Error {
    Error::Refused(format!("{} {why}", path.display()))
}

impl RootFile {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>, name: &'static str, owner: u32) -> Self {
        Self {
            dir: dir.into(),
            name,
            owner,
        }
    }

    /// The file's path.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.join(self.name)
    }

    /// Whether the directory is there and safe, judged without following a link.
    fn safe_dir(&self) -> Result<bool> {
        let path = &self.dir;
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(io_error(path, &e)),
        };
        if meta.file_type().is_symlink() {
            return Err(unsafe_dir(path, "is a symbolic link"));
        }
        if !meta.is_dir() {
            return Err(unsafe_dir(path, "is not a directory"));
        }
        if meta.uid() != self.owner {
            return Err(unsafe_dir(path, "is not owned by root"));
        }
        if meta.mode() & 0o022 != 0 {
            return Err(unsafe_dir(path, "is writable by group or others"));
        }
        if meta.mode() & 0o077 != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| {
                unsafe_dir(
                    path,
                    &format!("is open to others and cannot be closed: {e}"),
                )
            })?;
        }
        Ok(true)
    }

    /// Makes the directory where it is missing, mode 0700.
    fn ensure(&self) -> Result<()> {
        if self.safe_dir()? {
            return Ok(());
        }
        match fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io_error(&self.dir, &e)),
        }
        if self.safe_dir()? {
            Ok(())
        } else {
            Err(Error::Other(format!("{} was not made", self.dir.display())))
        }
    }

    /// The file's text; `None` when there is no file (or no directory).
    ///
    /// # Errors
    /// [`Error::Refused`] for a directory that is not safe; [`Error::Unreadable`] for a file that
    /// is a link, not a regular file, not root's alone or too large; [`Error::Other`] when it
    /// cannot be read.
    pub fn read(&self) -> Result<Option<String>> {
        if !self.safe_dir()? {
            return Ok(None);
        }
        let path = self.path();
        let unreadable = |why: &str| {
            Error::Unreadable(Box::new(Unreadable {
                text: path.display().to_string(),
                why: why.to_owned(),
            }))
        };
        let file = match fs::OpenOptions::new()
            .read(true)
            // a FIFO would block the open; a link is not followed
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
                return Err(unreadable("it is a symbolic link"));
            }
            Err(e) => return Err(io_error(&path, &e)),
        };
        let meta = file.metadata().map_err(|e| io_error(&path, &e))?;
        if !meta.is_file() {
            return Err(unreadable("it is not a regular file"));
        }
        if meta.uid() != self.owner {
            return Err(unreadable("it is not owned by root"));
        }
        if meta.mode() & 0o022 != 0 {
            return Err(unreadable("it is writable by group or others"));
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| io_error(&path, &e))?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(unreadable("it is too large"));
        }
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| unreadable("it is not UTF-8"))
    }

    /// Writes `text`, mode 0600, through a temporary file that is flushed and renamed over the old
    /// one; makes the directory first when there is none.
    ///
    /// # Errors
    /// [`Error::Refused`] for a directory that is not safe; [`Error::Other`] when it cannot be
    /// written.
    pub fn write(&self, text: &str) -> Result<()> {
        self.ensure()?;
        let temp = self.dir.join(format!(
            ".{}.{}.{}.tmp",
            self.name,
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp)
            .map_err(|e| io_error(&temp, &e))?;
        let path = self.path();
        let written = (|| {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            fs::rename(&temp, &path)
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&temp);
            return Err(io_error(&path, &e));
        }
        // why: the file is replaced by now; a directory that cannot be synced does not undo that
        let _ = fs::File::open(&self.dir).and_then(|d| d.sync_all());
        Ok(())
    }

    /// Removes the file; one that is not there is fine.
    ///
    /// # Errors
    /// [`Error::Refused`] for a directory that is not safe; [`Error::Other`] when it cannot be
    /// removed.
    pub fn remove(&self) -> Result<()> {
        if !self.safe_dir()? {
            return Ok(());
        }
        let path = self.path();
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error(&path, &e)),
        }
    }
}
