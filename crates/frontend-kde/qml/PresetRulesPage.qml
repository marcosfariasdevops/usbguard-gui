import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound, and applicationWindow() is Kirigami's, which qmllint cannot resolve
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
    // The pending change turns a rule on, rather than off.
    readonly property bool enabling: page.pendingTarget === "on"

    readonly property bool isActive: page.rules.found && page.rules.presetId === page.active.activeId
    readonly property bool canEdit: page.rules.found && !page.rules.busy

    title: page.rules.found ? PresetsText.rulesOf(page.rules.presetName) : Words.presetsRulesTitle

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

    function nameOf(label) {
        return label.length > 0 ? label : Words.presetsThisRule;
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

    function confirmText() {
        switch (page.pendingAction) {
        case "delete":
            return Words.presetsDeleteAnyway;
        case "enabled":
            return page.pendingTarget === "on" ? Words.presetsEnableAnyway : Words.presetsDisableAnyway;
        case "moveUp":
        case "moveDown":
            return Words.presetsMoveAnyway;
        default:
            return Words.presetsChangeAnyway;
        }
    }

    Component.onCompleted: page.rules.reload()

    Connections {
        target: page.rules

        function onEdited(action, key, names, position, text) {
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
                page.show(key === "atEdge" ? Kirigami.MessageType.Information : Kirigami.MessageType.Error, text);
            }
        }
    }

    actions: [
        Kirigami.Action {
            text: Words.presetsAddRule
            icon.name: "list-add"
            enabled: page.canEdit
            onTriggered: page.openAdd()
        },
        Kirigami.Action {
            text: Words.presetsEditAsText
            icon.name: "text-plain"
            enabled: page.rules.found
            tooltip: Words.presetsEditAsTextHint
            onTriggered: page.textRequested()
        },
        Kirigami.Action {
            text: Words.presetsApplyAsks
            icon.name: "dialog-ok-apply"
            visible: page.isActive && page.active.status === "modified"
            enabled: page.connection.state === "connected" && page.connection.protection !== "paused" && !page.active.busy && page.rules.unreadableLines === 0
            tooltip: Words.presetsApplyHint
            onTriggered: page.applyRequested(page.rules.presetId, page.rules.presetName)
        }
    ]

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.rules.found
            type: Kirigami.MessageType.Warning
            text: Words.presetsPresetGone
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.busy
            type: Kirigami.MessageType.Information
            text: Words.presetsCheckingDevices
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.isActive && page.active.status === "modified"
            type: Kirigami.MessageType.Information
            text: PresetsText.changedActive(page.rules.presetName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.rules.unreadableLines > 0
            type: Kirigami.MessageType.Warning
            text: PresetsText.unreadable(page.rules.unreadableLines)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.presetsEditAsText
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
            text: Words.presetsOrderExplained
        }
    }

    PlainPromptDialog {
        id: lockoutDialog

        title: LockoutText.changeTitle(page.pendingAction, page.enabling)
        plainSubtitle: LockoutText.changeText(page.pendingLabel, page.lockoutNames)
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

        title: Words.presetsDeleteRuleTitle
        plainSubtitle: PresetsText.deleteRuleText(page.pendingLabel)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsDelete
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
        readonly property string problemText: typed.checked ? page.rules.ruleProblemText(ruleField.text) : ""
        readonly property bool canAdd: typed.checked ? addDialog.problemKey.length === 0 : deviceBox.currentIndex >= 0

        title: Words.presetsAddRuleTitle
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsAdd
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
                text: Words.presetsAddedLast
            }

            QQC2.RadioButton {
                id: fromDevice

                text: Words.presetsFromDevice
                enabled: page.connection.state === "connected"
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true
                enabled: fromDevice.checked

                QQC2.ComboBox {
                    id: deviceBox

                    Kirigami.FormData.label: Words.presetsDevice
                    Layout.fillWidth: true
                    model: page.connection
                    textRole: "label"
                    valueRole: "handle"
                    Accessible.name: Words.presetsDeviceAccessible
                }

                QQC2.CheckBox {
                    id: onlyPort

                    text: Words.presetsOnlyPort
                }
            }

            QQC2.RadioButton {
                id: typed

                text: Words.presetsTypeRule
            }

            QQC2.TextField {
                id: ruleField

                Layout.fillWidth: true
                enabled: typed.checked
                font: Kirigami.Theme.fixedWidthFont
                placeholderText: Words.presetsRulePlaceholder
                Accessible.name: Words.presetsRuleAccessible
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
            text: Words.presetsNoRules
            explanation: Words.presetsNoRulesExplained
            helpfulAction: Kirigami.Action {
                text: Words.presetsAddRule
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
            required property string label
            required property bool disabled

            property bool expanded: false

            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property string title: {
                if (reach === "everyDevice") {
                    return Words.presetsEveryDevice;
                }
                return label.length > 0 ? label : Words.presetsMatchingDevices;
            }
            readonly property string decision: PresetsText.decision(targetText, reachText)
            readonly property string details: PresetsText.details(disabled, port, kindsText, conditional, comment)

            width: ListView.view.width
            hoverEnabled: false
            down: false
            highlighted: ListView.isCurrentItem

            Accessible.role: Accessible.ListItem
            Accessible.name: PresetsText.ruleAccessible(index + 1, title, decision, disabled)
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                QQC2.Label {
                    Layout.alignment: Qt.AlignTop
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 1.5
                    horizontalAlignment: Text.AlignRight
                    text: PresetsText.position(row.index + 1)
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
                        text: row.maker.length > 0 ? PresetsText.maker(row.maker, row.deviceId) : row.deviceId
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
                        Accessible.name: Words.presetsRuleTextAccessible
                    }
                }

                QQC2.Switch {
                    Layout.alignment: Qt.AlignVCenter
                    checked: !row.disabled
                    enabled: page.canEdit
                    Accessible.name: PresetsText.ruleEnabled(page.nameOf(row.label))
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.text: checked ? Words.presetsEnabledHint : Words.presetsDisabledHint
                    onToggled: page.begin("enabled", row.index, row.rawText, checked ? "on" : "off", row.label)
                    // every edit, a refused one too, rebuilds the list, so the switch shows what is stored
                }

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: Words.presetsMoveUp
                            icon.name: "go-up"
                            displayHint: Kirigami.DisplayHint.IconOnly
                            tooltip: Words.presetsMoveUpHint
                            enabled: page.canEdit && row.index > 0
                            onTriggered: page.begin("moveUp", row.index, row.rawText, "", row.label)
                        },
                        Kirigami.Action {
                            text: Words.presetsMoveDown
                            icon.name: "go-down"
                            displayHint: Kirigami.DisplayHint.IconOnly
                            tooltip: Words.presetsMoveDownHint
                            enabled: page.canEdit && row.index < list.count - 1
                            onTriggered: page.begin("moveDown", row.index, row.rawText, "", row.label)
                        },
                        Kirigami.Action {
                            text: Words.presetsChangeTo
                            icon.name: "document-edit"
                            enabled: page.canEdit

                            Kirigami.Action {
                                text: Words.presetsAllow
                                icon.name: "emblem-success"
                                checkable: true
                                checked: row.target === "allow"
                                onTriggered: page.begin("target", row.index, row.rawText, "allow", row.label)
                            }

                            Kirigami.Action {
                                text: Words.presetsBlock
                                icon.name: "emblem-locked"
                                checkable: true
                                checked: row.target === "block"
                                onTriggered: page.begin("target", row.index, row.rawText, "block", row.label)
                            }

                            Kirigami.Action {
                                text: Words.presetsReject
                                icon.name: "emblem-error"
                                checkable: true
                                checked: row.target === "reject"
                                onTriggered: page.begin("target", row.index, row.rawText, "reject", row.label)
                            }
                        },
                        Kirigami.Action {
                            text: row.expanded ? Words.presetsHideRuleText : Words.presetsShowRuleText
                            icon.name: "code-context"
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            onTriggered: row.expanded = !row.expanded
                        },
                        Kirigami.Action {
                            text: Words.presetsDeleteAsks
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
