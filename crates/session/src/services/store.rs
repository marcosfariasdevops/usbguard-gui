//! The Helper's preset store (ADR 0020) as the preset library reaches it. Every call blocks, so it
//! is made on a job's thread.

use std::time::Duration;

use usbguard_gui_core::daemon::Error;
use usbguard_gui_core::presets::Saved;
use usbguard_gui_core::protect;
use zbus::connection;

/// How long a call that never prompts may take before the store counts as unreadable.
const READ_TIMEOUT: Duration = Duration::from_secs(20);

/// The Helper's preset store. [`SystemStore`] is the real one.
pub trait SavedStore: Send + Sync {
    /// The saved presets: `ListPresets`, then `ReadPreset` for each; `None` when there is no store
    /// (no Helper, or one without these methods).
    ///
    /// # Errors
    /// The bus's and the Helper's, a refusal by polkit among them.
    fn read(&self) -> Result<Option<Saved>, Error>;

    /// Saves the draft `text` named `name` into the store (one password prompt) and returns its id
    /// there; `id` is empty for a preset never saved.
    ///
    /// # Errors
    /// As [`SavedStore::read`], and the store's refusals.
    fn save(&self, id: &str, name: &str, text: &str) -> Result<String, Error>;

    /// Renames a saved preset (one password prompt).
    ///
    /// # Errors
    /// As [`SavedStore::save`].
    fn rename(&self, id: &str, name: &str) -> Result<(), Error>;

    /// Deletes a saved preset, damaged or not (one password prompt).
    ///
    /// # Errors
    /// As [`SavedStore::save`].
    fn delete(&self, id: &str) -> Result<(), Error>;
}

/// The store of the Helper on the system bus: a connection for each call.
pub struct SystemStore;

/// A change through the Helper, on the system bus with no time limit: the password prompt waits
/// for the user.
fn through<T>(change: impl AsyncFnOnce(&zbus::Connection) -> Result<T, Error>) -> Result<T, Error> {
    futures_executor::block_on(async {
        let conn = zbus::Connection::system()
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        change(&conn).await
    })
}

impl SavedStore for SystemStore {
    fn read(&self) -> Result<Option<Saved>, Error> {
        futures_executor::block_on(async {
            let conn = connection::Builder::system()
                .method_timeout(READ_TIMEOUT)
                .build()
                .await
                .map_err(|e| Error::Other(e.to_string()))?;
            protect::saved_presets(&conn).await
        })
    }

    fn save(&self, id: &str, name: &str, text: &str) -> Result<String, Error> {
        through(async |conn| protect::save_preset_through(conn, id, name, text).await)
    }

    fn rename(&self, id: &str, name: &str) -> Result<(), Error> {
        through(async |conn| protect::rename_preset_through(conn, id, name).await)
    }

    fn delete(&self, id: &str) -> Result<(), Error> {
        through(async |conn| protect::delete_preset_through(conn, id).await)
    }
}
