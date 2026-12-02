//! The app's logic, with no Qt: everything here is tested with plain `cargo test`.

pub mod active;
pub mod activity;
pub mod apply;
pub mod connection;
pub mod daemon;
pub mod desktop;
pub mod devices;
pub mod editor;
pub mod first_run;
pub mod guard;
pub mod inputs;
pub mod keeper;
pub mod policy;
pub mod ports;
pub mod presets;
pub mod protect;
pub mod protection;
pub mod rule;
pub mod rules_view;
pub mod store;

/// The app's identity, shared by the window, the desktop file and the settings.
pub mod about {
    pub const NAME: &str = "usbguard-gui";
    pub const TITLE: &str = "USBGuard";
    pub const APP_ID: &str = "dev.marcosfarias.UsbguardGui";
    /// The release version packaging builds set (`APP_VERSION`, from `scripts/release/version.sh`); every other build is a dev one.
    pub const VERSION: &str = match option_env!("APP_VERSION") {
        Some(version) => version,
        None => "0.0.0-dev",
    };
}
