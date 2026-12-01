//! The commands the first-run pages show for the user to copy and run in a terminal. The app never
//! runs any of them (ADR 0004): they change the system, and the app never runs as root.
//!
//! None of them starts `USBGuard` on its own. `USBGuard` blocks every device a rule does not allow
//! (`ImplicitPolicyTarget=block`), so starting it with an empty policy blocks the keyboard in use.
//! The app cannot read `rules.conf` to tell (ADR 0004), so the only command that starts the service
//! ([`SETUP`]) first writes a policy from the connected devices when the file has no rules, and
//! stops there if that fails.

/// The rule file the daemon reads.
pub const RULES_FILE: &str = "/etc/usbguard/rules.conf";

/// Installs the rules `USBGuard` generates from the devices connected now (`usbguard generate-policy`
/// needs no running daemon, only root), as `rules.conf` with mode 0600, and only when the file has
/// no rule line yet (blank lines and comments do not count): an existing policy is never overwritten. Then enables and starts the services.
/// The start runs only if the first step succeeded.
pub const SETUP: &str = "sudo sh -c 'grep -qE \"^[[:space:]]*[^[:space:]#]\" /etc/usbguard/rules.conf 2>/dev/null || (umask 077 && usbguard generate-policy > /etc/usbguard/rules.conf.new && mv /etc/usbguard/rules.conf.new /etc/usbguard/rules.conf)' && \\
sudo systemctl enable --now usbguard usbguard-dbus";

/// What to read when the services do not start.
pub const DIAGNOSE: &str = "systemctl status usbguard usbguard-dbus
journalctl -b -u usbguard -u usbguard-dbus";

/// How to read the installed version; 1.1.2 or newer is supported (ADR 0004).
pub const VERSION: &str = "usbguard --version";

/// A polkit rule that gives the reads back to the active local session, which is what `USBGuard`
/// 1.1.2 and newer ship by default (ADR 0004); older distro defaults ask for an administrator.
/// Nothing a write needs is touched: changes still ask for a password.
pub const ALLOW_READS: &str =
    "sudo tee /etc/polkit-1/rules.d/70-usbguard-gui.rules > /dev/null <<'EOF'
polkit.addRule(function(action, subject) {
    var reads = [
        \"org.usbguard.Policy1.listRules\",
        \"org.usbguard.Devices1.listDevices\",
        \"org.usbguard1.getParameter\"
    ];
    if (reads.indexOf(action.id) >= 0 && subject.local && subject.active) {
        return polkit.Result.YES;
    }
});
EOF";

/// The install command of each distribution family, which the app cannot tell (inside the Flatpak
/// it sees the runtime's `os-release`, not the host's). Installing on Fedora or Arch starts nothing;
/// Debian's package writes `rules.conf` from `usbguard generate-policy` when it has none and starts
/// both services. Debian and Arch ship the D-Bus service inside
/// the `usbguard` package; Fedora splits it out as `usbguard-dbus`.
pub const INSTALL: [(&str, &str); 3] = [
    ("fedora", "sudo dnf install usbguard usbguard-dbus"),
    ("debian", "sudo apt install usbguard"),
    ("arch", "sudo pacman -S usbguard"),
];

/// A command by the name the UI asks for, or `None`.
#[must_use]
pub fn by_key(key: &str) -> Option<&'static str> {
    match key {
        "setup" => Some(SETUP),
        "diagnose" => Some(DIAGNOSE),
        "version" => Some(VERSION),
        "allowReads" => Some(ALLOW_READS),
        other => INSTALL
            .iter()
            .find(|(family, _)| other.strip_prefix("install-") == Some(family))
            .map(|(_, command)| *command),
    }
}
