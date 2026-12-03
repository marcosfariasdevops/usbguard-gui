//! Who the frontend is (ADR 0024): each frontend is its own desktop application, with its own app
//! id and its own XDG directories, and the session is started with them.

use usbguard_gui_core::store::Dirs;

/// A frontend's identity: its app id, which names the single instance and the desktop entry, its
/// program (the binary its package installs, which autostart starts), and the name of its
/// directories under the XDG base directories, which picks its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub app_id: &'static str,
    pub binary: &'static str,
    pub dir_name: &'static str,
}

impl Identity {
    /// This user's directories for the frontend, from the environment.
    #[must_use]
    pub fn dirs(&self) -> Dirs {
        Dirs::of(self.dir_name)
    }
}
