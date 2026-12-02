import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The protection state on every page while it is not Protected: what it means and how to go back.
Kirigami.InlineMessage {
    id: banner

    required property DaemonConnection connection
    // How long Paused has left, in words, or empty.
    property string pausedLeft: ""

    readonly property string protection: connection.protection

    visible: protection === "locked" || protection === "paused" || protection === "custom"
    position: Kirigami.InlineMessage.Position.Header
    type: protection === "locked" ? Kirigami.MessageType.Information : Kirigami.MessageType.Warning
    icon.source: protection === "locked" ? "object-locked" : protection === "paused" ? "security-low" : "security-medium"
    text: {
        switch (protection) {
        case "locked":
            return i18nc("@info", "Locked: every USB device plugged in from now on is blocked. Devices already connected keep working.");
        case "paused":
            return i18nc("@info %1 is how long Paused has left and a warning when the helper is missing, or empty", "Paused: devices that no rule matches are allowed when plugged in. Block rules still apply. %1", [banner.pausedLeft, banner.connection.helper ? "" : i18nc("@info", "Paused does not end when the screen locks: the USBGuard GUI helper is missing.")].filter(part => part.length > 0).join(" ")).trim();
        default:
            return i18nc("@info", "Custom: USBGuard runs with settings this app did not make, so it is not shown as Protected.");
        }
    }

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    actions: [
        Kirigami.Action {
            visible: banner.protection !== "custom"
            text: i18nc("@action:button", "Back to Protected")
            icon.name: "security-high"
            onTriggered: banner.connection.protect("protected", false, false)
        }
    ]
}
