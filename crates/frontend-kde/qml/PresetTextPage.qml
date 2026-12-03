import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: applicationWindow() is Kirigami's, which qmllint cannot resolve
// qmllint disable unqualified

// A preset as rule text, the advanced view: the whole preset in USBGuard's rule language, one rule per line, with its
// comments. Text that is not rules cannot be saved, and the message above the text says on which line, column and
// word it fails. Saving keeps the preset's id and name and writes nothing to USBGuard; the rules list shows the same
// preset, clauses it does not describe included.
Kirigami.Page {
    id: page

    required property DaemonConnection connection
    required property PresetRules rules
    required property ActivePreset active

    // Apply the preset: the Presets page shows what changes and applies it.
    signal applyRequested(string id, string name)

    // The text as saved when the page loaded it or saved it last: what a save expects to replace.
    property string original: ""
    property string lockoutNames: ""
    // The text was saved with a lock-out confirmed, or is being saved.
    property bool saving: false

    readonly property bool changed: textArea.text !== page.original
    readonly property bool checked: !checkTimer.running
    readonly property bool valid: page.checked && page.rules.textProblem.length === 0
    readonly property bool canSave: page.rules.found && page.changed && page.valid && !page.rules.busy
    readonly property bool isActive: page.rules.found && page.rules.presetId === page.active.activeId

    title: page.rules.found ? PresetsText.ruleTextOf(page.rules.presetName) : Words.presetsRuleTextTitle

    function load() {
        page.original = page.rules.text();
        textArea.text = page.original;
        checkTimer.stop();
        page.rules.checkText(textArea.text);
    }

    function save(confirmed) {
        message.visible = false;
        page.saving = true;
        page.rules.saveText(textArea.text, page.original, confirmed);
    }

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    // Puts the cursor where the parser stopped.
    function goToProblem() {
        const lines = textArea.text.split("\n");
        let at = 0;
        for (let i = 0; i < page.rules.textProblemLine - 1 && i < lines.length; i++) {
            at += lines[i].length + 1;
        }
        textArea.cursorPosition = Math.min(at + Math.max(page.rules.textProblemColumn - 1, 0), textArea.length);
        textArea.forceActiveFocus();
    }

    Component.onCompleted: {
        page.rules.reload();
        page.load();
    }

    onBackRequested: event => {
        if (page.changed) {
            event.accepted = true;
            discardDialog.open();
        }
    }

    Timer {
        id: checkTimer

        interval: 300
        onTriggered: page.rules.checkText(textArea.text)
    }

    Connections {
        target: page.rules

        function onEdited(action, key, names, position, text) {
            if (action !== "text" || !page.saving) {
                return;
            }
            page.saving = false;
            switch (key) {
            case "":
                page.load();
                page.show(Kirigami.MessageType.Positive, page.isActive ? Words.presetsSavedActive : Words.presetsSavedInactive);
                break;
            case "lockout":
                page.lockoutNames = names;
                lockoutDialog.open();
                break;
            default:
                page.show(Kirigami.MessageType.Error, text);
            }
        }
    }

    actions: [
        Kirigami.Action {
            text: Words.presetsSave
            icon.name: "document-save"
            enabled: page.canSave
            shortcut: StandardKey.Save
            tooltip: Words.presetsSaveTextHint
            onTriggered: page.save(false)
        },
        Kirigami.Action {
            text: Words.presetsDiscardChangesNow
            icon.name: "edit-undo"
            enabled: page.changed
            onTriggered: {
                message.visible = false;
                page.rules.reload();
                page.load();
            }
        },
        Kirigami.Action {
            text: Words.presetsApplyAsks
            icon.name: "dialog-ok-apply"
            visible: page.isActive && page.active.status === "modified"
            enabled: !page.changed && page.connection.state === "connected" && page.connection.protection !== "paused" && !page.active.busy && page.rules.unreadableLines === 0
            tooltip: page.changed ? Words.presetsSaveOrDiscardFirst : Words.presetsApplyHint
            onTriggered: page.applyRequested(page.rules.presetId, page.rules.presetName)
        }
    ]

    PlainPromptDialog {
        id: lockoutDialog

        title: LockoutText.presetTextTitle()
        plainSubtitle: LockoutText.presetTextText(page.lockoutNames)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsSaveAnyway
                icon.name: "dialog-warning"
                onTriggered: {
                    lockoutDialog.close();
                    page.save(true);
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: discardDialog

        title: Words.presetsDiscardYoursTitle
        subtitle: Words.presetsDiscardText
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsDiscard
                icon.name: "edit-delete-remove"
                onTriggered: {
                    discardDialog.close();
                    textArea.text = page.original;
                    applicationWindow().pageStack.pop();
                }
            }
        ]
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Kirigami.Units.smallSpacing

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
            visible: page.isActive && page.active.status === "modified" && !page.changed
            type: Kirigami.MessageType.Information
            text: PresetsText.changedActive(page.rules.presetName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: page.rules.found
            wrapMode: Text.Wrap
            color: Kirigami.Theme.disabledTextColor
            text: Words.presetsTextExplained
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.checked && page.rules.textProblem.length > 0
            type: Kirigami.MessageType.Error
            text: page.rules.textProblemText
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.presetsGoToError
                    icon.name: "go-jump"
                    visible: page.rules.textProblemLine > 0
                    onTriggered: page.goToProblem()
                }
            ]
        }

        PlainMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
        }

        QQC2.ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            enabled: page.rules.found

            QQC2.TextArea {
                id: textArea

                font: Kirigami.Theme.fixedWidthFont
                wrapMode: TextEdit.NoWrap
                textFormat: TextEdit.PlainText
                selectByMouse: true
                persistentSelection: true
                placeholderText: Words.presetsRulesPlaceholder
                Accessible.name: Words.presetsRuleTextAccessible
                onTextChanged: checkTimer.restart()
            }
        }
    }
}
