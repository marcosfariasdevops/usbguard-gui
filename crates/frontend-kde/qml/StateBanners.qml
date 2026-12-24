import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: applicationWindow() is Kirigami's, which qmllint cannot resolve
// qmllint disable unqualified

// What a page says at its top, under its toolbar, of the connection to USBGuard and of the protection state.
ColumnLayout {
    id: banners

    required property DaemonConnection connection
    required property Kirigami.Page host

    // with an editor beside the list the banners are on the last page, as the state's button is
    visible: applicationWindow().pageStack.lastItem === banners.host
    spacing: 0

    ConnectionBanner {
        Layout.fillWidth: true
        connection: banners.connection
    }

    ProtectionBanner {
        Layout.fillWidth: true
        connection: banners.connection
    }
}
