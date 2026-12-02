//! The machine's saved presets (ADR 0020), read through the helper and shared by the presets list,
//! the active preset and the rule editor, which each open [`Presets`] over them. They are read
//! the first time one is needed and again after every change made through the helper.

use std::sync::Mutex;
use std::time::Duration;

use usbguard_gui_core::daemon::Error;
use usbguard_gui_core::presets::{Presets, Saved, StoreError, presets_dir};
use usbguard_gui_core::protect;
use usbguard_gui_core::store::Problem;
use zbus::connection;

/// How long a call that never prompts may take before the store counts as unreadable.
const READ_TIMEOUT: Duration = Duration::from_secs(20);

/// What is known of the store.
#[derive(Clone, Debug)]
enum Known {
    /// No helper with a store: the files are the presets (ADR 0012).
    NoStore,
    Saved(Saved),
    /// There is a store, but its presets cannot be read now; why.
    Unreadable(String),
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn known() -> std::sync::MutexGuard<'static, Option<Known>> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    KNOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Reads the saved presets through the helper. Blocks: the first call may start the helper.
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

/// Reads the saved presets again; for a worker thread, after a change through the helper.
pub fn refresh() {
    let fresh = fetch();
    *known() = Some(fresh);
}

/// This user's presets over the saved ones, as they are known now (read first if they never were).
pub fn open() -> Presets {
    let current = known().clone();
    let current = current.unwrap_or_else(|| {
        let fresh = fetch();
        *known() = Some(fresh.clone());
        fresh
    });
    match current {
        Known::NoStore => Presets::open(presets_dir()),
        Known::Saved(saved) => Presets::open_with(presets_dir(), Some(saved)),
        Known::Unreadable(why) => Presets::open_unreadable(presets_dir(), Problem::Unreadable(why)),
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
