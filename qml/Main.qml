import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Kirigami.ApplicationWindow {
    id: root

    title: "USBGuard"
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    pageStack.initialPage: Kirigami.Page {
        title: "USBGuard"

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            icon.name: "drive-removable-media-usb"
            text: "Nothing here yet"
        }
    }
}
