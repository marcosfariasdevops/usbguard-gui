//! Typed proxies of what the protect module calls: the Helper's interface (ADR 0007), as the app
//! calls it, and systemd's manager, as the Helper calls it for the deadline of Paused (ADR 0025).
//!
//! What the flags say, method by method (the tests in `proxy_tests.rs` hold every method to them):
//!
//! - no `no_autostart`: the Helper is bus-activated, and a call starts it when it is not running;
//! - `allow_interactive_auth` on the calls that may prompt (`Pause`, `ApplyRules`,
//!   `ApplyPreset`, `SavePreset`, `RenamePreset`, `DeletePreset`) and on nothing else, so a
//!   call that should never prompt cannot (ADR 0019).
//!
//! The interfaces have no properties, so building a proxy sends nothing.

use std::collections::HashMap;

use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant, proxy};

use crate::daemon::{Result, wire};

#[proxy(
    interface = "dev.marcosfarias.UsbguardGui.Helper1",
    default_service = "dev.marcosfarias.UsbguardGui.Helper1",
    default_path = "/dev/marcosfarias/UsbguardGui/Helper1"
)]
pub(super) trait Helper {
    fn set_parameter(&self, name: &str, value: &str) -> zbus::Result<String>;

    fn block_device(&self, id: u32) -> zbus::Result<()>;

    #[zbus(allow_interactive_auth)]
    fn apply_rules(
        &self,
        label: &str,
        expected: &[String],
        target: &[String],
        other_inputs: u32,
        allow_lockout: bool,
    ) -> zbus::Result<(u32, u32, u32, Vec<u32>)>;

    #[zbus(allow_interactive_auth)]
    fn apply_preset(
        &self,
        id: &str,
        expected: &[String],
        target: &[String],
        other_inputs: u32,
        allow_lockout: bool,
    ) -> zbus::Result<(u32, u32, u32, Vec<u32>)>;

    fn read_state(&self) -> zbus::Result<HashMap<String, OwnedVariant>>;

    #[zbus(allow_interactive_auth)]
    fn pause(&self, minutes: u32) -> zbus::Result<u64>;

    fn check_paused(&self, logout: bool) -> zbus::Result<()>;

    fn end_paused(&self) -> zbus::Result<()>;

    fn lock_for_screen(&self) -> zbus::Result<()>;

    fn unlock_for_screen(&self) -> zbus::Result<()>;

    fn settle(&self) -> zbus::Result<()>;

    fn set_active_preset(&self, id: &str) -> zbus::Result<()>;

    fn list_presets(&self) -> zbus::Result<Vec<(String, String, u32, String)>>;

    fn read_preset(&self, id: &str) -> zbus::Result<(String, String)>;

    #[zbus(allow_interactive_auth)]
    fn save_preset(&self, id: &str, name: &str, rules: &str) -> zbus::Result<String>;

    #[zbus(allow_interactive_auth)]
    fn rename_preset(&self, id: &str, name: &str) -> zbus::Result<()>;

    #[zbus(allow_interactive_auth)]
    fn delete_preset(&self, id: &str) -> zbus::Result<()>;
}

/// The Helper on `conn`.
pub(super) async fn helper(conn: &Connection) -> Result<HelperProxy<'static>> {
    wire(HelperProxy::new(conn).await)
}

#[proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
pub(super) trait Manager {
    fn get_unit(&self, name: &str) -> zbus::Result<OwnedObjectPath>;

    fn stop_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;

    fn reset_failed_unit(&self, name: &str) -> zbus::Result<()>;

    fn start_transient_unit(
        &self,
        name: &str,
        mode: &str,
        properties: &[(&str, Variant<'_>)],
        aux: &[(&str, Vec<(&str, Variant<'_>)>)],
    ) -> zbus::Result<OwnedObjectPath>;
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
