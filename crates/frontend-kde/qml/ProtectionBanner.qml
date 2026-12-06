import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// The protection state on every page while it is not Protected: what it means and how to go back, as the session
// says it, with the icon the state's key names.
SessionBanner {
    id: banner

    required property DaemonConnection connection

    readonly property var icons: ({
            "protected": "security-high",
            "locked": "object-locked",
            "paused": "security-low",
            "custom": "security-medium",
            "failed": "dialog-error",
            "notConnected": "dialog-warning"
        })

    shown: connection.protectionBanner
    icon.source: icons[connection.protectionIcon]

    actions: [
        Kirigami.Action {
            visible: banner.shown.action
            text: Words.appBackToProtected
            icon.name: "security-high"
            onTriggered: banner.connection.protect("protected", false, false)
        }
    ]
}
