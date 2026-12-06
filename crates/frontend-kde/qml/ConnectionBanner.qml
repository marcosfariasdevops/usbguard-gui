import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// What the connection to USBGuard is doing, shown on every page while it is not up, as the session says it.
SessionBanner {
    id: banner

    required property DaemonConnection connection

    shown: connection.connectionBanner
    width: parent ? parent.width : implicitWidth

    actions: [
        Kirigami.Action {
            visible: banner.shown.action
            text: Words.appRetry
            icon.name: "view-refresh"
            onTriggered: banner.connection.retry()
        }
    ]
}
