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

    required property DaemonConnection connection

    required property ActivityLog log

    readonly property var entries: page.log.entries

    title: Words.devicesActivityTitle

    // An entry's clock time, and its day as one number that grows by one a day.
    function timeLabel(seconds) {
        return new Date(seconds * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat);
    }

    function fullLabel(seconds) {
        return new Date(seconds * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat);
    }

    function startOfDay(date) {
        return new Date(date.getFullYear(), date.getMonth(), date.getDate());
    }

    // What heads the entries of the day `seconds` is in: Today, Yesterday, else its date.
    function dayLabel(seconds) {
        const day = page.startOfDay(new Date(seconds * 1000));
        const today = page.startOfDay(new Date());
        const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
        if (day.getTime() === today.getTime()) {
            return Words.devicesToday;
        }
        return day.getTime() === yesterday.getTime() ? Words.devicesYesterday : day.toLocaleDateString(Qt.locale(), Locale.LongFormat);
    }

    actions: [
        Kirigami.Action {
            text: Words.devicesClear
            icon.name: "edit-clear-history"
            tooltip: Words.devicesClearTooltip
            enabled: page.log.count > 0
            onTriggered: clearDialog.open()
        },
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    header: ColumnLayout {
        spacing: 0

        StateBanners {
            Layout.fillWidth: true
            connection: page.connection
            host: page
        }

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

        maximumWidth: Kirigami.Units.gridUnit * 25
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

            required property int index
            required property var modelData

            readonly property string day: page.dayLabel(modelData.time)
            // the first entry of its day carries the day's heading
            readonly property bool first: index === 0 || page.dayLabel(page.entries[index - 1].time) !== day

            width: ListView.view.width
            hoverEnabled: false
            down: false
            focusPolicy: Qt.NoFocus

            // not interactive: nothing happens on a click; the delegate takes no focus, the list does and draws
            // the ring, and a screen reader reads each entry by its name
            Accessible.role: Accessible.ListItem
            Accessible.focusable: true
            Accessible.name: page.log.accessibleName(index, page.fullLabel(modelData.time))

            contentItem: ColumnLayout {
                spacing: Kirigami.Units.smallSpacing

                Kirigami.ListSectionHeader {
                    Layout.fillWidth: true
                    // why: the heading is a row of the page and not of the entry, so it takes no padding of the entry's
                    Layout.leftMargin: -row.leftPadding
                    Layout.rightMargin: -row.rightPadding
                    visible: row.first
                    text: row.day
                }

                RowLayout {
                    spacing: Kirigami.Units.largeSpacing

                    Kirigami.Icon {
                        Accessible.ignored: true
                        source: row.modelData.markIcon
                        Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                        Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: row.modelData.title
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                        }

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: row.modelData.line
                            textFormat: Text.PlainText
                            wrapMode: Text.Wrap
                            font: Kirigami.Theme.smallFont
                            color: Kirigami.Theme.disabledTextColor
                        }
                    }

                    QQC2.Label {
                        text: page.timeLabel(row.modelData.time)
                        color: Kirigami.Theme.disabledTextColor
                    }
                }
            }
        }
    }
}
