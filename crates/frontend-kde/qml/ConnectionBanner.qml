import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// What the connection to USBGuard is doing, shown on every page while it is not up. The session says what it shows:
// {shown, text, tone, action}.
Kirigami.InlineMessage {
    id: banner

    required property DaemonConnection connection

    readonly property var shown: connection.connectionBanner
    readonly property var tones: ({
            "information": Kirigami.MessageType.Information,
            "warning": Kirigami.MessageType.Warning,
            "error": Kirigami.MessageType.Error
        })

    width: parent ? parent.width : implicitWidth
    visible: shown.shown
    position: Kirigami.InlineMessage.Position.Header
    type: tones[shown.tone]
    text: shown.text

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    actions: [
        Kirigami.Action {
            visible: banner.shown.action
            text: Words.appRetry
            icon.name: "view-refresh"
            onTriggered: banner.connection.retry()
        }
    ]
}
