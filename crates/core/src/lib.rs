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
    /// Where the app lives on the web; `HOMEPAGE_URL` of `packaging/package.env`.
    pub const HOMEPAGE: &str = "https://marcosfarias.dev/usbguard-gui";
    /// Where a bug is reported; `BUGTRACKER_URL` of `packaging/package.env`.
    pub const BUG_ADDRESS: &str = "https://marcosfarias.dev/usbguard-gui/issues";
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
            include_str!("../../../packaging/dev.marcosfarias.UsbguardGui.metainfo.xml");
        let public = env
            .lines()
            .find_map(|line| line.strip_prefix("PUBLIC_URL="))
            .expect("PUBLIC_URL");
        assert_eq!(about::HOMEPAGE, public);
        assert_eq!(about::BUG_ADDRESS, format!("{public}/issues"));
        assert!(env.contains(&format!("<{}>", about::AUTHOR_EMAIL)));
        assert!(metainfo.contains(&format!("<name>{}</name>", about::AUTHOR)));
        assert!(metainfo.contains(&format!("<name>{}</name>", about::TITLE)));
    }
}
