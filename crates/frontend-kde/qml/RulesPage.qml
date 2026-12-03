import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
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

    // The rule the last Delete was for, to name it in the message and the dialog that follow.
    property int actingId: -1
    property string actingLabel: ""
    // The input devices that deleting it would stop, one per line, and how sure that is.
    property string lockoutNames: ""
    property bool lockoutCertain: false

    readonly property bool windowActive: Window.window !== null && Window.window.active

    title: Words.devicesRulesTitle

    function targetIcon(key) {
        switch (key) {
        case "allow":
            return "emblem-success";
        case "block":
            return "emblem-locked";
        case "reject":
            return "emblem-error";
        case "unreadable":
            return "dialog-warning";
        default:
            return "view-filter";
        }
    }

    function nameOf(label) {
        return label.length > 0 ? label : Words.devicesThisRule;
    }

    function begin(ruleId, label) {
        message.visible = false;
        page.actingId = ruleId;
        page.actingLabel = page.nameOf(label);
    }

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    function finished(ruleId, result, detail, names, text) {
        switch (result) {
        case "done":
            message.visible = false;
            break;
        case "confirmCertain":
        case "confirmPossible":
            page.lockoutCertain = result === "confirmCertain";
            page.lockoutNames = names;
            lockoutDialog.open();
            break;
        case "changed":
            page.show(Kirigami.MessageType.Warning, text);
            break;
        case "busy":
            break;
        default:
            // denied, notRunning and any other failure
            page.show(Kirigami.MessageType.Error, text);
        }
    }

    Component.onCompleted: page.rules.refresh()

    Connections {
        target: page.rules

        function onRemovalFinished(ruleId, result, detail, names, text) {
            page.finished(ruleId, result, detail, names, text);
        }
    }

    Connections {
        target: page.Window.window

        function onActiveChanged() {
            if (page.windowActive) {
                page.rules.refresh();
            }
        }
    }

    // The daemon has no signal for rules, so a rule added with the usbguard command shows within this time even
    // when the window keeps focus.
    Timer {
        interval: 10000
        repeat: true
        running: page.visible && page.windowActive && page.connection.state === "connected"
        onTriggered: page.rules.refresh()
    }

    header: ColumnLayout {
        spacing: 0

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

    PlainPromptDialog {
        id: lockoutDialog

        title: LockoutText.deleteTitle(page.lockoutCertain)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: LockoutText.deleteText(page.lockoutCertain, page.actingLabel, page.lockoutNames)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.devicesDeleteAnyway
                icon.name: "edit-delete"
                onTriggered: {
                    lockoutDialog.close();
                    page.rules.removeRule(page.actingId, true);
                }
            }
        ]
    }

    ListView {
        id: list

        model: page.rules
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.connection.state !== "connected"
            icon.name: "view-list-details"
            text: Words.devicesRulesNotConnected
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.connection.state === "connected" && !page.rules.loaded && page.rules.problem.length === 0
            icon.name: "view-list-details"
            text: Words.devicesLoadingRules
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.connection.state === "connected" && page.rules.loaded && list.count === 0
            icon.name: "view-list-details"
            text: Words.devicesNoRules
            explanation: Words.devicesNoRulesExplained
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property int ruleId
            required property string ruleText
            required property string target
            required property string targetText
            required property string deviceName
            required property string vendor
            required property string product
            required property string deviceId
            required property string reach
            required property string reachText
            required property string port
            required property string kindsText
            required property bool conditional
            required property string comment
            required property string reason
            required property string label
            required property bool readable

            property bool expanded: false

            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property string title: {
                if (!readable) {
                    return Words.devicesRuleNotUnderstood;
                }
                if (reach === "everyDevice") {
                    return Words.devicesEveryDevice;
                }
                return label.length > 0 ? label : Words.devicesMatchingDevices;
            }
            readonly property string decision: readable ? DevicesText.ruleDecision(targetText, reachText) : reason
            readonly property string details: {
                const parts = [];
                if (port.length > 0) {
                    parts.push(DevicesText.port(port));
                }
                if (kindsText.length > 0) {
                    parts.push(kindsText);
                }
                if (conditional) {
                    parts.push(Words.devicesUnderCondition);
                }
                if (comment.length > 0) {
                    parts.push(comment);
                }
                return parts.join(" · ");
            }

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: DevicesText.ruleAccessible(index + 1, title, decision)
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: page.targetIcon(row.target)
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
                        text: row.title
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.decision
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font.bold: true
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: row.maker.length > 0 || row.deviceId.length > 0
                        text: row.maker.length > 0 ? DevicesText.makerAndId(row.maker, row.deviceId) : row.deviceId
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: row.details.length > 0
                        text: row.details
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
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

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: row.expanded ? Words.devicesHideRuleText : Words.devicesShowRuleText
                            icon.name: "code-context"
                            visible: row.readable
                            onTriggered: row.expanded = !row.expanded
                        },
                        Kirigami.Action {
                            text: Words.devicesDelete
                            icon.name: "edit-delete"
                            enabled: !page.rules.busy && !page.connection.busy
                            onTriggered: {
                                page.begin(row.ruleId, row.label);
                                page.rules.removeRule(row.ruleId, false);
                            }
                        }
                    ]
                }
            }
        }
    }
}
