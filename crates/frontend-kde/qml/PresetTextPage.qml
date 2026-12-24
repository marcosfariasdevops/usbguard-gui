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

    // Apply the preset: the Presets page shows what changes and applies it.
    signal applyRequested(string id)

    // The text is being saved: a lock-out question asked meanwhile is this page's.
    property bool saving: false
    // Why the text cannot be saved shows once the user paused typing.
    readonly property bool checked: !checkTimer.running

    title: page.rules.found ? PresetsText.ruleTextOf(page.rules.presetName) : Words.presetsRuleTextTitle

    // What the text offers (Save, Discard, Apply) is core's, from what is typed against what was loaded.
    function load() {
        textArea.text = page.rules.loadText();
        checkTimer.stop();
    }

    // Saves the text. Text that would leave no keyboard or mouse waits for the session's question (lockoutDialog).
    function save() {
        message.visible = false;
        page.saving = true;
        page.rules.saveText();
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
        page.rules.opened();
        page.load();
    }

    onBackRequested: event => {
        if (page.rules.unsaved) {
            event.accepted = true;
            discardDialog.open();
        }
    }

    Timer {
        id: checkTimer

        interval: 300
    }

    Connections {
        target: page.rules

        // a save that went through gives the text back in the form the preset keeps
        function onTextLoaded(text) {
            textArea.text = text;
            checkTimer.stop();
        }

        // what saving ended with and how it is shown (tone) are the session's
        function onEdited(action, key, position, text, tone) {
            if (action !== "text" || !page.saving) {
                return;
            }
            page.saving = false;
            switch (key) {
            case "":
                message.tell(tone, text);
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
            text: Words.presetsSave
            icon.name: "document-save"
            enabled: page.rules.canSave
            shortcut: StandardKey.Save
            tooltip: Words.presetsSaveTextHint
            onTriggered: page.save()
        },
        Kirigami.Action {
            text: Words.presetsDiscardChangesNow
            icon.name: "edit-undo"
            enabled: page.rules.canDiscard
            onTriggered: {
                message.visible = false;
                page.rules.reload();
                page.load();
            }
        },
        Kirigami.Action {
            text: Words.presetsApplyAsks
            icon.name: "dialog-ok-apply"
            // whether the rules moved away from this preset, and whether Apply can be asked now, are the session's
            visible: page.rules.modified
            enabled: page.rules.canApplyText
            tooltip: page.rules.unsaved ? Words.presetsSaveOrDiscardFirst : Words.presetsApplyHint
            onTriggered: page.applyRequested(page.rules.presetId)
        },
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    header: StateBanners {
        connection: page.connection
        host: page
    }

    QuestionDialog {
        id: lockoutDialog

        asking: "edit"
        mine: page.saving
        confirmIcon: "dialog-warning"
    }

    KirigamiDialogs.PromptDialog {
        id: discardDialog

        maximumWidth: Kirigami.Units.gridUnit * 25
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
                    page.load();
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
            visible: page.rules.modifiedNotice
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
                onTextChanged: {
                    page.rules.typeText(textArea.text);
                    checkTimer.restart();
                }
            }
        }
    }
}
