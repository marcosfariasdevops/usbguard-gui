import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// What was plugged in while the app ran and what the user did about it, newest first (#27). The app records it in the
// background, with the window closed too; this page only reads it. A device chooses its own name, so every text here is
// plain text (textFormat PlainText), after core has removed control and bidi characters from it. Serials are never kept.
Kirigami.ScrollablePage {
    id: page

    required property ActivityLog log

    readonly property var entries: JSON.parse(page.log.entries)

    title: i18nc("@title", "Activity")

    function eventLabel(key) {
        switch (key) {
        case "pluggedAllowed":
            return i18nc("@info a device was plugged in and USBGuard allowed it", "Plugged in and allowed");
        case "pluggedBlocked":
            return i18nc("@info a device was plugged in and USBGuard blocked it", "Plugged in and blocked");
        case "pluggedRejected":
            return i18nc("@info a device was plugged in and USBGuard rejected it", "Plugged in and rejected");
        case "allow":
            return i18nc("@info the user chose Allow for a device", "You chose Allow");
        case "allowAlways":
            return i18nc("@info the user chose Allow always for a device", "You chose Allow always");
        default:
            return i18nc("@info the user chose Block for a device", "You chose Block");
        }
    }

    // The outcome is never told by colour alone: each has its own icon and its own words.
    function eventIcon(key) {
        switch (key) {
        case "pluggedAllowed":
        case "allow":
        case "allowAlways":
            return "emblem-success";
        case "pluggedRejected":
            return "emblem-error";
        default:
            return "emblem-locked";
        }
    }

    function timeLabel(seconds) {
        return Qt.formatDateTime(new Date(seconds * 1000), Locale.ShortFormat);
    }

    actions: [
        Kirigami.Action {
            text: i18nc("@action:button", "Clear…")
            icon.name: "edit-clear-history"
            tooltip: i18nc("@info:tooltip", "Remove every entry from the activity")
            enabled: page.log.count > 0
            onTriggered: clearDialog.open()
        }
    ]

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.log.problem.length > 0
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Warning
            text: {
                switch (page.log.problem) {
                case "newer":
                    return i18nc("@info %1 is a file path", "The activity in %1 was saved by a newer version of the app. It is left as it is; what is recorded now lasts until the app quits.", page.log.path);
                case "unwritable":
                    return i18nc("@info %1 is the system's error message", "The activity cannot be saved: %1. What is recorded now lasts until the app quits.", page.log.problemDetail);
                default:
                    return i18nc("@info %1 is a file path, %2 the system's error message", "The activity in %1 cannot be read (%2). The file is left as it is; what is recorded now lasts until the app quits. Fix or remove the file to save it again.", page.log.path, page.log.problemDetail);
                }
            }
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }

    KirigamiDialogs.PromptDialog {
        id: clearDialog

        title: i18nc("@title:window", "Clear the Activity?")
        subtitle: i18nc("@info", "Every entry is removed. This cannot be undone.")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Clear")
                icon.name: "edit-clear-history"
                onTriggered: {
                    clearDialog.close();
                    page.log.clear();
                }
            }
        ]
    }

    ListView {
        id: list

        model: page.entries
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false
        // one Tab stop for the whole list: the arrow keys move between the entries, which take no focus themselves
        activeFocusOnTab: true
        keyNavigationEnabled: true
        currentIndex: -1
        highlightMoveDuration: 0
        highlight: Rectangle {
            visible: list.activeFocus
            color: "transparent"
            radius: Kirigami.Units.cornerRadius
            border.color: Kirigami.Theme.focusColor
            border.width: Kirigami.Units.smallSpacing / 2
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: list.count === 0
            icon.name: "view-history"
            text: i18nc("@info", "Nothing yet")
            explanation: i18nc("@info", "The devices plugged in while the app runs, and what you choose for them, are listed here. The app records them with the window closed too, as long as it runs in the tray.")
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property var modelData

            readonly property string name: modelData.device.length > 0 ? modelData.device : i18nc("@title a device that reports no name", "Unnamed device")
            readonly property string outcome: page.eventLabel(modelData.event)
            readonly property string details: {
                const parts = [];
                if (modelData.port.length > 0) {
                    parts.push(i18nc("@info %1 is a port name", "Port %1", modelData.port));
                }
                parts.push(page.timeLabel(modelData.time));
                return parts.join(" · ");
            }

            width: ListView.view.width
            hoverEnabled: false
            down: false
            focusPolicy: Qt.NoFocus

            // not interactive: nothing happens on a click; the delegate takes no focus, the list does and draws
            // the ring, and a screen reader reads each entry by its name
            Accessible.role: Accessible.ListItem
            Accessible.focusable: true
            Accessible.name: i18nc("@info accessible name of an activity entry: %1 device, %2 what happened, %3 port and time", "%1, %2, %3", name, outcome, details)

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: page.eventIcon(row.modelData.event)
                    Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                    Layout.alignment: Qt.AlignTop
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 4
                        text: row.name
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.outcome
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font.bold: true
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.details
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                    }
                }
            }
        }
    }
}
