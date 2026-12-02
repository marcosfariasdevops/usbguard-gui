//! The machine's saved presets (ADR 0020), read through the helper and shared by the presets list,
//! the active preset and the rule editor, which each open [`Presets`] over them. Nothing here reads
//! on the GUI thread: [`open`] gives what is known now (while the first read runs, a store with
//! nothing saved yet), and [`refresh`] reads on a worker thread, at start, after every change made
//! through the helper, and on a retry. A read that failed is not kept as the answer: the next
//! reload asks again.

use std::sync::Mutex;
use std::time::Duration;

use usbguard_gui_core::daemon::Error;
use usbguard_gui_core::presets::{Presets, Saved, StoreError, presets_dir};
use usbguard_gui_core::protect;
use usbguard_gui_core::store::state_path;
use zbus::connection;

/// How long a call that never prompts may take before the store counts as unreadable.
const READ_TIMEOUT: Duration = Duration::from_secs(20);

/// What is known of the store.
#[derive(Clone, Debug)]
enum Known {
    /// Not read yet: the first read is running.
    Loading,
    /// No helper with a store: the files are the presets (ADR 0012).
    NoStore,
    Saved(Saved),
    /// There is a store, but its presets could not be read; why.
    Unreadable(String),
}

static KNOWN: Mutex<Known> = Mutex::new(Known::Loading);
/// Held while a read runs: a second one waits for it, then reads again.
static READING: Mutex<()> = Mutex::new(());

fn known() -> std::sync::MutexGuard<'static, Known> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Reads the saved presets through the helper: `ListPresets`, then `ReadPreset` for each.
fn fetch() -> Known {
    let read = futures_executor::block_on(async {
        let conn = connection::Builder::system()
            .method_timeout(READ_TIMEOUT)
            .build()
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        protect::saved_presets(&conn).await
    });
    match read {
        Ok(None) => Known::NoStore,
        Ok(Some(saved)) => Known::Saved(saved),
        Err(error) => {
            log::warn!("the saved presets cannot be read: {error}");
            Known::Unreadable(error.to_string())
        }
    }
}

/// Reads the saved presets again. Blocks, so it runs on a worker thread. When another read is
/// running it waits for it and then reads again: a change made through the helper meanwhile is
/// in what it reads.
pub fn refresh() {
    // why: nothing panics while holding the lock; a poisoned one still only orders the reads
    let _reading = READING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let fresh = fetch();
    *known() = fresh;
}

/// Whether the store has to be read (again): never read, or the last read failed.
pub fn needs_read() -> bool {
    matches!(*known(), Known::Loading | Known::Unreadable(_))
}

/// What keeps the saved presets from being used now: `loading` while they are read, `unreadable`
/// (with why) when the read failed; empty when they are known.
pub fn problem() -> (&'static str, String) {
    match &*known() {
        Known::Loading => ("loading", String::new()),
        Known::Unreadable(why) => ("unreadable", why.clone()),
        Known::NoStore | Known::Saved(_) => ("", String::new()),
    }
}

/// This user's presets over the saved ones, as they are known now; never waits for the helper.
/// While the store is not known nothing is saved, so nothing can be applied or saved.
pub fn open() -> Presets {
    let current = known().clone();
    match current {
        Known::NoStore => Presets::open(presets_dir()),
        Known::Saved(saved) => Presets::open_with(presets_dir(), Some(saved), state_path()),
        Known::Loading | Known::Unreadable(_) => Presets::open_unknown(presets_dir(), state_path()),
    }
}

/// A change through the helper, on the system bus with no time limit: the password prompt waits
/// for the user. Blocks; for a worker thread.
fn through<T>(change: impl AsyncFnOnce(&zbus::Connection) -> Result<T, Error>) -> Result<T, Error> {
    futures_executor::block_on(async {
        let conn = zbus::Connection::system()
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        change(&conn).await
    })
}

/// Saves the draft `text` named `name` into the store (one password prompt) and returns its id
/// there; `id` is empty for a preset never saved.
pub fn save(id: &str, name: &str, text: &str) -> Result<String, Error> {
    through(async |conn| protect::save_preset_through(conn, id, name, text).await)
}

/// Renames a saved preset (one password prompt).
pub fn rename(id: &str, name: &str) -> Result<(), Error> {
    through(async |conn| protect::rename_preset_through(conn, id, name).await)
}

/// Deletes a saved preset, damaged or not (one password prompt).
pub fn delete(id: &str) -> Result<(), Error> {
    through(async |conn| protect::delete_preset_through(conn, id).await)
}

/// A stable name for the QML, and the words that go with it, for a change through the helper.
pub fn failure(error: &Error) -> (&'static str, String) {
    match error {
        Error::NotAuthorized => ("denied", String::new()),
        Error::NotRunning | Error::NotReady => ("noHelper", String::new()),
        Error::Refused(message) => {
            let key = StoreError::key_of(message);
            let detail = message
                .split_once(':')
                .map_or("", |(_, d)| d)
                .trim()
                .to_owned();
            (store_key(key), detail)
        }
        other => ("error", other.to_string()),
    }
}

/// The store's key as the QML knows it; `error` for one it does not.
fn store_key(key: &str) -> &'static str {
    const KEYS: [&str; 12] = [
        "unsafeStore",
        "unwritable",
        "invalidId",
        "notFound",
        "damaged",
        "emptyName",
        "invalidName",
        "nameTaken",
        "nameDiffers",
        "full",
        "invalidRules",
        "changed",
    ];
    KEYS.into_iter().find(|k| *k == key).unwrap_or("error")
}
