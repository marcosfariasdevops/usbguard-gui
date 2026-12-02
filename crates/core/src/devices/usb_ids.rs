//! Vendor and product names from the USB ID database (`usb.ids`, shipped by `hwdata`).
//!
//! The file is optional: without it the app shows only the name the device reports. Where it lives:
//! `/usr/share/hwdata/usb.ids` (Fedora, Debian, the KDE and freedesktop Flatpak runtimes),
//! `/usr/share/misc/usb.ids` and `/usr/share/usb.ids` (older layouts).

use std::collections::HashMap;
use std::path::Path;

/// Where `usb.ids` is looked for, in order.
pub const PATHS: [&str; 3] = [
    "/usr/share/hwdata/usb.ids",
    "/usr/share/misc/usb.ids",
    "/usr/share/usb.ids",
];

/// The vendors and products of a `usb.ids` file. Empty when there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsbIds {
    vendors: HashMap<u16, Vendor>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Vendor {
    name: String,
    products: HashMap<u16, String>,
}

/// `"046d  Logitech, Inc."` or `"c31c  Keyboard K120"` as (id, name).
fn entry(line: &str) -> Option<(u16, &str)> {
    let (id, name) = line.split_once("  ")?;
    if id.len() != 4 {
        return None;
    }
    Some((u16::from_str_radix(id, 16).ok()?, name.trim()))
}

impl UsbIds {
    /// Reads the text of a `usb.ids` file. Lines it does not understand are skipped; the class
    /// and other sections after the vendors are ignored.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut vendors: HashMap<u16, Vendor> = HashMap::new();
        let mut current: Option<u16> = None;
        for line in text.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if let Some(product) = line.strip_prefix('\t') {
                // a second tab is an interface, which nothing here uses
                if let Some(vendor) = current.and_then(|id| vendors.get_mut(&id))
                    && !product.starts_with('\t')
                    && let Some((id, name)) = entry(product)
                {
                    vendor.products.insert(id, name.to_owned());
                }
            } else if let Some((id, name)) = entry(line) {
                vendors.insert(
                    id,
                    Vendor {
                        name: name.to_owned(),
                        products: HashMap::new(),
                    },
                );
                current = Some(id);
            } else {
                // "C 00  ..." and the other sections: the vendors are over
                current = None;
            }
        }
        Self { vendors }
    }

    /// The names of [`load`](Self::load), read once per run of the program and shared.
    #[must_use]
    pub fn shared() -> &'static Self {
        static IDS: std::sync::OnceLock<UsbIds> = std::sync::OnceLock::new();
        IDS.get_or_init(Self::load)
    }

    /// Reads the first of [`PATHS`] that exists, or is empty.
    #[must_use]
    pub fn load() -> Self {
        Self::load_from(PATHS.iter().map(Path::new))
    }

    /// Reads the first of `paths` that can be read, or is empty.
    #[must_use]
    pub fn load_from<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Self {
        paths
            .into_iter()
            .find_map(|path| std::fs::read(path).ok())
            .map_or_default(|bytes| Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    #[must_use]
    pub fn vendor(&self, vendor: u16) -> Option<&str> {
        self.vendors.get(&vendor).map(|v| v.name.as_str())
    }

    #[must_use]
    pub fn product(&self, vendor: u16, product: u16) -> Option<&str> {
        self.vendors
            .get(&vendor)?
            .products
            .get(&product)
            .map(String::as_str)
    }
}
