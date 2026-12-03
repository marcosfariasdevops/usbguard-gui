import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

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
            return Words.appLockedBanner;
        case "paused":
            return AppText.pausedBanner(banner.pausedLeft, banner.connection.helper);
        default:
            return Words.appCustomBanner;
        }
    }

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    actions: [
        Kirigami.Action {
            visible: banner.protection !== "custom"
            text: Words.appBackToProtected
            icon.name: "security-high"
            onTriggered: banner.connection.protect("protected", false, false)
        }
    ]
}
