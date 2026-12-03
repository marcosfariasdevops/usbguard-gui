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
pub mod text;

/// What every frontend says about the app. Each frontend's app id and directory name are its own
/// (ADR 0024), in the identity it starts the session with.
pub mod about {
    pub const NAME: &str = "usbguard-gui";
    pub const TITLE: &str = "USBGuard GUI";
    /// The release version packaging builds set (`APP_VERSION`, from `scripts/release/version.sh`); every other build is a dev one.
    pub const VERSION: &str = match option_env!("APP_VERSION") {
        Some(version) => version,
        None => "0.0.0-dev",
    };
    /// The author, as the metainfo's `<developer>` names them.
    pub const AUTHOR: &str = "Marcos Farias";
    /// The author's address, as the maintainer of `packaging/package.env`.
    pub const AUTHOR_EMAIL: &str = "contact@marcosfarias.dev";
    pub const COPYRIGHT: &str = "© 2026 Marcos Farias";
}

#[cfg(test)]
mod tests {
    use super::about;

    /// The About page says what the packages say.
    #[test]
    fn about_equals_the_packaging() {
        let env = include_str!("../../../packaging/package.env");
        let metainfo =
            include_str!("../../../packaging/dev.marcosfarias.UsbguardGui.Kde.metainfo.xml");
        assert!(env.contains(&format!("<{}>", about::AUTHOR_EMAIL)));
        assert!(metainfo.contains(&format!("<name>{}</name>", about::AUTHOR)));
        assert!(metainfo.contains(&format!("<name>{}</name>", about::TITLE)));
    }
}
