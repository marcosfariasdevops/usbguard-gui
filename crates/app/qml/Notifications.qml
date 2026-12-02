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

    // The open notifications of devices, by handle, with what they described: {label, port}. A handle
    // is the daemon's own counter and is used again, so a click acts only on a device that still matches.
    property var shown: ({})

    // Devices acted on from a notification, by handle, with the name to report a failure by.
    property var acting: ({})

    // Shows the notification of a device and remembers what it described.
    function notifyDevice(handle, device, payload) {
        notes.shown[handle] = {
            label: device.label,
            port: device.port,
            payload: payload
        };
        notes.desktop.notify("device-" + handle, payload);
    }

    function withdraw(handle) {
        notes.desktop.closeNotification("device-" + handle);
        delete notes.shown[handle];
    }

    // Withdraws the notifications of the devices that left, or that another device now has the handle of.
    function reconcile() {
        for (const key of Object.keys(notes.shown)) {
            const was = notes.shown[key];
            if (!notes.connection.sameDevice(parseInt(key), was.label, was.port)) {
                notes.withdraw(key);
            }
        }
    }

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

    // What a notification says of a device: its name, maker, kind and port.
    function describe(device) {
        const name = notes.name(device.label);
        return device.vendor.length > 0 ? i18nc("@info %1 is a device name, %2 its maker, %3 the kind of device, %4 a port", "“%1” by %2 (%3), in port %4", name, device.vendor, notes.kindLabel(device.kind), device.port) : i18nc("@info %1 is a device name, %2 the kind of device, %3 a port", "“%1” (%2), in port %3", name, notes.kindLabel(device.kind), device.port);
    }

    // Two paragraphs, or the first alone when the second is empty.
    function paragraphs(first, second) {
        return second.length > 0 ? i18nc("@info %1 and %2 are two paragraphs", "%1\n\n%2", first, second) : first;
    }

    // The buttons of a notification: none while the screen is locked, as nobody chooses then and the
    // buttons would act from the lock screen.
    function buttons(keys) {
        const all = {
            allow: i18nc("@action:button", "Allow"),
            always: i18nc("@action:button", "Allow Always…"),
            block: i18nc("@action:button", "Block")
        };
        return notes.desktop.screenLocked ? [] : keys.map(key => ({
                    key: key,
                    label: all[key]
                }));
    }

    function blocked(handle, secondKeyboard) {
        const device = JSON.parse(notes.connection.describe(handle));
        if (device.label === undefined) {
            return;
        }
        let body = notes.describe(device);
        if (secondKeyboard) {
            body = i18nc("@info %1 describes the device", "%1\n\nIt says it is a keyboard, and a keyboard is already connected. A device that types can take control of this computer: allow it only if you plugged in a keyboard yourself.", body);
        }
        notes.notifyDevice(handle, device, JSON.stringify({
            title: secondKeyboard ? i18nc("@title notification", "Second keyboard blocked") : i18nc("@title notification", "USB device blocked"),
            body: body,
            icon: device.kind === "keyboard" ? "input-keyboard" : "drive-removable-media-usb",
            actions: notes.buttons(["allow", "always", "block"]),
            urgent: secondKeyboard
        }));
    }

    // A device plugged in while Paused was allowed. One that types is the risk Paused opens, so it
    // is told at once; the others are listed when Paused ends.
    function letIn(handle) {
        const device = JSON.parse(notes.connection.describe(handle));
        if (device.label === undefined || !device.input) {
            return;
        }
        notes.notifyDevice(handle, device, JSON.stringify({
            title: i18nc("@title notification", "Input device allowed while Paused"),
            body: i18nc("@info %1 describes the device", "%1\n\nUSBGuard is Paused, so a device that no rule matches was allowed. A device that types can take control of this computer: block it unless you plugged it in yourself.", notes.describe(device)),
            icon: device.kind === "keyboard" ? "input-keyboard" : "drive-removable-media-usb",
            actions: notes.buttons(["always", "block"]),
            urgent: true
        }));
    }

    // Paused is over: say so, and list the devices it let in, each with Block and Allow Always.
    // `late`: it was found at start, so nobody was there when it should have ended. `blockAt`: when
    // the ones no rule allows are blocked, in seconds since the epoch, or 0 when they are not.
    function pausedEnded(late, handles, blockAt) {
        const devices = JSON.parse(handles).map(handle => ({
                    handle: handle,
                    device: JSON.parse(notes.connection.describe(handle))
                })).filter(d => d.device.label !== undefined && d.device.state === "allowed");
        notes.desktop.notify("paused-ended", JSON.stringify({
            title: i18nc("@title notification", "Paused has ended"),
            body: notes.paragraphs(late ? i18nc("@info", "Paused was still on when the app started, past the time it should have ended, so it was ended now.") : i18nc("@info", "Devices that no rule matches are blocked again."), devices.length === 0 ? "" : (blockAt > 0 ? i18np("%1 device was allowed while it was on. It is blocked in a minute unless you choose Allow Always for it.", "%1 devices were allowed while it was on. They are blocked in a minute, except those you choose Allow Always for.", devices.length) : i18np("%1 device was allowed while it was on. It stays allowed until you block it.", "%1 devices were allowed while it was on. They stay allowed until you block them.", devices.length))),
            icon: "security-high",
            urgent: late
        }));
        for (const d of devices) {
            notes.notifyDevice(d.handle, d.device, JSON.stringify({
                title: i18nc("@title notification", "Device allowed while Paused"),
                body: notes.describe(d.device),
                icon: d.device.kind === "keyboard" ? "input-keyboard" : "drive-removable-media-usb",
                actions: notes.buttons(["block", "always"]),
                urgent: d.device.input
            }));
        }
    }

    // The grace period after Paused is over: say which devices it let in are now blocked, and which
    // could not be. `results` is a JSON array of {handle, result, detail}.
    function letInBlocked(results) {
        const blocked = [];
        for (const r of JSON.parse(results)) {
            const device = JSON.parse(notes.connection.describe(r.handle));
            const name = device.label === undefined ? "" : notes.describe(device);
            switch (r.result) {
            case "blocked":
                notes.withdraw(r.handle);
                if (name.length > 0) {
                    blocked.push(name);
                }
                break;
            case "lastInput":
                if (name.length > 0) {
                    notes.notifyDevice(r.handle, device, JSON.stringify({
                        title: i18nc("@title notification", "Device allowed while Paused stays allowed"),
                        body: i18nc("@info %1 is a device name", "%1\n\nIt was not blocked because it is the only keyboard or mouse that works. If you did not plug it in yourself, unplug it.", name),
                        icon: device.kind === "keyboard" ? "input-keyboard" : "input-mouse",
                        actions: notes.buttons(["block", "always"]),
                        urgent: true
                    }));
                }
                break;
            case "failed":
                if (name.length > 0) {
                    notes.notifyDevice(r.handle, device, JSON.stringify({
                        title: i18nc("@title notification", "Device allowed while Paused was not blocked"),
                        body: i18nc("@info %1 is a device name, %2 the system's error message", "%1\n\nIt stays allowed: %2", name, r.detail),
                        icon: "dialog-error",
                        actions: notes.buttons(["block", "always"]),
                        urgent: true
                    }));
                }
                break;
            default:
                // gone, blocked already, or allowed by a rule now: nothing to say
                break;
            }
        }
        if (blocked.length > 0) {
            notes.desktop.notify("let-in-blocked", JSON.stringify({
                title: i18ncp("@title notification", "Device allowed while Paused is blocked", "Devices allowed while Paused are blocked", blocked.length),
                body: blocked.join("\n"),
                icon: "security-high"
            }));
        }
    }

    // The screen unlocked and the Locked it brought is over: list what was blocked meanwhile, and
    // show each device again, now with its buttons.
    function unlocked(handles) {
        const devices = JSON.parse(handles).map(handle => ({
                    handle: handle,
                    device: JSON.parse(notes.connection.describe(handle))
                })).filter(d => d.device.label !== undefined && d.device.state === "blocked");
        if (devices.length === 0) {
            return;
        }
        notes.desktop.notify("unlocked", JSON.stringify({
            title: i18ncp("@title notification", "%1 device was blocked while the screen was locked", "%1 devices were blocked while the screen was locked", devices.length),
            body: devices.map(d => notes.describe(d.device)).join("\n"),
            icon: "object-locked"
        }));
        for (const d of devices) {
            notes.blocked(d.handle, false);
        }
    }

    function failed(handle, result, detail) {
        if (result === "busy") {
            // an action that was dropped: the running one for this handle may still fail
            return;
        }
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

        function onRowsRemoved() {
            notes.reconcile();
        }

        // after a restart of the daemon the handles start again: none of the notifications is true
        function onStateChanged() {
            if (notes.connection.state !== "connected") {
                for (const key of Object.keys(notes.shown)) {
                    notes.withdraw(key);
                }
            }
        }

        function onDeviceBlocked(handle, secondKeyboard) {
            notes.blocked(handle, secondKeyboard);
        }

        function onDeviceLetIn(handle) {
            notes.letIn(handle);
        }

        function onPausedEnded(late, handles, blockAt) {
            notes.pausedEnded(late, handles, blockAt);
        }

        function onUnlocked(handles) {
            notes.unlocked(handles);
        }

        function onLetInBlocked(results) {
            notes.letInBlocked(results);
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
            const acts = action === "allow" || action === "block" || action === "always";
            if (acts && notes.connection.busy) {
                // the notification stays, to be tried again: the desktop closed it with the click
                const shown = notes.shown[handle];
                if (shown !== undefined) {
                    notes.desktop.notify(key, shown.payload);
                }
                notes.desktop.notify("busy", JSON.stringify({
                    title: i18nc("@title notification", "Device not changed"),
                    body: i18nc("@info", "Another change is waiting for the password. Try again when it is done."),
                    icon: "dialog-password"
                }));
                return;
            }
            notes.desktop.closeNotification(key);
            const device = JSON.parse(notes.connection.describe(handle));
            const was = notes.shown[handle];
            delete notes.shown[handle];
            if (was !== undefined && !notes.connection.sameDevice(handle, was.label, was.port)) {
                // the device this was about is gone and the handle is another device's now
                notes.desktop.notify("result-" + handle, JSON.stringify({
                    title: i18nc("@title notification", "Device not changed"),
                    body: i18nc("@info %1 is a device name", "“%1” is no longer connected, so nothing was changed.", notes.name(was.label)),
                    icon: "dialog-error"
                }));
                return;
            }
            if (device.label !== undefined && (action === "allow" || action === "block")) {
                notes.acting[handle] = notes.name(device.label);
            }
            notes.act(handle, action === "allow" || action === "block" || action === "always" ? action : "");
        }
    }
}
