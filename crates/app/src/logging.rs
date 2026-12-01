//! Logs to stderr, which the journal collects when the app runs under systemd or a desktop session.
//! One line each, no timestamp (the journal adds one). Device serials are never logged at the default
//! level; `--verbose` raises the level to debug.

use log::{Level, LevelFilter, Log, Metadata, Record};

struct Stderr;

impl Log for Stderr {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{} {}", level(record.level()), record.args());
        }
    }

    fn flush(&self) {}
}

const fn level(level: Level) -> &'static str {
    match level {
        Level::Error => "error:",
        Level::Warn => "warning:",
        Level::Info => "info:",
        Level::Debug | Level::Trace => "debug:",
    }
}

/// Installs the logger once, at the start of `main`.
pub fn init(verbose: bool) {
    // why: set_logger fails only when a logger is already installed, and then that one keeps working
    log::set_logger(&Stderr).ok();
    log::set_max_level(if verbose {
        LevelFilter::Debug
    } else {
        LevelFilter::Info
    });
}
