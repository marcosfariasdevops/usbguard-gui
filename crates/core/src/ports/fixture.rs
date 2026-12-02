//! Captured sysfs trees for the tests, kept as text and written out to a temporary directory.
//!
//! A tree is `crates/core/tests/data/sysfs/<name>.tree`, one entry per line, paths relative to
//! `/sys`:
//!
//! ```text
//! # a comment
//! devices/pci0000:00/0000:00:14.0/usb1/busnum = 1      (a file with this content)
//! bus/usb/devices/usb1 -> ../../../devices/pci0000:00/0000:00:14.0/usb1      (a symbolic link)
//! ```
//!
//! `vm` is read from a real machine; the others follow the kernel's layout for the cases the tests
//! need. Serial numbers are replaced by `SERIAL0001`.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const TREES: [(&str, &str); 4] = [
    ("vm", include_str!("../../tests/data/sysfs/vm.tree")),
    ("laptop", include_str!("../../tests/data/sysfs/laptop.tree")),
    ("dock", include_str!("../../tests/data/sysfs/dock.tree")),
    (
        "dock-renumbered",
        include_str!("../../tests/data/sysfs/dock-renumbered.tree"),
    ),
];

/// A tree on disk, removed when dropped.
pub struct Tree(PathBuf);

impl Tree {
    /// The named tree, written to a new temporary directory.
    pub fn load(name: &str) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let text = TREES
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no tree named {name}"))
            .1;
        let root = std::env::temp_dir().join(format!(
            "usbguard-gui-sysfs-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let tree = Self(root);
        for line in text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            if let Some((path, target)) = line.split_once(" -> ") {
                tree.link(path, target);
            } else if let Some((path, content)) = line.split_once(" = ") {
                tree.write(path, content);
            } else {
                panic!("not a tree line: {line}");
            }
        }
        tree
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    /// Sets a file, as the kernel would when an attribute changes.
    pub fn write(&self, path: &str, content: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().expect("has a parent")).expect("creates the directory");
        fs::write(file, format!("{content}\n")).expect("writes");
    }

    fn link(&self, path: &str, target: &str) {
        let link = self.0.join(path);
        fs::create_dir_all(link.parent().expect("has a parent")).expect("creates the directory");
        symlink(target, link).expect("links");
    }

    /// Removes a file or a link, as the kernel does when a device goes.
    pub fn remove(&self, path: &str) {
        fs::remove_file(self.0.join(path)).expect("removes");
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
