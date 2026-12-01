import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// What the connection to USBGuard is doing, shown on every page while it is not up.
Kirigami.InlineMessage {
    id: banner

    required property DaemonConnection connection

    readonly property string status: connection.state

    width: parent ? parent.width : implicitWidth
    visible: status !== "connected"
    position: Kirigami.InlineMessage.Position.Header
    type: status === "connecting" ? Kirigami.MessageType.Information : Kirigami.MessageType.Warning
    text: {
        switch (status) {
        case "connecting":
            return i18nc("@info", "Connecting to USBGuard…");
        case "notRunning":
            return i18nc("@info", "Not connected: the USBGuard service is not running.");
        case "notInstalled":
            return i18nc("@info", "Not connected: the USBGuard D-Bus service is not installed.");
        case "incompatible":
            return i18nc("@info %1 is what is missing, in English", "Not connected: this version of USBGuard is not supported (%1).", connection.detail);
        default:
            return i18nc("@info %1 is the system's error message", "Not connected: %1", connection.detail);
        }
    }

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    actions: [
        Kirigami.Action {
            visible: banner.status !== "connecting"
            text: i18nc("@action:button", "Retry")
            icon.name: "view-refresh"
            onTriggered: banner.connection.retry()
        }
    ]
}
