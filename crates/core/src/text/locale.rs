//! Which languages to show and where their catalogs are: picked once, at start-up, from the environment.

use std::path::PathBuf;

/// The variable that names a directory searched before the system's, laid out as `<dir>/<lang>/LC_MESSAGES/<domain>.mo`:
/// for a build that is not installed and for the pseudo-translation (`scripts/i18n/pseudo.sh`).
pub const DIR_VARIABLE: &str = "USBGUARD_GUI_LOCALEDIR";

/// The languages to look a message up in, best first, read from the environment as gettext reads it: `LANGUAGE` (a
/// list separated by colons) unless the locale is `C` or `POSIX`, else the first of `LC_ALL`, `LC_MESSAGES` and
/// `LANG` that is set. Each regional language is followed by its base (`pt_BR`, then `pt`). The list stops at the
/// first English one: the messages are written in English, so a language after it is never wanted.
#[must_use]
pub fn languages(env: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = |name: &str| env(name).filter(|value| !value.is_empty());
    let locale = set("LC_ALL")
        .or_else(|| set("LC_MESSAGES"))
        .or_else(|| set("LANG"));
    let Some(locale) = locale.filter(|l| l != "C" && l != "POSIX") else {
        return Vec::new();
    };
    let wanted = set("LANGUAGE").unwrap_or(locale);
    let mut out: Vec<String> = Vec::new();
    for entry in wanted.split(':') {
        let (base, modifier) = entry
            .split_once('@')
            .map_or((entry, None), |(b, m)| (b, Some(m)));
        let base = base.split('.').next().unwrap_or_default();
        let language = base.split('_').next().unwrap_or_default();
        if language.is_empty() || base == "C" || base == "POSIX" {
            continue;
        }
        if language == "en" {
            break;
        }
        let mut names = Vec::new();
        if let Some(modifier) = modifier {
            names.push(format!("{base}@{modifier}"));
            names.push(format!("{language}@{modifier}"));
        }
        names.push(base.to_owned());
        names.push(language.to_owned());
        for name in names {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// The directories that hold `<lang>/LC_MESSAGES/<domain>.mo`, searched in order: [`DIR_VARIABLE`]'s, then `locale`
/// under each directory of `XDG_DATA_DIRS` (`/usr/local/share` and `/usr/share` when it is unset or empty).
#[must_use]
pub fn directories(env: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = env(DIR_VARIABLE)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .into_iter()
        .collect();
    let data = env("XDG_DATA_DIRS")
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    // why: the XDG base directory specification ignores a relative path in the list
    out.extend(
        data.split(':')
            .filter(|d| d.starts_with('/'))
            .map(|d| PathBuf::from(d).join("locale")),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::{directories, languages};
    use std::path::PathBuf;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn follows_gettexts_order() {
        assert_eq!(languages(env(&[("LANG", "de_DE.UTF-8")])), ["de_DE", "de"]);
        assert_eq!(
            languages(env(&[
                ("LANG", "de_DE.UTF-8"),
                ("LC_MESSAGES", "pl_PL.UTF-8")
            ])),
            ["pl_PL", "pl"]
        );
        assert_eq!(
            languages(env(&[("LC_MESSAGES", "pl_PL"), ("LC_ALL", "fr_FR.UTF-8")])),
            ["fr_FR", "fr"]
        );
        assert_eq!(
            languages(env(&[("LANG", "de_DE.UTF-8"), ("LANGUAGE", "pt_BR:fr")])),
            ["pt_BR", "pt", "fr"]
        );
        assert_eq!(
            languages(env(&[("LANG", "sr_RS.UTF-8@latin")])),
            ["sr_RS@latin", "sr@latin", "sr_RS", "sr"]
        );
    }

    #[test]
    fn english_or_the_c_locale_is_the_messages_own() {
        assert_eq!(languages(env(&[])), Vec::<String>::new());
        assert_eq!(
            languages(env(&[("LANG", "C"), ("LANGUAGE", "de")])),
            Vec::<String>::new()
        );
        assert_eq!(languages(env(&[("LANG", "POSIX")])), Vec::<String>::new());
        assert_eq!(
            languages(env(&[("LANG", "en_GB.UTF-8")])),
            Vec::<String>::new()
        );
        assert_eq!(
            languages(env(&[("LANG", "C.UTF-8"), ("LANGUAGE", "de:en:fr")])),
            ["de"]
        );
        assert_eq!(
            languages(env(&[("LANG", "de_DE"), ("LANGUAGE", ":")])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_override_comes_before_the_data_directories() {
        assert_eq!(
            directories(env(&[])),
            [
                PathBuf::from("/usr/local/share/locale"),
                PathBuf::from("/usr/share/locale")
            ]
        );
        assert_eq!(
            directories(env(&[
                ("USBGUARD_GUI_LOCALEDIR", "/tmp/pseudo"),
                ("XDG_DATA_DIRS", "/app/share:relative:/usr/share")
            ])),
            [
                PathBuf::from("/tmp/pseudo"),
                PathBuf::from("/app/share/locale"),
                PathBuf::from("/usr/share/locale")
            ]
        );
    }
}
