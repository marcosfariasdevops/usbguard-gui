import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// A page that explains a state of the connection (USBGuard not installed, not running, not a supported version, or
// not readable by this session): an icon, a heading, a few lines, then what the user can do about it (commands to
// copy, and lines between them), with Retry always at hand. What it says and offers is core's (content); this page
// lays it out. The app never runs a command (ADR 0004).
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    // {title, icon, heading, explanation, pieces: [{label, command, line}]}, as PolicySetup.explained gives it.
    required property var content

    title: page.content.title

    actions: [
        Kirigami.Action {
            text: Words.appRetry
            icon.name: "view-refresh"
            onTriggered: page.connection.retry()
        }
    ]

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            icon.name: page.content.icon
            text: page.content.heading
            explanation: page.content.explanation
        }

        Repeater {
            model: page.content.pieces

            ColumnLayout {
                id: piece

                required property var modelData

                Layout.fillWidth: true
                spacing: 0

                CommandBox {
                    visible: piece.modelData.command.length > 0
                    label: piece.modelData.label
                    command: piece.modelData.command
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    visible: piece.modelData.line.length > 0
                    wrapMode: Text.Wrap
                    text: piece.modelData.line
                }
            }
        }
    }
}
