import QtQuick
import org.kde.kirigami as Kirigami

// why: i18n* come from the engine's root context (KLocalization::setupLocalizedContext); the KI18n.* form needs ki18n 6.21
// and Debian 13 ships 6.13, so qmllint cannot see them
// qmllint disable unqualified

Kirigami.ApplicationWindow {
    id: root

    title: i18nc("@title:window", "USBGuard")
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    pageStack.initialPage: Kirigami.Page {
        title: i18nc("@title", "USBGuard")

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            text: i18nc("@info:placeholder", "Nothing here yet")
        }
    }
}
