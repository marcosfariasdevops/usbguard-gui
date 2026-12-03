import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
// qmllint disable unqualified

// What was plugged in while the app ran and what the user did about it, newest first (#27). The app records it in the
// background, with the window closed too; this page only reads it. A device chooses its own name, so every text here is
// plain text (textFormat PlainText), after core has removed control and bidi characters from it. Serials are never kept.
Kirigami.ScrollablePage {
    id: page

    required property ActivityLog log

    readonly property var entries: JSON.parse(page.log.entries)

    title: Words.devicesActivityTitle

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
            text: Words.devicesClear
            icon.name: "edit-clear-history"
            tooltip: Words.devicesClearTooltip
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
            text: page.log.problemText
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }

    KirigamiDialogs.PromptDialog {
        id: clearDialog

        title: Words.devicesClearTitle
        subtitle: Words.devicesClearText
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.devicesClearButton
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
            text: Words.devicesNothingYet
            explanation: Words.devicesNothingYetExplained
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property var modelData

            readonly property string name: modelData.device.length > 0 ? modelData.device : Words.devicesUnnamedDevice
            readonly property string outcome: modelData.eventText
            readonly property string details: {
                const parts = [];
                if (modelData.port.length > 0) {
                    parts.push(DevicesText.port(modelData.port));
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
            Accessible.name: DevicesText.activityAccessible(name, outcome, details)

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
