import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The user's presets: named, complete rule sets kept as files in the data directory. Here they are made (empty, from
// the text of rules, from the devices that are allowed now, or imported from a rule file), renamed, copied, exported
// and deleted. A preset
// file that cannot be used is listed with the reason and left as it is. With the helper's store (ADR 0020) the files
// are drafts: Save puts one in the store behind a password, and only a saved preset is applied. Apply shows what changes, then moves the
// rules USBGuard has to the preset; the active preset shows modified when they drift apart.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PresetLibrary library
    required property ActivePreset active
    required property PresetRules presetRules

    // The preset a review or an apply is for, and its name.
    property string applyId: ""
    property string applyName: ""
    // The preset Save reviews, its name, and what it changes (JSON from PresetLibrary.saveReview).
    property string saveId: ""
    property string saveName: ""
    property var saveChanges: ({})
    // What Save All saves (JSON from PresetLibrary.saveAllReview).
    property var saveAllChanges: []
    // The saved presets are known: Save and Apply can be offered.
    readonly property bool storeKnown: page.library.storeProblem === ""

    // What the open dialog does: "new", "generate", "rename", or "duplicate"; and to which preset.
    property string mode: ""
    property string targetId: ""
    property string targetName: ""
    // The name the last action was for, to say it in the message that follows.
    property string actingName: ""
    // The broad rules of the preset just imported, as JSON, shown under the message until the next action.
    property string importedBroad: "[]"

    title: i18nc("@title", "Presets")

    // The rules a change adds, removes and moves, one list each, as the Apply and Save reviews show them.
    component RuleChanges: ColumnLayout {
        id: changes

        property string added: ""
        property int addedCount: 0
        property string removed: ""
        property int removedCount: 0
        property string moved: ""
        property int movedCount: 0

        spacing: Kirigami.Units.largeSpacing

        Repeater {
            model: [
                {
                    "title": i18ncp("@title", "%1 rule added", "%1 rules added", changes.addedCount),
                    "rules": changes.added,
                    "count": changes.addedCount
                },
                {
                    "title": i18ncp("@title", "%1 rule removed", "%1 rules removed", changes.removedCount),
                    "rules": changes.removed,
                    "count": changes.removedCount
                },
                {
                    "title": i18ncp("@title", "%1 rule moved", "%1 rules moved", changes.movedCount),
                    "rules": changes.moved,
                    "count": changes.movedCount
                }
            ]

            delegate: ColumnLayout {
                id: section

                required property var modelData

                Layout.fillWidth: true
                visible: section.modelData.count > 0
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Heading {
                    level: 4
                    text: section.modelData.title
                }

                QQC2.ScrollView {
                    Layout.fillWidth: true
                    Layout.maximumHeight: Kirigami.Units.gridUnit * 8

                    QQC2.Label {
                        text: section.modelData.rules
                        textFormat: Text.PlainText
                        font: Kirigami.Theme.fixedWidthFont
                    }
                }
            }
        }
    }

    // Applying is refused while Paused: the rules' outcome is judged against what Paused allows.
    readonly property bool canApply: page.connection.state === "connected" && page.connection.protection !== "paused" && !page.active.busy

    readonly property bool takesRules: page.mode === "new"
    readonly property string nameKey: page.library.nameProblem(nameField.text, page.mode === "rename" ? page.targetId : "")
    readonly property bool canSave: page.nameKey.length === 0

    function openDialog(mode, id, name) {
        page.mode = mode;
        page.targetId = id;
        page.targetName = name;
        switch (mode) {
        case "new":
            nameField.text = "";
            rulesField.text = "";
            break;
        case "generate":
            nameField.text = i18nc("@item default name of a preset made from the connected devices", "Connected devices");
            break;
        case "rename":
            nameField.text = name;
            break;
        case "saveLive":
            nameField.text = i18nc("@item default name of a preset made from the rules USBGuard has now", "Current rules");
            break;
        case "duplicate":
            nameField.text = i18nc("@item %1 is the name of a preset", "%1 copy", name);
            break;
        }
        editor.open();
        nameField.forceActiveFocus();
        nameField.selectAll();
    }

    function save() {
        const name = nameField.text.trim();
        page.actingName = name;
        message.visible = false;
        editor.close();
        switch (page.mode) {
        case "new":
            page.library.create(name, rulesField.text);
            break;
        case "generate":
            page.library.generate(name);
            break;
        case "rename":
            page.library.rename(page.targetId, name);
            break;
        case "duplicate":
            page.library.duplicate(page.targetId, name);
            break;
        case "saveLive":
            page.active.saveLiveAs(name);
            break;
        }
    }

    // The rule editor for one preset, as the next page.
    function editRules(id) {
        page.presetRules.open(id);
        applicationWindow().pageStack.push(rulesEditor);
    }

    // The preset as rule text, as the next page.
    function editText(id) {
        page.presetRules.open(id);
        applicationWindow().pageStack.push(textEditor);
    }

    // Leaves the editors and asks to apply.
    function applyFromEditor(id, name) {
        applicationWindow().pageStack.pop(page);
        page.askApply(id, name);
    }

    // Apply: read what changes first, the dialog follows the answer.
    function askApply(id, name) {
        page.applyId = id;
        page.applyName = name;
        message.visible = false;
        page.active.review(id);
    }

    function failureText(key, detail) {
        switch (key) {
        case "paused":
            return i18nc("@info", "Not applied: USB protection is paused. End Paused first, then apply the preset.");
        case "unparsed":
            return i18ncp("@info", "Not applied: %1 line of this preset is not understood. Fix or remove it first.", "Not applied: %1 lines of this preset are not understood. Fix or remove them first.", Number(detail));
        case "notFound":
            return i18nc("@info", "That preset no longer exists.");
        case "notSaved":
            return i18nc("@info", "Not applied: this preset is not saved yet. Save it first.");
        case "denied":
            return i18nc("@info", "Nothing was changed: the password prompt was refused or cancelled.");
        case "notRunning":
            return i18nc("@info", "Not applied: the USBGuard service is not running.");
        case "pending":
            return i18nc("@info", "Not applied: an earlier change to the rules is unfinished. Settle it first.");
        case "rejected":
            return i18nc("@info %1 is a rule, %2 USBGuard's reason", "USBGuard did not take the rule “%1”: %2. Nothing was changed. Fix the rule in the preset, then apply it again.", page.active.rejectedRule, detail);
        default:
            return i18nc("@info %1 is the system's error message", "Not applied: %1", detail);
        }
    }

    function promptsText() {
        if (page.active.prompts === 0) {
            return i18nc("@info", "The rules USBGuard has are already these. Nothing is written.");
        }
        return i18ncp("@info", "This asks for your password once.", "This asks for your password %1 times, once for each change.", page.active.prompts);
    }

    function dialogTitle() {
        switch (page.mode) {
        case "generate":
            return i18nc("@title:window", "Preset From Connected Devices");
        case "rename":
            return i18nc("@title:window", "Rename Preset");
        case "duplicate":
            return i18nc("@title:window", "Duplicate Preset");
        case "saveLive":
            return i18nc("@title:window", "Save as Preset");
        default:
            return i18nc("@title:window", "New Preset");
        }
    }

    function saveText() {
        switch (page.mode) {
        case "generate":
            return i18nc("@action:button", "Generate");
        case "rename":
            return i18nc("@action:button", "Rename");
        case "duplicate":
            return i18nc("@action:button", "Duplicate");
        case "saveLive":
            return i18nc("@action:button", "Save");
        default:
            return i18nc("@action:button", "Create");
        }
    }

    function nameProblemText() {
        switch (page.nameKey) {
        case "nameTaken":
            return i18nc("@info", "Another preset already has this name.");
        case "invalidName":
            return i18nc("@info", "A name has at most 100 characters, single spaces between words, and no line breaks, invisible characters, double quotes or parentheses.");
        default:
            return "";
        }
    }

    function directoryText() {
        if (page.library.problem === "unwritable") {
            return i18nc("@info %1 is the system's error message", "Presets cannot be saved: %1", page.library.problemDetail);
        }
        return i18nc("@info %1 is a folder path, %2 the system's error message", "The presets in %1 cannot be listed (%2). Nothing there is changed.", page.library.path, page.library.problemDetail);
    }

    function damagedText(problem, detail, saved) {
        if (saved) {
            if (problem === "newer") {
                return i18nc("@info", "This saved preset was saved by a newer version of the app. It is not used. Delete it here (asks for your password) or an administrator repairs it.");
            }
            return i18nc("@info %1 is the system's error message", "This saved preset cannot be read (%1). It is not used. Delete it here (asks for your password) or an administrator repairs it.", detail);
        }
        if (problem === "newer") {
            return i18nc("@info", "This preset was saved by a newer version of the app. It is left as it is and not used.");
        }
        return i18nc("@info %1 is the system's error message", "This preset file cannot be read (%1). It is left as it is and not used. Fix or remove the file to see it here again.", detail);
    }

    // Save: show what changes in the saved copy first; the dialog's Save asks for the password.
    function askSave(id, name) {
        page.saveId = id;
        page.saveName = name;
        page.saveChanges = JSON.parse(page.library.saveReview(id));
        message.visible = false;
        saveDialog.open();
    }

    function askSaveAll() {
        page.saveAllChanges = JSON.parse(page.library.saveAllReview());
        message.visible = false;
        saveAllDialog.open();
    }

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    // Export: the file dialog proposes a file named after the preset.
    function askExport(id, name) {
        page.targetId = id;
        page.targetName = name;
        exportDialog.selectedFile = exportDialog.currentFolder + "/" + encodeURIComponent(page.library.exportName(name));
        exportDialog.open();
    }

    function importErrorText(key, detail) {
        switch (key) {
        case "invalidRule":
            return i18nc("@info %1 is the rule parser's message, naming the line, column and word", "Not imported: the file has a line that is not a rule: %1", detail);
        case "tooLarge":
            return i18nc("@info", "Not imported: the file is over 1 MiB. A preset holds at most 1 MiB of rules.");
        case "tooManyRules":
            return i18nc("@info", "Not imported: the file has more than 10 000 rules.");
        case "notUtf8":
        case "nul":
            return i18nc("@info", "Not imported: the file is not text in USBGuard's rule language.");
        case "notRegular":
            return i18nc("@info", "Not imported: only a regular file can be imported, not a folder, a pipe or a device.");
        case "unreadable":
            return i18nc("@info %1 is the system's error message", "Not imported: the file cannot be read: %1", detail);
        default:
            return i18nc("@info %1 is the system's error message", "Not imported: the preset cannot be saved: %1", detail);
        }
    }

    // A change through the helper's store that was refused, or "" for a key it does not give.
    function storeErrorText(key, detail) {
        switch (key) {
        case "noHelper":
            return i18nc("@info", "Nothing was changed: the helper that keeps the saved presets is not running.");
        case "unsafeStore":
            return i18nc("@info", "Nothing was changed: the folder of the saved presets is not safe (not owned by the system, or open to other users). An administrator has to fix it.");
        case "damaged":
            return i18nc("@info", "Nothing was changed: the saved copy of this preset cannot be read.");
        case "nameDiffers":
        case "changed":
            return i18nc("@info", "Nothing was changed: the saved presets changed while the password prompt was open. Look at the list again, then try once more.");
        case "full":
            return i18nc("@info %1 is the most saved presets there can be", "Not saved: there are already %1 saved presets. Delete one first.", detail);
        case "invalidRules":
            return i18nc("@info %1 is the system's error message", "Not saved: a line of this preset is not a rule USBGuard reads (%1). Fix it first.", detail);
        case "invalidId":
            return i18nc("@info", "Not saved: the preset's file name cannot be used for a saved preset.");
        default:
            return "";
        }
    }

    function finished(action, id, key, detail) {
        const name = page.actingName;
        page.importedBroad = "[]";
        if (page.storeErrorText(key, detail) !== "") {
            page.show(Kirigami.MessageType.Error, page.storeErrorText(key, detail));
            return;
        }
        if (key === "denied" && action !== "generate") {
            page.show(Kirigami.MessageType.Error, i18nc("@info", "Nothing was changed: the password prompt was refused or cancelled."));
            return;
        }
        if (action === "import" && key !== "") {
            page.show(Kirigami.MessageType.Error, page.importErrorText(key, detail));
            return;
        }
        switch (key) {
        case "":
            if (action === "import") {
                page.importedBroad = page.library.broadRules(id);
                list.currentIndex = page.library.rowOf(id);
                list.positionViewAtIndex(list.currentIndex, ListView.Contain);
                page.show(Kirigami.MessageType.Positive, i18nc("@info %1 is the name of a preset", "Imported as “%1”. Nothing is applied: Apply shows what would change first.", page.library.nameOf(id)));
            } else if (action === "export") {
                page.show(Kirigami.MessageType.Positive, i18nc("@info %1 is the name of a preset", "“%1” is exported as a USBGuard rule file.", page.targetName));
            } else if (action === "generate") {
                page.show(Kirigami.MessageType.Positive, i18nc("@info %1 is the name of a preset", "Preset “%1” allows the devices that are allowed now. The rules USBGuard has now are unchanged.", name));
            } else if (action === "save") {
                page.show(Kirigami.MessageType.Positive, i18nc("@info %1 is the name of a preset", "“%1” is saved. Only a password can change it now.", page.library.nameOf(id)));
            } else if (action === "saveAll") {
                page.show(Kirigami.MessageType.Positive, i18ncp("@info", "%1 preset is saved.", "%1 presets are saved.", Number(detail)));
            }
            break;
        case "notFound":
            page.show(Kirigami.MessageType.Warning, i18nc("@info", "That preset no longer exists."));
            break;
        case "unparsed":
            page.show(Kirigami.MessageType.Error, i18ncp("@info", "Not exported: %1 line of this preset is not understood, so the file would not be rules USBGuard reads. Fix or remove it first.", "Not exported: %1 lines of this preset are not understood, so the file would not be rules USBGuard reads. Fix or remove them first.", Number(detail)));
            break;
        case "unwritable":
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is the system's error message", "The change was not saved: %1", detail));
            break;
        case "denied":
            page.show(Kirigami.MessageType.Error, i18nc("@info", "The connected devices cannot be read: the system refused to show them."));
            break;
        case "notRunning":
            page.show(Kirigami.MessageType.Error, i18nc("@info", "The connected devices cannot be read: the USBGuard service is not running."));
            break;
        case "emptyName":
        case "invalidName":
        case "nameTaken":
            page.show(Kirigami.MessageType.Warning, i18nc("@info", "That name cannot be used. Choose another."));
            break;
        default:
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is the system's error message", "The change was not made: %1", detail));
        }
    }

    actions: [
        Kirigami.Action {
            text: i18nc("@action:button", "New Preset…")
            icon.name: "list-add"
            shortcut: StandardKey.New
            // why: the editors are pushed beside this page and keep it alive, so the shortcut only counts on the page in front
            enabled: page.isCurrentPage
            onTriggered: page.openDialog("new", "", "")
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Import…")
            icon.name: "document-import"
            tooltip: i18nc("@info:tooltip", "Make a preset from a USBGuard rule file. Nothing is applied.")
            onTriggered: {
                message.visible = false;
                importDialog.open();
            }
        },
        Kirigami.Action {
            text: i18nc("@action:button", "From Connected Devices…")
            icon.name: "drive-removable-media-usb"
            enabled: page.connection.state === "connected" && !page.library.busy
            onTriggered: page.openDialog("generate", "", "")
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Save All")
            icon.name: "document-save-all"
            tooltip: i18nc("@info:tooltip", "Save every preset with unsaved changes. Each one asks for your password.")
            visible: page.library.unsavedCount > 0
            enabled: !page.library.waiting && page.storeKnown
            onTriggered: page.askSaveAll()
        }
    ]

    Connections {
        target: page.library

        function onFinished(action, id, key, detail) {
            page.finished(action, id, key, detail);
        }
    }

    Connections {
        target: page.active

        function onReviewDone(id, key, detail) {
            if (id !== page.applyId) {
                return;
            }
            if (key === "ok") {
                applyDialog.open();
            } else {
                page.show(Kirigami.MessageType.Error, page.failureText(key, detail));
            }
        }

        function onApplyDone(id, key, detail, names, unfinished) {
            switch (key) {
            case "done":
                page.show(Kirigami.MessageType.Positive, i18nc("@info %1 is the name of a preset", "“%1” is applied: USBGuard has its rules, and the connected devices follow them.", page.applyName));
                break;
            case "lockout":
                page.active.review(id);
                break;
            case "rejected":
                if (unfinished) {
                    page.show(Kirigami.MessageType.Error, i18nc("@info %1 is a rule, %2 USBGuard's reason", "USBGuard did not take the rule “%1”: %2. The change stopped half way; settle it on the page that follows, then fix the rule in the preset.", page.active.rejectedRule, detail));
                } else {
                    page.show(Kirigami.MessageType.Error, page.failureText(key, detail));
                }
                break;
            default:
                if (unfinished) {
                    page.show(Kirigami.MessageType.Error, i18nc("@info", "The change stopped half way. The rules USBGuard has now are kept safe; settle the change on the page that follows."));
                } else {
                    page.show(Kirigami.MessageType.Error, page.failureText(key, detail));
                }
            }
        }

        function onSaved(action, key, detail) {
            if (key === "") {
                page.show(Kirigami.MessageType.Positive, action === "saveInto" ? i18nc("@info %1 is the name of a preset", "“%1” now holds the rules USBGuard has.", page.active.activeName) : i18nc("@info %1 is the name of a preset", "“%1” holds the rules USBGuard has and is the active preset.", page.actingName));
            } else {
                page.finished(action, "", key, detail);
            }
        }
    }

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.busy
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Reading the connected devices…")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.waiting
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Working… a password prompt may be waiting.")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.library.store && page.library.count > 0
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "These presets are files in your home folder: they are not protected against other programs you run. Install the app's helper to keep presets where only a password can change them.")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.storeProblem === "loading"
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Reading the saved presets…")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.storeProblem === "unreadable"
            type: Kirigami.MessageType.Error
            text: i18nc("@info %1 is the system's error message", "The saved presets cannot be read: %1", page.library.storeDetail)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: i18nc("@action:button", "Retry")
                    icon.name: "view-refresh"
                    onTriggered: page.library.retry()
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.active.busy
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Working… a password prompt may be waiting.")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.active.status === "modified"
            type: Kirigami.MessageType.Warning
            text: i18nc("@info %1 is the name of a preset", "The rules USBGuard has no longer match the active preset “%1”: something changed them since it was applied.", page.active.activeName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: i18nc("@action:button", "Save into Preset")
                    icon.name: "document-save"
                    tooltip: i18nc("@info:tooltip", "Make the preset hold the rules USBGuard has now")
                    enabled: !page.active.busy
                    onTriggered: {
                        message.visible = false;
                        page.active.saveIntoPreset();
                    }
                },
                Kirigami.Action {
                    text: i18nc("@action:button", "Re-apply Preset…")
                    icon.name: "view-refresh"
                    tooltip: i18nc("@info:tooltip", "Make the rules USBGuard has the preset's again")
                    enabled: page.canApply
                    onTriggered: page.askApply(page.active.activeId, page.active.activeName)
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.active.offerSave && page.library.count > 0
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "No preset is active. Save the rules USBGuard has now as a preset to keep them and to see when they change.")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: i18nc("@action:button", "Save as Preset…")
                    icon.name: "document-save-as"
                    onTriggered: page.openDialog("saveLive", "", "")
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.problem.length > 0
            type: Kirigami.MessageType.Warning
            text: page.directoryText()
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        PlainMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
        }

        BroadRules {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.largeSpacing
            visible: message.visible && entries.length > 0
            rules: page.importedBroad
            limit: 5
            intro: i18nc("@info", "The preset is not reviewed. Apply shows these rules again, so you can check them before they take effect.")
        }
    }

    Component {
        id: rulesEditor

        PresetRulesPage {
            connection: page.connection
            rules: page.presetRules
            active: page.active
            onApplyRequested: (id, name) => page.applyFromEditor(id, name)
            onTextRequested: applicationWindow().pageStack.push(textEditor)
        }
    }

    Component {
        id: textEditor

        PresetTextPage {
            connection: page.connection
            rules: page.presetRules
            active: page.active
            onApplyRequested: (id, name) => page.applyFromEditor(id, name)
        }
    }

    KirigamiDialogs.Dialog {
        id: editor

        title: page.dialogTitle()
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: page.saveText()
                icon.name: "dialog-ok-apply"
                enabled: page.canSave
                onTriggered: page.save()
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 28
                visible: page.mode === "generate"
                wrapMode: Text.Wrap
                text: i18nc("@info", "The preset gets one rule for each USB device that is allowed now. Devices that are blocked now get none.")
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true

                QQC2.TextField {
                    id: nameField

                    Kirigami.FormData.label: i18nc("@label:textbox", "Name:")
                    Layout.fillWidth: true
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 18
                    maximumLength: 100
                    onAccepted: {
                        if (page.canSave) {
                            page.save();
                        }
                    }
                    Accessible.name: i18nc("@label:textbox", "Name")
                }

                QQC2.Label {
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 18
                    visible: text.length > 0
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.negativeTextColor
                    text: page.nameProblemText()
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.takesRules
                wrapMode: Text.Wrap
                text: i18nc("@info", "Rules, one per line, in USBGuard's rule language. Comments and lines this app does not understand are kept as written. Leave it empty for a preset with no rules.")
            }

            QQC2.ScrollView {
                Layout.fillWidth: true
                Layout.preferredHeight: Kirigami.Units.gridUnit * 12
                visible: page.takesRules

                QQC2.TextArea {
                    id: rulesField

                    font: Kirigami.Theme.fixedWidthFont
                    wrapMode: TextEdit.NoWrap
                    selectByMouse: true
                    placeholderText: i18nc("@info:placeholder", "allow id 1234:5678 name \"Example\"")
                    Accessible.name: i18nc("@label:textbox", "Rules")
                }
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: applyDialog

        readonly property bool lockedOut: page.active.lockout.length > 0

        title: i18nc("@title:window %1 is the name of a preset", "Apply “%1”?", page.applyName)
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: applyDialog.lockedOut ? i18nc("@action:button", "Apply Anyway") : i18nc("@action:button", "Apply")
                icon.name: applyDialog.lockedOut ? "dialog-warning" : "dialog-ok-apply"
                enabled: page.canApply
                onTriggered: {
                    applyDialog.close();
                    message.visible = false;
                    page.active.apply(page.applyId, applyDialog.lockedOut);
                }
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.Wrap
                text: i18nc("@info %1 says how many password prompts it takes", "The rules USBGuard has become the preset's, in its order, and the connected devices follow them now. %1", page.promptsText())
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: applyDialog.lockedOut
                wrapMode: Text.Wrap
                color: Kirigami.Theme.negativeTextColor
                textFormat: Text.PlainText
                text: i18nc("@info %1 is a list of device names, one per line", "No keyboard or mouse would work after the change. These would stop working:\n%1", page.active.lockout)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.heldHubCount > 0
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: i18ncp("@info %2 is a list of device names, one per line", "Apply leaves this device blocked: the hub it is plugged into is not allowed:\n%2", "Apply leaves these devices blocked: the hub they are plugged into is not allowed:\n%2", page.active.heldHubCount, page.active.heldHub)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.heldConditionCount > 0
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: i18ncp("@info %2 is a list of device names, one per line", "The rules do not settle this device (a condition decides), so Apply leaves it as it is:\n%2", "The rules do not settle these devices (a condition decides), so Apply leaves them as they are:\n%2", page.active.heldConditionCount, page.active.heldCondition)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.heldUnapplicableCount > 0
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: i18ncp("@info %2 is a list of device names, one per line", "A match or device rule decides this device, which USBGuard cannot apply, so Apply leaves it as it is:\n%2", "A match or device rule decides these devices, which USBGuard cannot apply, so Apply leaves them as they are:\n%2", page.active.heldUnapplicableCount, page.active.heldUnapplicable)
            }

            BroadRules {
                Layout.fillWidth: true
                rules: page.active.broad
                intro: i18nc("@info", "Check these rules before you apply, those the policy has already included: each can let in more than the one device you have in mind.")
            }

            RuleChanges {
                Layout.fillWidth: true
                added: page.active.added
                addedCount: page.active.addedCount
                removed: page.active.removed
                removedCount: page.active.removedCount
                moved: page.active.moved
                movedCount: page.active.movedCount
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.removedCount > 0
                wrapMode: Text.Wrap
                color: Kirigami.Theme.disabledTextColor
                text: i18nc("@info", "Every rule USBGuard has that the preset lacks is removed, including rules an administrator put in /etc/usbguard/rules.d, and the preset's rules are all written to USBGuard's last rule file.")
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: saveDialog

        readonly property bool isNew: page.saveChanges.saved === false

        title: i18nc("@title:window %1 is the name of a preset", "Save “%1”?", page.saveName)
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Save")
                icon.name: "document-save"
                enabled: !page.library.waiting && page.storeKnown
                onTriggered: {
                    saveDialog.close();
                    page.library.save(page.saveId);
                }
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.Wrap
                text: saveDialog.isNew ? i18nc("@info", "The preset is kept where only a password can change it, with these rules. The password prompt that follows counts them: check that it says the same.") : i18nc("@info", "The saved copy changes as below; nothing is applied. The password prompt that follows counts the changes: check that it says the same.")
            }

            RuleChanges {
                Layout.fillWidth: true
                added: page.saveChanges.added ?? ""
                addedCount: page.saveChanges.addedCount ?? 0
                removed: page.saveChanges.removed ?? ""
                removedCount: page.saveChanges.removedCount ?? 0
                moved: page.saveChanges.moved ?? ""
                movedCount: page.saveChanges.movedCount ?? 0
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: saveAllDialog

        title: i18nc("@title:window", "Save All Presets?")
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Save All")
                icon.name: "document-save-all"
                enabled: !page.library.waiting && page.storeKnown
                onTriggered: {
                    saveAllDialog.close();
                    page.library.saveAll();
                }
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.Wrap
                text: i18ncp("@info", "This preset is saved with one password prompt. Check that the prompt counts the same.", "These presets are saved one after the other, with one password prompt each. Check that each prompt counts the same.", page.saveAllChanges.length)
            }

            Repeater {
                model: page.saveAllChanges

                delegate: QQC2.Label {
                    id: summary

                    required property var modelData

                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: summary.modelData.saved ? i18nc("@item %1 is the name of a preset, %2 %3 %4 numbers of rules", "“%1”: %2 added, %3 removed, %4 moved", summary.modelData.name, summary.modelData.added, summary.modelData.removed, summary.modelData.moved) : i18ncp("@item %2 is the name of a preset that was never saved, %1 its number of rules", "“%2” (new): %1 rule", "“%2” (new): %1 rules", summary.modelData.added, summary.modelData.name)
                }
            }
        }
    }

    Dialogs.FileDialog {
        id: importDialog

        title: i18nc("@title:window", "Import Preset")
        fileMode: Dialogs.FileDialog.OpenFile
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        nameFilters: [i18nc("@item:inlistbox file type", "USBGuard rule files (*.conf *.rules)"), i18nc("@item:inlistbox file type", "All files (*)")]
        onAccepted: page.library.importFile(importDialog.selectedFile)
    }

    Dialogs.FileDialog {
        id: exportDialog

        title: i18nc("@title:window %1 is the name of a preset", "Export “%1”", page.targetName)
        fileMode: Dialogs.FileDialog.SaveFile
        defaultSuffix: "conf"
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        nameFilters: [i18nc("@item:inlistbox file type", "USBGuard rule files (*.conf)")]
        onAccepted: {
            message.visible = false;
            page.library.exportPreset(page.targetId, exportDialog.selectedFile);
        }
    }

    KirigamiDialogs.PromptDialog {
        id: deleteDialog

        title: i18nc("@title:window", "Delete This Preset?")
        subtitle: i18nc("@info %1 is the name of a preset", "“%1” is removed from this computer. The rules USBGuard has now do not change.", page.targetName)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Delete")
                icon.name: "edit-delete"
                onTriggered: {
                    deleteDialog.close();
                    page.actingName = page.targetName;
                    message.visible = false;
                    page.library.removePreset(page.targetId);
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: discardDialog

        title: i18nc("@title:window", "Discard Unsaved Changes?")
        subtitle: i18nc("@info %1 is the name of a preset", "The changes to “%1” since it was last saved are lost. Its saved copy stays as it is.", page.targetName)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Discard")
                icon.name: "edit-delete-remove"
                onTriggered: {
                    discardDialog.close();
                    message.visible = false;
                    page.library.discard(page.targetId);
                }
            }
        ]
    }

    ListView {
        id: list

        model: page.library
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false
        currentIndex: -1

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: list.count === 0
            icon.name: "document-multiple"
            text: i18nc("@info", "There are no presets")
            explanation: i18nc("@info", "A preset is a named set of rules, such as “Home dock” or “Travel”. Make one from the devices that are allowed now, or write one.")
            helpfulAction: Kirigami.Action {
                text: i18nc("@action:button", "New Preset…")
                icon.name: "list-add"
                onTriggered: page.openDialog("new", "", "")
            }
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property string presetId
            required property string name
            required property int ruleCount
            required property int unreadableLines
            required property int disabledCount
            required property int broadCount
            required property bool damaged
            required property string problem
            required property string detail
            required property bool saved
            required property bool unsaved

            readonly property bool isActive: !damaged && presetId === page.active.activeId
            readonly property bool notReviewed: !damaged && page.active.unreviewed.split("\n").indexOf(presetId) >= 0

            readonly property string summary: {
                if (damaged) {
                    return page.damagedText(problem, detail, saved);
                }
                const parts = [];
                if (row.isActive) {
                    parts.push(page.active.status === "modified" ? i18nc("@info the active preset no longer matches the rules", "Active, modified") : i18nc("@info the preset USBGuard's rules were last moved to", "Active"));
                }
                if (row.unsaved) {
                    parts.push(row.saved ? i18nc("@info the preset has changes that are not in its saved copy", "Unsaved changes") : i18nc("@info the preset is a draft the helper's store does not hold", "Not saved yet"));
                }
                if (row.notReviewed) {
                    parts.push(i18nc("@info the preset was imported and has not been applied yet", "Not reviewed"));
                }
                parts.push(i18ncp("@info", "%1 rule", "%1 rules", ruleCount));
                if (broadCount > 0) {
                    parts.push(i18ncp("@info %1 is a number of broad rules in the preset", "%1 broad rule", "%1 broad rules", broadCount));
                }
                if (disabledCount > 0) {
                    parts.push(i18ncp("@info %1 is a number of disabled rules in the preset", "%1 rule disabled", "%1 rules disabled", disabledCount));
                }
                if (unreadableLines > 0) {
                    parts.push(i18ncp("@info", "%1 line is not understood and kept as written", "%1 lines are not understood and kept as written", unreadableLines));
                }
                return parts.join(" · ");
            }

            width: ListView.view.width
            hoverEnabled: false
            down: false
            highlighted: ListView.isCurrentItem

            Accessible.role: Accessible.ListItem
            Accessible.name: damaged ? i18nc("@info accessible name of a preset file that cannot be used: %1 its path", "Unusable preset file %1", name) : i18nc("@info accessible name of a preset: %1 its name, %2 what it holds", "Preset %1, %2", name, summary)

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.damaged || (row.notReviewed && row.broadCount > 0) ? "dialog-warning" : row.isActive ? "checkmark" : "document-multiple"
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
                        text: row.name
                        textFormat: Text.PlainText
                        elide: row.damaged ? Text.ElideMiddle : Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.summary
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        color: Kirigami.Theme.disabledTextColor

                        HoverHandler {
                            id: summaryHover
                        }

                        QQC2.ToolTip.visible: summaryHover.hovered && row.notReviewed
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        QQC2.ToolTip.text: i18nc("@info:tooltip", "This preset was imported and has not been applied yet. Applying it shows its rules first.")
                    }
                }

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    visible: !row.damaged || row.saved
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: i18nc("@action:button", "Save")
                            icon.name: "document-save"
                            visible: row.unsaved
                            enabled: !page.library.waiting && page.storeKnown
                            tooltip: i18nc("@info:tooltip", "Keep these rules where only a password can change them. Shows what changes, then asks for your password.")
                            onTriggered: page.askSave(row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: row.isActive ? i18nc("@action:button", "Re-apply…") : i18nc("@action:button", "Apply…")
                            icon.name: "dialog-ok-apply"
                            visible: !row.damaged
                            // with the store only the saved copy is applied: a draft never saved cannot be
                            enabled: page.canApply && page.storeKnown && row.unreadableLines === 0 && !(page.library.store && !row.saved) && !(row.isActive && page.active.status === "active")
                            tooltip: page.connection.protection === "paused" ? i18nc("@info:tooltip", "End Paused first") : row.unreadableLines > 0 ? i18nc("@info:tooltip", "Lines of this preset are not understood") : !page.storeKnown ? i18nc("@info:tooltip", "The saved presets are not read yet") : page.library.store && !row.saved ? i18nc("@info:tooltip", "Save this preset first") : row.unsaved ? i18nc("@info:tooltip", "Applies the saved copy, without the unsaved changes") : ""
                            onTriggered: page.askApply(row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Discard Changes…")
                            icon.name: "edit-undo"
                            visible: row.unsaved && row.saved
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            tooltip: i18nc("@info:tooltip", "Go back to the saved copy")
                            onTriggered: {
                                page.targetId = row.presetId;
                                page.targetName = row.name;
                                discardDialog.open();
                            }
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Edit Rules")
                            icon.name: "document-edit"
                            visible: !row.damaged
                            onTriggered: page.editRules(row.presetId)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Edit as Text")
                            icon.name: "text-plain"
                            visible: !row.damaged
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            onTriggered: page.editText(row.presetId)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Rename…")
                            icon.name: "edit-rename"
                            visible: !row.damaged
                            enabled: !page.library.waiting
                            onTriggered: page.openDialog("rename", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Export…")
                            icon.name: "document-export"
                            visible: !row.damaged
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            enabled: row.unreadableLines === 0
                            tooltip: row.unreadableLines > 0 ? i18nc("@info:tooltip", "Lines of this preset are not understood") : i18nc("@info:tooltip", "Save this preset as a USBGuard rule file")
                            onTriggered: page.askExport(row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Duplicate…")
                            icon.name: "edit-copy"
                            visible: !row.damaged
                            onTriggered: page.openDialog("duplicate", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Delete…")
                            icon.name: "edit-delete"
                            enabled: !page.library.waiting
                            onTriggered: {
                                page.targetId = row.presetId;
                                page.targetName = row.name;
                                deleteDialog.open();
                            }
                        }
                    ]
                }
            }
        }
    }
}
