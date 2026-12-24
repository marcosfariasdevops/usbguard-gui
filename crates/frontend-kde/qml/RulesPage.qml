import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
// qmllint disable unqualified

// The rules of the policy, live from USBGuard, in the order it decides in, each with its raw text on demand and a Delete.
// USBGuard says nothing when its rules change, so the list is made again when the page opens, when the window gets focus,
// on a slow timer while it is in front, and after every change the app makes (core does that last one).
// Everything a rule says about a device is shown as plain text only (textFormat PlainText), after core has removed control
// and bidi characters from it.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property RulesModel rules

    title: Words.devicesRulesTitle

    actions: [
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    // What came of a delete: its words and how they are shown (tone) are core's. A delete that would leave no keyboard
    // or mouse ("asked") is the session's question (lockoutDialog).
    function finished(ruleId, result, tone, text) {
        switch (result) {
        case "done":
            message.visible = false;
            break;
        case "asked":
            break;
        default:
            if (text.length > 0) {
                message.tell(tone, text);
            }
        }
    }

    Connections {
        target: page.rules

        function onRemovalFinished(ruleId, result, tone, text) {
            page.finished(ruleId, result, tone, text);
        }
    }

    header: ColumnLayout {
        spacing: 0

        StateBanners {
            Layout.fillWidth: true
            connection: page.connection
            host: page
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.busy
            type: Kirigami.MessageType.Information
            text: Words.devicesWaitingForPrompt
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.problem.length > 0
            type: Kirigami.MessageType.Error
            text: page.rules.problemText
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.appRetry
                    icon.name: "view-refresh"
                    onTriggered: page.rules.refresh()
                }
            ]
        }

        PlainMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
        }
    }

    QuestionDialog {
        id: lockoutDialog

        asking: "delete"
        confirmIcon: "edit-delete"
    }

    ListView {
        id: list

        model: page.rules
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

        // why there is no list to show (not connected, loading, no rules), as core says
        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.rules.statusText.length > 0
            icon.name: "view-list-details"
            text: page.rules.statusText
            explanation: page.rules.statusExplained
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property int ruleId
            required property string ruleText
            required property string target
            // what heads the row: the name or ID the rule names, or the words for a rule that names none
            required property string title
            // the vendor and product from the USB ID database, the ones that are known
            required property string maker
            // what the rule does with which devices, or why this app cannot read it
            required property string decision
            // its facts in one line: its maker and USB ID, the port, the kinds, a condition, its comment; empty for none
            required property string details
            // how a sentence names the rule: the name or ID it names, or the words for a rule that names none
            required property string sentenceName
            required property bool readable
            // its place in the policy, what heads it and what it does, as core says them
            required property string accessibleName
            // what marks what the rule does, an icon name
            required property string markIcon

            property bool expanded: false

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: accessibleName
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.markIcon
                    Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.title
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.decision
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: row.details.length > 0
                        text: row.details
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor
                    }

                    QQC2.TextArea {
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                        visible: row.expanded || !row.readable
                        readOnly: true
                        selectByMouse: true
                        text: row.ruleText
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.WrapAnywhere
                        font: Kirigami.Theme.fixedWidthFont
                        Accessible.name: Words.devicesRuleText
                    }
                }

                QQC2.ToolButton {
                    text: row.expanded ? Words.devicesHideRuleText : Words.devicesShowRuleText
                    icon.name: row.expanded ? "collapse" : "expand"
                    display: QQC2.AbstractButton.IconOnly
                    visible: row.readable
                    onClicked: row.expanded = !row.expanded
                    QQC2.ToolTip.text: text
                    QQC2.ToolTip.visible: hovered || visualFocus
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }

                QQC2.ToolButton {
                    text: Words.devicesDelete
                    icon.name: "edit-delete"
                    display: QQC2.AbstractButton.IconOnly
                    enabled: page.rules.canDelete
                    onClicked: {
                        message.visible = false;
                        page.rules.removeRule(row.ruleId);
                    }
                    QQC2.ToolTip.text: text
                    QQC2.ToolTip.visible: hovered || visualFocus
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }
            }
        }
    }
}
