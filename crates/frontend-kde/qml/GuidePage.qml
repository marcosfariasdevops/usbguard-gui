import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// The shape of the pages that explain a state of the connection: an icon, a heading, a few lines, then what
// the user can do about it (commands to copy), with Retry always at hand.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PolicySetup setup

    property string heading: ""
    property string explanation: ""
    property string iconName: "dialog-warning"
    default property alias content: column.data

    actions: [
        Kirigami.Action {
            text: Words.appRetry
            icon.name: "view-refresh"
            onTriggered: page.connection.retry()
        }
    ]

    ColumnLayout {
        id: column

        spacing: Kirigami.Units.largeSpacing

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            icon.name: page.iconName
            text: page.heading
            explanation: page.explanation
        }
    }
}
