import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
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

    title: i18nc("@title", "Rules")

    function targetLabel(key) {
        switch (key) {
        case "allow":
            return i18nc("@label what a rule does", "Allow");
        case "block":
            return i18nc("@label what a rule does", "Block");
        case "reject":
            return i18nc("@label what a rule does", "Reject");
        case "match":
            return i18nc("@label a rule that decides nothing", "Match only");
        case "device":
            return i18nc("@label a rule that decides nothing", "Device only");
        default:
            return i18nc("@label a rule this app cannot read", "Unreadable rule");
        }
    }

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

    function reachLabel(key) {
        switch (key) {
        case "everyDevice":
            return i18nc("@info the rule matches every device", "every device");
        case "thisUnit":
            return i18nc("@info the rule matches one device by its serial number", "this device only");
        case "anyOfModel":
            return i18nc("@info the rule names a model and no serial number", "any device of this model");
        case "narrowed":
            return i18nc("@info the rule matches devices by something other than a model", "devices that match");
        case "noDevice":
            return i18nc("@info the rule matches nothing: its ID has capital letters, and USBGuard only matches an ID written in lower case", "no device (its ID is not in lower case)");
        default:
            return "";
        }
    }

    function kindLabel(key) {
        switch (key) {
        case "keyboard":
            return i18nc("@label kind of USB device", "Keyboard");
        case "mouse":
            return i18nc("@label kind of USB device", "Mouse");
        case "input":
            return i18nc("@label kind of USB device", "Input device");
        case "storage":
            return i18nc("@label kind of USB device", "Storage");
        case "hub":
            return i18nc("@label kind of USB device", "Hub");
        case "bluetooth":
            return i18nc("@label kind of USB device", "Bluetooth adapter");
        case "audio":
            return i18nc("@label kind of USB device", "Audio");
        case "camera":
            return i18nc("@label kind of USB device", "Camera");
        case "printer":
            return i18nc("@label kind of USB device", "Printer");
        case "network":
            return i18nc("@label kind of USB device", "Network or modem");
        case "smartCard":
            return i18nc("@label kind of USB device", "Smart card reader");
        default:
            return i18nc("@label kind of USB device", "Other device");
        }
    }

    function kindsLabel(keys) {
        return keys.split(",").filter(key => key.length > 0).map(key => page.kindLabel(key)).join(", ");
    }

    function nameOf(label) {
        return label.length > 0 ? label : i18nc("@item a rule that names no device", "this rule");
    }

    function problemText() {
        if (page.rules.problem === "denied") {
            return i18nc("@info", "The rules cannot be listed: the system refused to show them.");
        }
        return i18nc("@info %1 is the system's error message", "The rules cannot be listed: %1", page.rules.problemDetail);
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

    function lockoutText() {
        const why = page.lockoutCertain ? i18nc("@info %1 is a device name", "Deleting the rule for “%1” leaves no keyboard or mouse that is known to keep working after it is plugged in again. You may not be able to allow anything again from this computer.", page.actingLabel) : i18nc("@info %1 is a device name", "Deleting the rule for “%1” may leave no keyboard or mouse working after it is plugged in again, depending on conditions in the rules. You may not be able to allow anything again from this computer.", page.actingLabel);
        return i18nc("@info %1 is why deleting is risky, %2 a list of device names, one per line", "%1\n\nThese would stop working:\n%2", why, page.lockoutNames);
    }

    function finished(ruleId, result, detail, names) {
        const rule = page.actingLabel;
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
        case "denied":
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is a device name", "The rule for “%1” was not deleted: the password prompt was refused or cancelled.", rule));
            break;
        case "notRunning":
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is a device name", "The rule for “%1” was not deleted: the USBGuard service is not running.", rule));
            break;
        case "changed":
            page.show(Kirigami.MessageType.Warning, i18nc("@info %1 is a device name", "The rules changed while the list was open, so the rule for “%1” was not deleted. The list is up to date now; delete it again if you still want to.", rule));
            break;
        case "busy":
            break;
        default:
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is a device name, %2 the system's error message", "The rule for “%1” was not deleted: %2", rule, detail));
        }
    }

    Component.onCompleted: page.rules.refresh()

    Connections {
        target: page.rules

        function onRemovalFinished(ruleId, result, detail, names) {
            page.finished(ruleId, result, detail, names);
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
            text: i18nc("@info", "Waiting for the password prompt…")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.problem.length > 0
            type: Kirigami.MessageType.Error
            text: page.problemText()
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: i18nc("@action:button", "Retry")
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

        title: page.lockoutCertain ? i18nc("@title:window", "Delete the Rule for Your Only Keyboard or Mouse?") : i18nc("@title:window", "Delete the Rule for a Keyboard or Mouse?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: page.lockoutText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Delete Anyway")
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
            text: i18nc("@info", "The rules are shown while USBGuard is connected")
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.connection.state === "connected" && !page.rules.loaded && page.rules.problem.length === 0
            icon.name: "view-list-details"
            text: i18nc("@info", "Loading the rules…")
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.connection.state === "connected" && page.rules.loaded && list.count === 0
            icon.name: "view-list-details"
            text: i18nc("@info", "There are no rules")
            explanation: i18nc("@info", "A rule is added when you use Allow Always or Block on a device.")
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property int ruleId
            required property string ruleText
            required property string target
            required property string deviceName
            required property string vendor
            required property string product
            required property string deviceId
            required property string reach
            required property string port
            required property string kinds
            required property bool conditional
            required property string comment
            required property string reason
            required property string label
            required property bool readable

            property bool expanded: false

            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property string title: {
                if (!readable) {
                    return i18nc("@title a rule this app cannot read", "Rule not understood");
                }
                if (reach === "everyDevice") {
                    return i18nc("@title a rule that matches every device", "Every device");
                }
                return label.length > 0 ? label : i18nc("@title a rule that names no device", "Devices that match this rule");
            }
            readonly property string decision: readable ? i18nc("@info %1 is Allow, Block or Reject, %2 which devices", "%1 %2", page.targetLabel(target), page.reachLabel(reach)) : reason
            readonly property string details: {
                const parts = [];
                if (port.length > 0) {
                    parts.push(i18nc("@info %1 is a port name", "Port %1", port));
                }
                if (kinds.length > 0) {
                    parts.push(page.kindsLabel(kinds));
                }
                if (conditional) {
                    parts.push(i18nc("@info the rule has an if clause", "Only under a condition"));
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
            Accessible.name: i18nc("@info accessible name of a rule: %1 position, %2 device, %3 what it does", "Rule %1, %2, %3", index + 1, title, decision)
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
                        text: row.maker.length > 0 ? i18nc("@info %1 vendor and product from the USB ID database, %2 the USB ID", "%1 (%2)", row.maker, row.deviceId) : row.deviceId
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
                        Accessible.name: i18nc("@label accessible name of the rule's text", "Rule text")
                    }
                }

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: row.expanded ? i18nc("@action:button", "Hide Rule Text") : i18nc("@action:button", "Show Rule Text")
                            icon.name: "code-context"
                            visible: row.readable
                            onTriggered: row.expanded = !row.expanded
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Delete")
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
