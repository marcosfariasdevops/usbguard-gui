import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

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
            return Words.appConnecting;
        case "notRunning":
            return Words.appNotRunning;
        case "notInstalled":
            return Words.appNotInstalled;
        case "incompatible":
            return AppText.notSupported(connection.detail);
        case "readsDenied":
            return Words.appReadsDenied;
        default:
            if (connection.detail.length > 0) {
                return AppText.notConnected(connection.detail);
            }
            return Words.appNoAnswer;
        }
    }

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    actions: [
        Kirigami.Action {
            visible: banner.status !== "connecting"
            text: Words.appRetry
            icon.name: "view-refresh"
            onTriggered: banner.connection.retry()
        }
    ]
}
