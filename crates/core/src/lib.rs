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
#[cfg(test)]
mod recorder;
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

    /// A value of `packaging/package.env`, unquoted.
    fn value<'a>(env: &'a str, key: &str) -> &'a str {
        let line = env
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
        line.unwrap_or_else(|| panic!("packaging/package.env has no {key}"))
            .trim_matches('"')
    }

    /// The About page says what the packages say: the maintainer of `packaging/package.env`, and
    /// the author and the title in the metainfo of every frontend `.standard.toml` lists, each with
    /// its own app id and desktop file (ADR 0024).
    #[test]
    fn about_equals_the_packaging() {
        let env = include_str!("../../../packaging/package.env");
        assert!(env.contains(&format!("<{}>", about::AUTHOR_EMAIL)));
        let packaging = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
        let standard = include_str!("../../../.standard.toml");
        let list = standard
            .lines()
            .find_map(|line| line.strip_prefix("frontends")?.split_once('['))
            .map_or("", |(_, list)| list.trim_end().trim_end_matches(']'));
        let frontends: Vec<_> = list
            .split(',')
            .map(|word| word.trim().trim_matches('"'))
            .filter(|word| !word.is_empty())
            .collect();
        assert_ne!(frontends.len(), 0, ".standard.toml lists no frontend");
        for frontend in frontends {
            let app_id = value(env, &format!("{}_APP_ID", frontend.to_uppercase()));
            let path = packaging.join(format!("{app_id}.metainfo.xml"));
            let metainfo = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert!(
                metainfo.contains(&format!("<id>{app_id}</id>")),
                "{frontend}"
            );
            assert!(
                metainfo.contains(&format!("<name>{}</name>", about::AUTHOR)),
                "{frontend}"
            );
            assert!(
                metainfo.contains(&format!("<name>{}</name>", about::TITLE)),
                "{frontend}"
            );
            assert!(
                metainfo.contains(&format!(
                    "<launchable type=\"desktop-id\">{app_id}.desktop</launchable>"
                )),
                "{frontend}"
            );
            assert!(
                packaging.join(format!("{app_id}.desktop")).is_file(),
                "{frontend}"
            );
        }
    }
}
