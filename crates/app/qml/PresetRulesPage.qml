import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The rules of one preset, in the order USBGuard decides in: the first rule that matches a device decides it. Rules are
// added (from a connected device or typed), given another target, moved and deleted here; each change is saved in the
// preset at once and nothing is written to USBGuard. When the preset is the active one it then shows modified, and
// Apply moves USBGuard's rules to it. Everything a rule says about a device is shown as plain text only.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PresetRules rules
    required property ActivePreset active

    // Apply the preset: the Presets page shows what changes and applies it.
    signal applyRequested(string id, string name)
    // Edit the whole preset as rule text, on the next page.
    signal textRequested

    // The last edit, to send again once the user confirmed a lock-out: what it was and to which rule.
    property string pendingAction: ""
    property int pendingPosition: -1
    property string pendingText: ""
    property string pendingTarget: ""
    property string pendingLabel: ""
    property string lockoutNames: ""

    readonly property bool isActive: page.rules.found && page.rules.presetId === page.active.activeId
    readonly property bool canEdit: page.rules.found && !page.rules.busy

    title: page.rules.found ? i18nc("@title %1 is the name of a preset", "Rules of “%1”", page.rules.presetName) : i18nc("@title", "Rules")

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
        default:
            return i18nc("@label a rule that decides nothing", "Device only");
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
        case "noDevice":
            return i18nc("@info the rule matches nothing: its ID has capital letters, and USBGuard only matches an ID written in lower case", "no device (its ID is not in lower case)");
        default:
            return i18nc("@info the rule matches devices by something other than a model", "devices that match");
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

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    // Sends the pending edit; `confirmed`: the user saw the lock-out.
    function send(confirmed) {
        message.visible = false;
        switch (page.pendingAction) {
        case "target":
            page.rules.setTarget(page.pendingPosition, page.pendingText, page.pendingTarget, confirmed);
            break;
        case "enabled":
            page.rules.setEnabled(page.pendingPosition, page.pendingText, page.pendingTarget === "on", confirmed);
            break;
        case "delete":
            page.rules.removeRule(page.pendingPosition, page.pendingText, confirmed);
            break;
        case "moveUp":
        case "moveDown":
            page.rules.moveRule(page.pendingPosition, page.pendingText, page.pendingAction === "moveUp", confirmed);
            break;
        case "addRule":
            page.rules.addRule(page.pendingText, confirmed);
            break;
        case "addDevice":
            page.rules.addDevice(page.pendingPosition, page.pendingTarget === "port", confirmed);
            break;
        }
    }

    function begin(action, position, text, target, label) {
        page.pendingAction = action;
        page.pendingPosition = position;
        page.pendingText = text;
        page.pendingTarget = target;
        page.pendingLabel = page.nameOf(label);
        page.send(false);
    }

    function openAdd() {
        ruleField.text = "";
        fromDevice.checked = page.connection.state === "connected" && page.connection.rowCount() > 0;
        typed.checked = !fromDevice.checked;
        onlyPort.checked = false;
        addDialog.open();
    }

    function add() {
        addDialog.close();
        if (typed.checked) {
            page.begin("addRule", -1, ruleField.text, "", "");
        } else {
            page.begin("addDevice", deviceBox.currentValue, "", onlyPort.checked ? "port" : "", deviceBox.currentText);
        }
    }

    function ruleProblemText(key, detail) {
        switch (key) {
        case "empty":
            return i18nc("@info", "Type a rule.");
        case "notOneRule":
            return i18nc("@info", "Type one rule, on one line.");
        case "invalidRule":
            return detail.length > 0 ? i18nc("@info %1 is the rule parser's message", "This is not a rule: %1", detail) : i18nc("@info", "This is not a rule.");
        case "notDeciding":
            return i18nc("@info", "A rule in a preset starts with allow, block or reject.");
        default:
            return "";
        }
    }

    function failureText(key, detail) {
        switch (key) {
        case "notFound":
            return i18nc("@info", "That preset no longer exists.");
        case "changed":
            return i18nc("@info", "The preset changed while the list was open, so nothing was changed. The list is up to date now; try again.");
        case "atEdge":
            return i18nc("@info", "The rule cannot move further.");
        case "gone":
            return i18nc("@info", "That device is no longer connected. Nothing was added.");
        case "tooLarge":
            return i18nc("@info", "Not saved: a preset holds at most 1 MiB of rules.");
        case "tooManyRules":
            return i18nc("@info", "Not saved: a preset holds at most 10 000 rules.");
        case "unwritable":
            return i18nc("@info %1 is the system's error message", "The change was not saved: %1", detail);
        case "empty":
        case "notOneRule":
        case "invalidRule":
        case "notDeciding":
            return page.ruleProblemText(key, detail);
        default:
            return i18nc("@info %1 is the system's error message", "The change was not made: %1", detail);
        }
    }

    function lockoutTitle() {
        switch (page.pendingAction) {
        case "delete":
            return i18nc("@title:window", "Delete the Rule for a Keyboard or Mouse?");
        case "enabled":
            return page.pendingTarget === "on" ? i18nc("@title:window", "Enable the Rule for a Keyboard or Mouse?") : i18nc("@title:window", "Disable the Rule for a Keyboard or Mouse?");
        case "target":
            return i18nc("@title:window", "Stop a Keyboard or Mouse?");
        default:
            return i18nc("@title:window", "Move the Rule for a Keyboard or Mouse?");
        }
    }

    function confirmText() {
        switch (page.pendingAction) {
        case "delete":
            return i18nc("@action:button", "Delete Anyway");
        case "enabled":
            return page.pendingTarget === "on" ? i18nc("@action:button", "Enable Anyway") : i18nc("@action:button", "Disable Anyway");
        case "moveUp":
        case "moveDown":
            return i18nc("@action:button", "Move Anyway");
        default:
            return i18nc("@action:button", "Change Anyway");
        }
    }

    Component.onCompleted: page.rules.reload()

    Connections {
        target: page.rules

        function onEdited(action, key, detail, names, position) {
            switch (key) {
            case "":
                if (position >= 0) {
                    list.currentIndex = position;
                    list.positionViewAtIndex(position, ListView.Contain);
                }
                break;
            case "lockout":
                page.lockoutNames = names;
                lockoutDialog.open();
                break;
            default:
                page.show(key === "atEdge" ? Kirigami.MessageType.Information : Kirigami.MessageType.Error, page.failureText(key, detail));
            }
        }
    }

    actions: [
        Kirigami.Action {
            text: i18nc("@action:button", "Add Rule…")
            icon.name: "list-add"
            enabled: page.canEdit
            onTriggered: page.openAdd()
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Edit as Text")
            icon.name: "text-plain"
            enabled: page.rules.found
            tooltip: i18nc("@info:tooltip", "Edit the whole preset in USBGuard's rule language, comments included")
            onTriggered: page.textRequested()
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Apply…")
            icon.name: "dialog-ok-apply"
            visible: page.isActive && page.active.status === "modified"
            enabled: page.connection.state === "connected" && page.connection.protection !== "paused" && !page.active.busy && page.rules.unreadableLines === 0
            tooltip: i18nc("@info:tooltip", "Make the rules USBGuard has this preset's")
            onTriggered: page.applyRequested(page.rules.presetId, page.rules.presetName)
        }
    ]

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.rules.found
            type: Kirigami.MessageType.Warning
            text: i18nc("@info", "That preset no longer exists.")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.busy
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Checking the connected devices…")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.isActive && page.active.status === "modified"
            type: Kirigami.MessageType.Information
            text: i18nc("@info %1 is the name of a preset", "“%1” is the active preset and has changed: the rules USBGuard has are not these until you apply it.", page.rules.presetName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.unreadableLines > 0
            type: Kirigami.MessageType.Warning
            text: i18ncp("@info", "%1 line of this preset is not understood. It is kept as written and not listed here, and the preset cannot be applied until it is fixed or removed.", "%1 lines of this preset are not understood. They are kept as written and not listed here, and the preset cannot be applied until they are fixed or removed.", page.rules.unreadableLines)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: i18nc("@action:button", "Edit as Text")
                    icon.name: "text-plain"
                    onTriggered: page.textRequested()
                }
            ]
        }

        PlainMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: page.rules.found
            wrapMode: Text.Wrap
            color: Kirigami.Theme.disabledTextColor
            text: i18nc("@info", "USBGuard checks these rules from the top: the first rule that matches a device decides it, and a device no rule matches gets the default for unknown devices. Changes are saved in the preset; USBGuard's rules change only when the preset is applied.")
        }
    }

    PlainPromptDialog {
        id: lockoutDialog

        title: page.lockoutTitle()
        plainSubtitle: i18nc("@info %1 is a device name, %2 a list of device names, one per line", "After this change to the rule for “%1”, no keyboard or mouse would keep working once this preset is applied and they are plugged in again. You may not be able to allow anything again from this computer.\n\nThese would stop working:\n%2", page.pendingLabel, page.lockoutNames)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: page.confirmText()
                icon.name: "dialog-warning"
                onTriggered: {
                    lockoutDialog.close();
                    page.send(true);
                }
            }
        ]
    }

    PlainPromptDialog {
        id: deleteDialog

        title: i18nc("@title:window", "Delete This Rule?")
        plainSubtitle: i18nc("@info %1 is a device name", "The rule for “%1” is removed from the preset. The rules USBGuard has now do not change until the preset is applied.", page.pendingLabel)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Delete")
                icon.name: "edit-delete"
                onTriggered: {
                    deleteDialog.close();
                    page.send(false);
                }
            }
        ]
    }

    KirigamiDialogs.Dialog {
        id: addDialog

        readonly property string problemKey: typed.checked ? page.rules.ruleProblem(ruleField.text) : ""
        readonly property string problemText: typed.checked ? page.ruleProblemText(addDialog.problemKey, page.rules.ruleProblemDetail(ruleField.text)) : ""
        readonly property bool canAdd: typed.checked ? addDialog.problemKey.length === 0 : deviceBox.currentIndex >= 0

        title: i18nc("@title:window", "Add Rule")
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Add")
                icon.name: "list-add"
                enabled: addDialog.canAdd && page.canEdit
                onTriggered: page.add()
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 28
                wrapMode: Text.Wrap
                text: i18nc("@info", "The rule is added last. Move it up if an earlier rule would decide the device first.")
            }

            QQC2.RadioButton {
                id: fromDevice

                text: i18nc("@option:radio", "Allow a connected device")
                enabled: page.connection.state === "connected"
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true
                enabled: fromDevice.checked

                QQC2.ComboBox {
                    id: deviceBox

                    Kirigami.FormData.label: i18nc("@label:listbox", "Device:")
                    Layout.fillWidth: true
                    model: page.connection
                    textRole: "label"
                    valueRole: "handle"
                    Accessible.name: i18nc("@label:listbox", "Device")
                }

                QQC2.CheckBox {
                    id: onlyPort

                    text: i18nc("@option:check", "Only in this port")
                }
            }

            QQC2.RadioButton {
                id: typed

                text: i18nc("@option:radio", "Type a rule")
            }

            QQC2.TextField {
                id: ruleField

                Layout.fillWidth: true
                enabled: typed.checked
                font: Kirigami.Theme.fixedWidthFont
                placeholderText: i18nc("@info:placeholder", "block id 1234:5678 name \"Example\"")
                Accessible.name: i18nc("@label:textbox", "Rule")
                onAccepted: {
                    if (addDialog.canAdd && page.canEdit) {
                        page.add();
                    }
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: typed.checked && ruleField.text.length > 0 && text.length > 0
                wrapMode: Text.Wrap
                color: Kirigami.Theme.negativeTextColor
                text: addDialog.problemText
            }
        }
    }

    ListView {
        id: list

        model: page.rules
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false
        currentIndex: -1

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.rules.found && list.count === 0
            icon.name: "view-list-details"
            text: i18nc("@info", "This preset has no rules")
            explanation: i18nc("@info", "Every device then gets the default for unknown devices. Add a rule for a connected device, or type one.")
            helpfulAction: Kirigami.Action {
                text: i18nc("@action:button", "Add Rule…")
                icon.name: "list-add"
                enabled: page.canEdit
                onTriggered: page.openAdd()
            }
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property string ruleText
            required property string rawText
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
            required property string label
            required property bool disabled

            property bool expanded: false

            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property string title: {
                if (reach === "everyDevice") {
                    return i18nc("@title a rule that matches every device", "Every device");
                }
                return label.length > 0 ? label : i18nc("@title a rule that names no device", "Devices that match this rule");
            }
            readonly property string decision: i18nc("@info %1 is Allow, Block or Reject, %2 which devices", "%1 %2", page.targetLabel(target), page.reachLabel(reach))
            readonly property string details: {
                const parts = [];
                if (disabled) {
                    parts.push(i18nc("@info the rule is disabled: kept in the preset, not applied", "Disabled, not applied"));
                }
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
            highlighted: ListView.isCurrentItem

            Accessible.role: Accessible.ListItem
            Accessible.name: i18nc("@info accessible name of a rule: %1 position, %2 device, %3 what it does", "Rule %1, %2, %3", index + 1, title, disabled ? i18nc("@info %1 is what the rule does, the rule is disabled", "%1, disabled", decision) : decision)
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                QQC2.Label {
                    Layout.alignment: Qt.AlignTop
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 1.5
                    horizontalAlignment: Text.AlignRight
                    text: i18nc("@info the place of a rule in the order, %1 a number", "%1.", row.index + 1)
                    color: Kirigami.Theme.disabledTextColor
                    Accessible.ignored: true
                }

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
                        color: row.disabled ? Kirigami.Theme.disabledTextColor : Kirigami.Theme.textColor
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
                        color: row.disabled ? Kirigami.Theme.disabledTextColor : Kirigami.Theme.textColor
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
                        visible: row.expanded
                        readOnly: true
                        selectByMouse: true
                        text: row.ruleText
                        textFormat: TextEdit.PlainText
                        wrapMode: TextEdit.WrapAnywhere
                        font: Kirigami.Theme.fixedWidthFont
                        Accessible.name: i18nc("@label accessible name of the rule's text", "Rule text")
                    }
                }

                QQC2.Switch {
                    Layout.alignment: Qt.AlignVCenter
                    checked: !row.disabled
                    enabled: page.canEdit
                    Accessible.name: i18nc("@option:check accessible name, %1 is a device name", "Rule enabled: %1", page.nameOf(row.label))
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.text: checked ? i18nc("@info:tooltip", "Enabled: USBGuard gets this rule when the preset is applied. Disable it to keep it in the preset without applying it.") : i18nc("@info:tooltip", "Disabled: kept in the preset, not applied. Enable it to apply it.")
                    onToggled: page.begin("enabled", row.index, row.rawText, checked ? "on" : "off", row.label)
                    // every edit, a refused one too, rebuilds the list, so the switch shows what is stored
                }

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: i18nc("@action:button", "Move Up")
                            icon.name: "go-up"
                            displayHint: Kirigami.DisplayHint.IconOnly
                            tooltip: i18nc("@info:tooltip", "Check this rule one place earlier")
                            enabled: page.canEdit && row.index > 0
                            onTriggered: page.begin("moveUp", row.index, row.rawText, "", row.label)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Move Down")
                            icon.name: "go-down"
                            displayHint: Kirigami.DisplayHint.IconOnly
                            tooltip: i18nc("@info:tooltip", "Check this rule one place later")
                            enabled: page.canEdit && row.index < list.count - 1
                            onTriggered: page.begin("moveDown", row.index, row.rawText, "", row.label)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Change To")
                            icon.name: "document-edit"
                            enabled: page.canEdit

                            Kirigami.Action {
                                text: i18nc("@action:inmenu what a rule does", "Allow")
                                icon.name: "emblem-success"
                                checkable: true
                                checked: row.target === "allow"
                                onTriggered: page.begin("target", row.index, row.rawText, "allow", row.label)
                            }

                            Kirigami.Action {
                                text: i18nc("@action:inmenu what a rule does", "Block")
                                icon.name: "emblem-locked"
                                checkable: true
                                checked: row.target === "block"
                                onTriggered: page.begin("target", row.index, row.rawText, "block", row.label)
                            }

                            Kirigami.Action {
                                text: i18nc("@action:inmenu what a rule does", "Reject")
                                icon.name: "emblem-error"
                                checkable: true
                                checked: row.target === "reject"
                                onTriggered: page.begin("target", row.index, row.rawText, "reject", row.label)
                            }
                        },
                        Kirigami.Action {
                            text: row.expanded ? i18nc("@action:button", "Hide Rule Text") : i18nc("@action:button", "Show Rule Text")
                            icon.name: "code-context"
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            onTriggered: row.expanded = !row.expanded
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Delete…")
                            icon.name: "edit-delete"
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            enabled: page.canEdit
                            onTriggered: {
                                page.pendingAction = "delete";
                                page.pendingPosition = row.index;
                                page.pendingText = row.rawText;
                                page.pendingTarget = "";
                                page.pendingLabel = page.nameOf(row.label);
                                deleteDialog.open();
                            }
                        }
                    ]
                }
            }
        }
    }
}
