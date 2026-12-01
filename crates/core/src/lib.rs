//! The app's logic, with no Qt: everything here is tested with plain `cargo test`.

/// The app's identity, shared by the window, the desktop file and the settings.
pub mod about {
    pub const NAME: &str = "usbguard-gui";
    pub const TITLE: &str = "USBGuard";
    pub const APP_ID: &str = "dev.marcosfarias.UsbguardGui";
}
