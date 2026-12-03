import QtQuick
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The tray icon and its menu: the protection state by icon shape and text, the connected devices,
// and Open and Quit. The menu is rebuilt whenever what it shows changes and handed to the desktop
// as JSON; a chosen item comes back by its key.
QtObject {
    id: tray

    required property DaemonConnection connection
    required property DesktopShell desktop
    // The text of the last failed attempt to turn protection back on; while set, or while the
    // helper could not end Paused, the icon shows an error, never Protected.
    property string failure: ""

    // How long Paused has left, in words; empty unless it is Paused with a deadline.
    property string pausedLeft: ""

    // A menu item was chosen that the window has to handle: "open", "quit", or "device" with a handle.
    signal open
    signal quit
    // Paused was chosen for this many minutes.
    signal pauseFor(int minutes)
    signal showDevice(int handle)

    readonly property string shown: connection.state !== "connected" ? "notConnected" : (tray.failure.length > 0 || connection.endFailed) ? "failed" : connection.protection

    // Why the helper cannot be used, as a clause; Main shows it too.
    function helperMissing() {
        return i18nc("@info", "the USBGuard GUI helper that turns protection back on without a password is missing or not allowed");
    }

    function icon(key) {
        switch (key) {
        case "protected":
            return "security-high";
        case "locked":
            return "object-locked";
        case "paused":
            return "security-low";
        case "custom":
            return "security-medium";
        case "failed":
            return "dialog-error";
        default:
            return "dialog-warning";
        }
    }

    function deviceState(key) {
        switch (key) {
        case "allowed":
            return i18nc("@item:inmenu device state", "Allowed");
        case "blocked":
            return i18nc("@item:inmenu device state", "Blocked");
        default:
            return i18nc("@item:inmenu device state", "Rejected");
        }
    }

    function menu() {
        const connected = tray.connection.state === "connected";
        const now = tray.connection.protection;
        const items = [
            {
                key: "open",
                label: i18nc("@action:inmenu", "Open USBGuard GUI"),
                icon: "window"
            },
            {
                separator: true
            },
            {
                key: "protected",
                label: i18nc("@action:inmenu protection state", "Protected"),
                checked: now === "protected",
                // a baseline that allows unknown devices has no Protected state to reach
                enabled: connected && now !== "protected" && tray.connection.baselineGuarded
            },
            {
                key: "locked",
                label: i18nc("@action:inmenu protection state", "Locked"),
                checked: now === "locked",
                enabled: connected && now !== "locked"
            }
        ];
        // the helper starts and ends Paused; it is offered only when the helper can keep the deadline (ADR 0025)
        if (now !== "paused" && now !== "custom") {
            items.push({
                label: i18nc("@action:inmenu protection state", "Paused"),
                icon: "security-low",
                enabled: connected && tray.connection.canPause,
                children: [
                    {
                        key: "pause:5",
                        label: i18nc("@item:inmenu", "For 5 minutes")
                    },
                    {
                        key: "pause:15",
                        label: i18nc("@item:inmenu", "For 15 minutes")
                    },
                    {
                        key: "pause:60",
                        label: i18nc("@item:inmenu", "For 1 hour")
                    }
                ]
            });
        } else {
            items.push({
                label: tray.desktop.protectionName(now, tray.pausedLeft),
                checked: true,
                enabled: false
            });
        }
        const devices = JSON.parse(tray.connection.deviceMenu).map(d => ({
                    key: "device:" + d.handle,
                    label: i18nc("@item:inmenu %1 is a device name, %2 its state", "%1 (%2)", d.label.length > 0 ? d.label : i18nc("@item device without a name", "Unnamed device"), tray.deviceState(d.state))
                }));
        items.push({
            separator: true
        }, {
            label: i18nc("@action:inmenu", "Devices"),
            icon: "drive-removable-media-usb",
            enabled: devices.length > 0,
            children: devices
        }, {
            separator: true
        }, {
            key: "quit",
            label: i18nc("@action:inmenu", "Quit"),
            icon: "application-exit"
        });
        return items;
    }

    function update() {
        const look = {
            icon: tray.icon(tray.shown),
            title: i18nc("@title tray icon, %1 is the protection state", "USBGuard GUI: %1", tray.desktop.protectionName(tray.shown, tray.pausedLeft)),
            tooltip: tray.shown === "failed" && tray.failure.length > 0 ? tray.failure : tray.desktop.protectionHint(tray.shown, tray.pausedLeft),
            attention: tray.shown === "paused" || tray.shown === "failed"
        };
        tray.desktop.setTray(JSON.stringify(look), JSON.stringify(tray.menu()));
    }

    onShownChanged: tray.update()
    onFailureChanged: tray.update()
    onPausedLeftChanged: tray.update()

    property Connections fromConnection: Connections {
        target: tray.connection

        function onDeviceMenuChanged() {
            tray.update();
        }

        // The daemon restarting, or another tool setting the parameters back, ends the failure
        // without a protectFinished: the state is not what failed any more.
        function onStateChanged() {
            tray.failure = "";
        }

        function onProtectionChanged() {
            if (tray.connection.protection === "protected" || tray.connection.protection === "locked") {
                tray.failure = "";
            }
            tray.update();
        }

        function onCanPauseChanged() {
            tray.update();
        }

        function onProtectFinished(wanted, result, detail, names) {
            if (result === "done" && wanted !== "paused") {
                tray.failure = "";
            } else if (wanted !== "paused" && (result === "noHelper" || result === "error" || result === "notRunning")) {
                tray.failure = i18nc("@info:tooltip %1 is why, in words", "Protection could not be turned back on: %1", result === "noHelper" ? tray.helperMissing() : detail);
            }
        }
    }

    property Connections fromDesktop: Connections {
        target: tray.desktop

        function onTrayAvailableChanged() {
            tray.update();
        }

        function onActivated() {
            tray.open();
        }

        function onTriggered(key) {
            if (key === "open") {
                tray.open();
            } else if (key === "quit") {
                tray.quit();
            } else if (key === "protected" || key === "locked") {
                tray.connection.protect(key, false, false);
            } else if (key.startsWith("pause:")) {
                tray.pauseFor(parseInt(key.slice(6)));
            } else if (key.startsWith("device:")) {
                tray.showDevice(parseInt(key.slice(7)));
            }
        }
    }

    Component.onCompleted: tray.update()
}
