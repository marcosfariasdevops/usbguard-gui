import QtQuick
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// A notification for each device that is plugged in and blocked, with Allow, Allow Always and Block,
// also while the window is closed. Device strings come from the device and are attacker-controlled:
// they arrive cleaned and cut by core, are shown as plain text, and the serial is never shown.
QtObject {
    id: notes

    required property DaemonConnection connection
    required property DesktopShell desktop
    // Whether the window is on screen; when it is not, a device action that fails is told by a
    // notification of its own.
    required property bool windowShown

    // The window has to take over: "allow", "block" or "always" for a device, or "" to show it.
    signal act(int handle, string action)

    // Devices acted on from a notification, by handle, with the name to report a failure by.
    property var acting: ({})

    function name(label) {
        return label.length > 0 ? label : i18nc("@item device without a name", "Unnamed device");
    }

    function kindLabel(key) {
        switch (key) {
        case "keyboard":
            return i18nc("@label kind of USB device", "Keyboard");
        case "mouse":
            return i18nc("@label kind of USB device", "Mouse");
        case "storage":
            return i18nc("@label kind of USB device", "Storage");
        default:
            return i18nc("@label kind of USB device", "USB device");
        }
    }

    function blocked(handle, secondKeyboard) {
        const device = JSON.parse(notes.connection.describe(handle));
        if (device.label === undefined) {
            return;
        }
        const name = notes.name(device.label);
        let body = device.vendor.length > 0 ? i18nc("@info %1 is a device name, %2 its maker, %3 the kind of device, %4 a port", "“%1” by %2 (%3), in port %4", name, device.vendor, notes.kindLabel(device.kind), device.port) : i18nc("@info %1 is a device name, %2 the kind of device, %3 a port", "“%1” (%2), in port %3", name, notes.kindLabel(device.kind), device.port);
        if (secondKeyboard) {
            body += "\n\n" + i18nc("@info", "It says it is a keyboard, and a keyboard is already connected. A device that types can take control of this computer: allow it only if you plugged in a keyboard yourself.");
        }
        // while the screen is locked nobody chooses: the buttons would act from the lock screen
        const actions = notes.desktop.screenLocked ? [] : [
            {
                key: "allow",
                label: i18nc("@action:button", "Allow")
            },
            {
                key: "always",
                label: i18nc("@action:button", "Allow Always…")
            },
            {
                key: "block",
                label: i18nc("@action:button", "Block")
            }
        ];
        notes.desktop.notify("device-" + handle, JSON.stringify({
            title: secondKeyboard ? i18nc("@title notification", "Second keyboard blocked") : i18nc("@title notification", "USB device blocked"),
            body: body,
            icon: device.kind === "keyboard" ? "input-keyboard" : "drive-removable-media-usb",
            actions: actions,
            urgent: secondKeyboard
        }));
    }

    function failed(handle, result, detail) {
        const name = notes.acting[handle];
        delete notes.acting[handle];
        if (name === undefined || notes.windowShown) {
            return;
        }
        let body;
        switch (result) {
        case "done":
        case "busy":
            return;
        case "denied":
            body = i18nc("@info %1 is a device name", "“%1” was not changed: the password prompt was refused or cancelled.", name);
            break;
        case "notRunning":
            body = i18nc("@info %1 is a device name", "“%1” was not changed: the USBGuard service is not running.", name);
            break;
        case "gone":
            body = i18nc("@info %1 is a device name", "“%1” is no longer connected, so nothing was changed.", name);
            break;
        case "confirmCertain":
        case "confirmPossible":
            // the window asks; nothing to say here
            return;
        default:
            body = i18nc("@info %1 is a device name, %2 the system's error message", "“%1” was not changed: %2", name, detail);
        }
        notes.desktop.notify("result-" + handle, JSON.stringify({
            title: i18nc("@title notification", "Device not changed"),
            body: body,
            icon: "dialog-error"
        }));
    }

    property Connections fromConnection: Connections {
        target: notes.connection

        function onDeviceBlocked(handle, secondKeyboard) {
            notes.blocked(handle, secondKeyboard);
        }

        function onActionFinished(handle, result, detail, names, policyChanged) {
            notes.failed(handle, result, detail);
        }
    }

    property Connections fromDesktop: Connections {
        target: notes.desktop

        function onNotificationAction(key, action) {
            if (!key.startsWith("device-")) {
                return;
            }
            const handle = parseInt(key.slice(7));
            notes.desktop.closeNotification(key);
            const device = JSON.parse(notes.connection.describe(handle));
            if (device.label !== undefined && (action === "allow" || action === "block")) {
                notes.acting[handle] = notes.name(device.label);
            }
            notes.act(handle, action === "allow" || action === "block" || action === "always" ? action : "");
        }
    }
}
