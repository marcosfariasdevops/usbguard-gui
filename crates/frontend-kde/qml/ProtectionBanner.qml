import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// The protection state on every page while it is not Protected: what it means and how to go back. The session says
// what it shows: {shown, text, tone, action}, and the key of the state's icon.
Kirigami.InlineMessage {
    id: banner

    required property DaemonConnection connection

    readonly property var shown: connection.protectionBanner
    readonly property var tones: ({
            "information": Kirigami.MessageType.Information,
            "warning": Kirigami.MessageType.Warning,
            "error": Kirigami.MessageType.Error
        })
    readonly property var icons: ({
            "protected": "security-high",
            "locked": "object-locked",
            "paused": "security-low",
            "custom": "security-medium",
            "failed": "dialog-error",
            "notConnected": "dialog-warning"
        })

    visible: shown.shown
    position: Kirigami.InlineMessage.Position.Header
    type: tones[shown.tone]
    icon.source: icons[connection.protectionIcon]
    text: shown.text

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text

    actions: [
        Kirigami.Action {
            visible: banner.shown.action
            text: Words.appBackToProtected
            icon.name: "security-high"
            onTriggered: banner.connection.protect("protected", false, false)
        }
    ]
}
