import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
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

    title: page.rules.found ? i18nc("@title %1 is the name of a preset", "Rule Text of “%1”", page.rules.presetName) : i18nc("@title", "Rule Text")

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
        message.text = text;
        message.visible = true;
    }

    function problemText(key, detail) {
        switch (key) {
        case "invalidRule":
            return i18nc("@info %1 is the rule parser's message, naming the line, column and word", "Not saved: this is not a rule: %1", detail);
        case "nul":
            return i18nc("@info", "Not saved: the text holds a NUL character, which rule text cannot have.");
        case "tooLarge":
            return i18nc("@info", "Not saved: a preset holds at most 1 MiB of rules.");
        case "tooManyRules":
            return i18nc("@info", "Not saved: a preset holds at most 10 000 rules.");
        default:
            return "";
        }
    }

    function failureText(key, detail) {
        switch (key) {
        case "notFound":
            return i18nc("@info", "That preset no longer exists.");
        case "changed":
            return i18nc("@info", "The preset changed elsewhere while this text was open, so it was not saved. Discard your changes to see the preset as it is now.");
        case "unwritable":
            return i18nc("@info %1 is the system's error message", "The change was not saved: %1", detail);
        default:
            return page.problemText(key, detail) || i18nc("@info %1 is the system's error message", "The change was not made: %1", detail);
        }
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

        function onEdited(action, key, detail, names, position) {
            if (action !== "text" || !page.saving) {
                return;
            }
            page.saving = false;
            switch (key) {
            case "":
                page.load();
                page.show(Kirigami.MessageType.Positive, page.isActive ? i18nc("@info", "Saved. USBGuard's rules change when the preset is applied.") : i18nc("@info", "Saved in the preset. USBGuard's rules do not change."));
                break;
            case "lockout":
                page.lockoutNames = names;
                lockoutDialog.open();
                break;
            default:
                page.show(Kirigami.MessageType.Error, page.failureText(key, detail));
            }
        }
    }

    actions: [
        Kirigami.Action {
            text: i18nc("@action:button", "Save")
            icon.name: "document-save"
            enabled: page.canSave
            shortcut: StandardKey.Save
            tooltip: i18nc("@info:tooltip", "Save the text in the preset")
            onTriggered: page.save(false)
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Discard Changes")
            icon.name: "edit-undo"
            enabled: page.changed
            onTriggered: {
                message.visible = false;
                page.rules.reload();
                page.load();
            }
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Apply…")
            icon.name: "dialog-ok-apply"
            visible: page.isActive && page.active.status === "modified"
            enabled: !page.changed && page.connection.state === "connected" && page.connection.protection !== "paused" && !page.active.busy && page.rules.unreadableLines === 0
            tooltip: page.changed ? i18nc("@info:tooltip", "Save or discard your changes first") : i18nc("@info:tooltip", "Make the rules USBGuard has this preset's")
            onTriggered: page.applyRequested(page.rules.presetId, page.rules.presetName)
        }
    ]

    KirigamiDialogs.PromptDialog {
        id: lockoutDialog

        title: i18nc("@title:window", "Save rules that stop every keyboard and mouse?")
        subtitle: i18nc("@info %1 is a list of device names, one per line", "With these rules no keyboard or mouse would keep working once this preset is applied and they are plugged in again. You may not be able to allow anything again from this computer.\n\nThese would stop working:\n%1", page.lockoutNames)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Save Anyway")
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

        title: i18nc("@title:window", "Discard your changes?")
        subtitle: i18nc("@info", "The rule text was changed and not saved. Going back discards the changes.")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Discard")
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
            text: i18nc("@info", "That preset no longer exists.")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.isActive && page.active.status === "modified" && !page.changed
            type: Kirigami.MessageType.Information
            text: i18nc("@info %1 is the name of a preset", "“%1” is the active preset and has changed: the rules USBGuard has are not these until you apply it.", page.rules.presetName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        QQC2.Label {
            Layout.fillWidth: true
            visible: page.rules.found
            wrapMode: Text.Wrap
            opacity: 0.8
            text: i18nc("@info", "One rule per line in USBGuard's rule language; lines starting with # are comments. USBGuard checks the rules from the top and the first that matches a device decides it. Saving keeps the text in the preset; USBGuard's rules change only when the preset is applied.")
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.checked && page.rules.textProblem.length > 0
            type: Kirigami.MessageType.Error
            text: page.problemText(page.rules.textProblem, page.rules.textProblemDetail)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: i18nc("@action:button", "Go to Error")
                    icon.name: "go-jump"
                    visible: page.rules.textProblemLine > 0
                    onTriggered: page.goToProblem()
                }
            ]
        }

        Kirigami.InlineMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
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
                placeholderText: i18nc("@info:placeholder", "allow id 1234:5678 name \"Example\"")
                Accessible.name: i18nc("@label:textbox", "Rule text")
                onTextChanged: checkTimer.restart()
            }
        }
    }
}
