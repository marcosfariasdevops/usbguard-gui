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

    // Apply the preset: the Presets page shows what changes and applies it.
    signal applyRequested(string id)
    // Edit the whole preset as rule text, on the next page.
    signal textRequested

    // The edit to send, once Delete's question is answered: what it is and to which rule.
    property string pendingAction: ""
    property int pendingPosition: -1
    property string pendingText: ""
    property string pendingTarget: ""
    property string pendingLabel: ""
    // An edit this page sent waits for its answer: a lock-out question asked meanwhile is this page's.
    property bool editing: false

    // Whether a rule can be added, changed, moved or deleted now is the session's.
    readonly property bool canEdit: page.rules.canEdit

    title: page.rules.found ? PresetsText.rulesOf(page.rules.presetName) : Words.presetsRulesTitle

    // Sends the pending edit. One that would leave no keyboard or mouse waits for the session's question (lockoutDialog).
    function send() {
        message.visible = false;
        page.editing = true;
        switch (page.pendingAction) {
        case "target":
            page.rules.setTarget(page.pendingPosition, page.pendingText, page.pendingTarget);
            break;
        case "enabled":
            page.rules.setEnabled(page.pendingPosition, page.pendingText, page.pendingTarget === "on");
            break;
        case "delete":
            page.rules.removeRule(page.pendingPosition, page.pendingText);
            break;
        case "moveUp":
        case "moveDown":
            page.rules.moveRule(page.pendingPosition, page.pendingText, page.pendingAction === "moveUp");
            break;
        case "addRule":
            page.rules.addRule(page.pendingText);
            break;
        case "addDevice":
            page.rules.addDevice(page.pendingPosition, page.pendingTarget === "port");
            break;
        }
    }

    function begin(action, position, text, target, label) {
        page.pendingAction = action;
        page.pendingPosition = position;
        page.pendingText = text;
        page.pendingTarget = target;
        page.pendingLabel = label;
        page.send();
    }

    // Which way the form opens on is core's.
    function openAdd() {
        ruleField.text = "";
        deviceBox.currentIndex = deviceBox.count > 0 ? 0 : -1;
        typed.checked = page.rules.addForm(deviceBox.count, page.connection.connected).typed;
        fromDevice.checked = !typed.checked;
        onlyPort.checked = false;
        addDialog.open();
    }

    function add() {
        addDialog.close();
        if (typed.checked) {
            page.begin("addRule", -1, ruleField.text, "", PresetsText.ruleName(""));
        } else {
            page.begin("addDevice", deviceBox.currentValue, "", onlyPort.checked ? "port" : "", PresetsText.ruleName(deviceBox.currentText));
        }
    }

    Component.onCompleted: page.rules.opened()

    Connections {
        target: page.rules

        function onEdited(action, key, position, text, tone) {
            page.editing = false;
            switch (key) {
            case "":
                if (position >= 0) {
                    list.currentIndex = position;
                    list.positionViewAtIndex(position, ListView.Contain);
                }
                break;
            case "lockout":
                // the user cancelled the lock-out question
                break;
            default:
                message.tell(tone, text);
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
            // whether the rules moved away from this preset, and whether Apply can be asked now, are the session's
            visible: page.rules.modified
            enabled: page.rules.canApply
            tooltip: Words.presetsApplyHint
            onTriggered: page.applyRequested(page.rules.presetId)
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
            visible: page.rules.modified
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

    QuestionDialog {
        id: lockoutDialog

        asking: "edit"
        mine: page.editing
        confirmIcon: "dialog-warning"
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
                    page.send();
                }
            }
        ]
    }

    KirigamiDialogs.Dialog {
        id: addDialog

        // what the form offers as it is filled in is core's: {fromDevice, deviceFields, ruleField, problem, canAdd}
        readonly property var form: page.rules.addState(typed.checked, ruleField.text, deviceBox.currentIndex, deviceBox.count, page.connection.connected, page.canEdit)

        title: Words.presetsAddRuleTitle
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsAdd
                icon.name: "list-add"
                enabled: addDialog.form.canAdd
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
                enabled: addDialog.form.fromDevice
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true
                enabled: addDialog.form.deviceFields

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
                enabled: addDialog.form.ruleField
                font: Kirigami.Theme.fixedWidthFont
                placeholderText: Words.presetsRulePlaceholder
                Accessible.name: Words.presetsRuleAccessible
                onAccepted: {
                    if (addDialog.form.canAdd) {
                        page.add();
                    }
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: text.length > 0
                wrapMode: Text.Wrap
                color: Kirigami.Theme.negativeTextColor
                text: addDialog.form.problem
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
            // what heads the row: the name or ID the rule names, or the words for a rule that names none
            required property string title
            // the vendor and product from the USB ID database, the ones that are known
            required property string maker
            // the maker with the USB ID, or the ID alone
            required property string makerLine
            // what the rule does, and the facts in its line (empty for none), as core says them
            required property string decision
            required property string details
            // how a sentence names the rule: the name or ID it names, or the words for a rule that names none
            required property string sentenceName
            required property bool disabled
            // its place, what heads it, what it does and that it is disabled, as core says them
            required property string accessibleName
            // what it offers now, as the session says: Move up and down, and Change to's [{key, text, checked, markIcon}]
            required property bool canMoveUp
            required property bool canMoveDown
            required property var targets
            // what marks what the rule does, an icon name
            required property string markIcon

            property bool expanded: false

            // Change to's targets, one action each, as the row offers them
            Instantiator {
                id: targetActions

                model: row.targets

                Kirigami.Action {
                    required property var modelData

                    text: modelData.text
                    icon.name: modelData.markIcon
                    checkable: true
                    checked: modelData.checked
                    onTriggered: page.begin("target", row.index, row.rawText, modelData.key, row.sentenceName)
                }
            }

            width: ListView.view.width
            hoverEnabled: false
            down: false
            highlighted: ListView.isCurrentItem

            Accessible.role: Accessible.ListItem
            Accessible.name: accessibleName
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
                    source: row.markIcon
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
                        visible: text.length > 0
                        text: row.makerLine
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
                    Accessible.name: PresetsText.ruleEnabled(row.sentenceName)
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.text: checked ? Words.presetsEnabledHint : Words.presetsDisabledHint
                    onToggled: page.begin("enabled", row.index, row.rawText, checked ? "on" : "off", row.sentenceName)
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
                            enabled: row.canMoveUp
                            onTriggered: page.begin("moveUp", row.index, row.rawText, "", row.sentenceName)
                        },
                        Kirigami.Action {
                            text: Words.presetsMoveDown
                            icon.name: "go-down"
                            displayHint: Kirigami.DisplayHint.IconOnly
                            tooltip: Words.presetsMoveDownHint
                            enabled: row.canMoveDown
                            onTriggered: page.begin("moveDown", row.index, row.rawText, "", row.sentenceName)
                        },
                        Kirigami.Action {
                            text: Words.presetsChangeTo
                            icon.name: "document-edit"
                            enabled: page.canEdit
                            // the Instantiator owns them: they go with the row, or when its targets change
                            children: {
                                const made = [];
                                for (let at = 0; at < targetActions.count; at++) {
                                    made.push(targetActions.objectAt(at));
                                }
                                return made;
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
                                page.pendingLabel = row.sentenceName;
                                deleteDialog.open();
                            }
                        }
                    ]
                }
            }
        }
    }
}
