import QtQuick
import org.kde.kirigami as Kirigami

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

Kirigami.Page {
    title: i18nc("@title", "Devices")

    Kirigami.PlaceholderMessage {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.largeSpacing * 4
        text: i18nc("@title", "Devices")
    }
}
