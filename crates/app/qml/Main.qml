import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.ki18n

Kirigami.ApplicationWindow {
    id: root

    title: KI18n.i18nc("@title:window", "USBGuard")
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    pageStack.initialPage: Kirigami.Page {
        title: KI18n.i18nc("@title", "USBGuard")

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            text: KI18n.i18nc("@info:placeholder", "Nothing here yet")
        }
    }
}
