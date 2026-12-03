import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs as Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound, and applicationWindow() is Kirigami's, which qmllint cannot resolve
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
    // The preset Save reviews, its name, and what it changes (from PresetLibrary.saveReview).
    property string saveId: ""
    property string saveName: ""
    property var saveChanges: ({})
    // What Save All saves (from PresetLibrary.saveAllReview).
    property var saveAllChanges: []
    // The saved presets are known: Save and Apply can be offered.
    readonly property bool storeKnown: page.library.storeProblem === ""

    // What the open dialog does: "new", "generate", "rename", or "duplicate"; and to which preset.
    property string mode: ""
    property string targetId: ""
    property string targetName: ""
    // The broad rules of the preset just imported, shown under the message until the next action.
    property var importedBroad: []

    title: Words.presetsTitle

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
                    "title": PresetsText.rulesAdded(changes.addedCount),
                    "rules": changes.added,
                    "count": changes.addedCount
                },
                {
                    "title": PresetsText.rulesRemoved(changes.removedCount),
                    "rules": changes.removed,
                    "count": changes.removedCount
                },
                {
                    "title": PresetsText.rulesMoved(changes.movedCount),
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

    // What the library judges Apply by (the rows' applyEnabled and applyTooltip, and canApply): handed over when one of the facts changes.
    function handOverApplyFacts() {
        page.library.setApplyFacts(page.connection.connected, page.connection.protection, page.active.busy, page.active.activeId, page.active.status);
    }

    Connections {
        target: page.connection

        function onConnectedChanged() {
            page.handOverApplyFacts();
        }

        function onProtectionChanged() {
            page.handOverApplyFacts();
        }
    }

    Connections {
        target: page.active

        function onBusyChanged() {
            page.handOverApplyFacts();
        }

        function onActiveIdChanged() {
            page.handOverApplyFacts();
        }

        function onStatusChanged() {
            page.handOverApplyFacts();
        }
    }

    Component.onCompleted: page.handOverApplyFacts()

    readonly property bool takesRules: page.mode === "new"
    readonly property string nameKey: page.library.nameProblem(nameField.text, page.mode === "rename" ? page.targetId : "")
    readonly property string nameText: page.library.nameProblemText(nameField.text, page.mode === "rename" ? page.targetId : "")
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
            nameField.text = Words.presetsDefaultGenerated;
            break;
        case "rename":
            nameField.text = name;
            break;
        case "saveLive":
            nameField.text = Words.presetsDefaultCurrent;
            break;
        case "duplicate":
            nameField.text = PresetsText.copyName(name);
            break;
        }
        editor.open();
        nameField.forceActiveFocus();
        nameField.selectAll();
    }

    function save() {
        const name = nameField.text.trim();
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

    function dialogTitle() {
        switch (page.mode) {
        case "generate":
            return Words.presetsGenerateTitle;
        case "rename":
            return Words.presetsRenameTitle;
        case "duplicate":
            return Words.presetsDuplicateTitle;
        case "saveLive":
            return Words.presetsSaveLiveTitle;
        default:
            return Words.presetsNewTitle;
        }
    }

    function saveText() {
        switch (page.mode) {
        case "generate":
            return Words.presetsGenerate;
        case "rename":
            return Words.presetsRename;
        case "duplicate":
            return Words.presetsDuplicate;
        case "saveLive":
            return Words.presetsSave;
        default:
            return Words.presetsCreate;
        }
    }

    // Save: show what changes in the saved copy first; the dialog's Save asks for the password.
    function askSave(id, name) {
        page.saveId = id;
        page.saveName = name;
        page.saveChanges = page.library.saveReview(id);
        message.visible = false;
        saveDialog.open();
    }

    function askSaveAll() {
        page.saveAllChanges = page.library.saveAllReview();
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

    // How a change that ended is shown: its words come with it, only the kind of message is decided here.
    function finished(action, id, key, text) {
        page.importedBroad = [];
        if (key !== "") {
            page.show(page.library.isWarning(key) ? Kirigami.MessageType.Warning : Kirigami.MessageType.Error, text);
            return;
        }
        if (action === "import") {
            page.importedBroad = page.library.broadRules(id);
            list.currentIndex = page.library.rowOf(id);
            list.positionViewAtIndex(list.currentIndex, ListView.Contain);
        }
        if (text !== "") {
            page.show(Kirigami.MessageType.Positive, text);
        }
    }

    actions: [
        Kirigami.Action {
            text: Words.presetsNewPreset
            icon.name: "list-add"
            shortcut: StandardKey.New
            // why: the editors are pushed beside this page and keep it alive, so the shortcut only counts on the page in front
            enabled: page.isCurrentPage
            onTriggered: page.openDialog("new", "", "")
        },
        Kirigami.Action {
            text: Words.presetsImport
            icon.name: "document-import"
            tooltip: Words.presetsImportHint
            onTriggered: {
                message.visible = false;
                importDialog.open();
            }
        },
        Kirigami.Action {
            text: Words.presetsFromDevices
            icon.name: "drive-removable-media-usb"
            enabled: page.connection.connected && !page.library.busy
            onTriggered: page.openDialog("generate", "", "")
        },
        Kirigami.Action {
            text: Words.presetsSaveAll
            icon.name: "document-save-all"
            tooltip: Words.presetsSaveAllHint
            visible: page.library.unsavedCount > 0
            enabled: !page.library.waiting && page.storeKnown
            onTriggered: page.askSaveAll()
        }
    ]

    Connections {
        target: page.library

        function onFinished(action, id, key, text) {
            page.finished(action, id, key, text);
        }
    }

    Connections {
        target: page.active

        function onReviewDone(id, key, text) {
            if (id !== page.applyId) {
                return;
            }
            if (key === "ok") {
                applyDialog.open();
            } else {
                page.show(Kirigami.MessageType.Error, text);
            }
        }

        function onApplyDone(id, key, names, unfinished, text) {
            switch (key) {
            case "done":
                page.show(Kirigami.MessageType.Positive, text);
                break;
            case "lockout":
                page.active.review(id);
                break;
            default:
                page.show(Kirigami.MessageType.Error, text);
            }
        }

        function onSaved(action, key, text) {
            if (key === "") {
                page.show(Kirigami.MessageType.Positive, text);
            } else {
                page.finished(action, "", key, text);
            }
        }
    }

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.busy
            type: Kirigami.MessageType.Information
            text: Words.presetsReadingDevices
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.waiting
            type: Kirigami.MessageType.Information
            text: Words.presetsWorking
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.library.store && page.library.count > 0
            type: Kirigami.MessageType.Information
            text: Words.presetsUnprotected
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.storeProblem === "loading"
            type: Kirigami.MessageType.Information
            text: Words.presetsReadingSaved
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.storeProblem === "unreadable"
            type: Kirigami.MessageType.Error
            text: page.library.storeText
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.appRetry
                    icon.name: "view-refresh"
                    onTriggered: page.library.retry()
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.active.busy
            type: Kirigami.MessageType.Information
            text: Words.presetsWorking
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.active.status === "modified"
            type: Kirigami.MessageType.Warning
            text: PresetsText.activeModified(page.active.activeName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.presetsSaveInto
                    icon.name: "document-save"
                    tooltip: Words.presetsSaveIntoHint
                    enabled: !page.active.busy
                    onTriggered: {
                        message.visible = false;
                        page.active.saveIntoPreset();
                    }
                },
                Kirigami.Action {
                    text: Words.presetsReapplyPreset
                    icon.name: "view-refresh"
                    tooltip: Words.presetsReapplyHint
                    enabled: page.library.canApply
                    onTriggered: page.askApply(page.active.activeId, page.active.activeName)
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.active.offerSave && page.library.count > 0
            type: Kirigami.MessageType.Information
            text: Words.presetsNoneActive
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.presetsSaveAs
                    icon.name: "document-save-as"
                    onTriggered: page.openDialog("saveLive", "", "")
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.problem.length > 0
            type: Kirigami.MessageType.Warning
            text: page.library.problemText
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
            intro: Words.presetsImportedBroad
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
                text: Words.presetsGenerateExplained
            }

            Kirigami.FormLayout {
                Layout.fillWidth: true

                QQC2.TextField {
                    id: nameField

                    Kirigami.FormData.label: Words.presetsName
                    Layout.fillWidth: true
                    Layout.minimumWidth: Kirigami.Units.gridUnit * 18
                    maximumLength: 100
                    onAccepted: {
                        if (page.canSave) {
                            page.save();
                        }
                    }
                    Accessible.name: Words.presetsNameAccessible
                }

                QQC2.Label {
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 18
                    visible: text.length > 0
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.negativeTextColor
                    text: page.nameText
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.takesRules
                wrapMode: Text.Wrap
                text: Words.presetsRulesExplained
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
                    placeholderText: Words.presetsRulesPlaceholder
                    Accessible.name: Words.presetsRulesAccessible
                }
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: applyDialog

        readonly property bool lockedOut: page.active.lockout.length > 0

        title: PresetsText.applyTitle(page.applyName)
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: applyDialog.lockedOut ? Words.presetsApplyAnyway : Words.presetsApply
                icon.name: applyDialog.lockedOut ? "dialog-warning" : "dialog-ok-apply"
                enabled: page.library.canApply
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
                text: PresetsText.applyIntro(page.active.prompts)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: applyDialog.lockedOut
                wrapMode: Text.Wrap
                color: Kirigami.Theme.negativeTextColor
                textFormat: Text.PlainText
                text: LockoutText.applyText(page.active.lockout)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.heldHubCount > 0
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: PresetsText.heldHub(page.active.heldHubCount, page.active.heldHub)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.heldConditionCount > 0
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: PresetsText.heldCondition(page.active.heldConditionCount, page.active.heldCondition)
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.heldUnapplicableCount > 0
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: PresetsText.heldUnapplicable(page.active.heldUnapplicableCount, page.active.heldUnapplicable)
            }

            BroadRules {
                Layout.fillWidth: true
                rules: page.active.broad
                intro: Words.presetsBroadBeforeApply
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
                text: Words.presetsRemovesEverything
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: saveDialog

        readonly property bool isNew: page.saveChanges.saved === false

        title: PresetsText.saveTitle(page.saveName)
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsSave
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
                text: saveDialog.isNew ? Words.presetsSaveNew : Words.presetsSaveChanged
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

        title: Words.presetsSaveAllTitle
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsSaveAll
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
                text: PresetsText.saveAllIntro(page.saveAllChanges.length)
            }

            Repeater {
                model: page.saveAllChanges

                delegate: QQC2.Label {
                    id: summary

                    required property var modelData

                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: summary.modelData.saved ? PresetsText.saveAllSaved(summary.modelData.name, summary.modelData.added, summary.modelData.removed, summary.modelData.moved) : PresetsText.saveAllNew(summary.modelData.name, summary.modelData.added)
                }
            }
        }
    }

    Dialogs.FileDialog {
        id: importDialog

        title: Words.presetsImportTitle
        fileMode: Dialogs.FileDialog.OpenFile
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        nameFilters: [Words.presetsRuleFiles, Words.presetsAllFiles]
        onAccepted: page.library.importFile(importDialog.selectedFile)
    }

    Dialogs.FileDialog {
        id: exportDialog

        title: PresetsText.exportTitle(page.targetName)
        fileMode: Dialogs.FileDialog.SaveFile
        defaultSuffix: "conf"
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        nameFilters: [Words.presetsConfFiles]
        onAccepted: {
            message.visible = false;
            page.library.exportPreset(page.targetId, exportDialog.selectedFile);
        }
    }

    KirigamiDialogs.PromptDialog {
        id: deleteDialog

        title: Words.presetsDeleteTitle
        subtitle: PresetsText.deleteText(page.targetName)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsDelete
                icon.name: "edit-delete"
                onTriggered: {
                    deleteDialog.close();
                    message.visible = false;
                    page.library.removePreset(page.targetId);
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: discardDialog

        title: Words.presetsDiscardTitle
        subtitle: PresetsText.discardText(page.targetName)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsDiscard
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
            text: Words.presetsEmpty
            explanation: Words.presetsEmptyExplained
            helpfulAction: Kirigami.Action {
                text: Words.presetsNewPreset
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
            required property string reason
            required property bool saved
            required property bool unsaved

            readonly property bool isActive: !damaged && presetId === page.active.activeId
            // Whether Apply works and why not, decided by the shared code from the facts the window gives the library.
            required property bool applyEnabled
            required property string applyTooltip
            readonly property bool notReviewed: !damaged && page.active.unreviewed.split("\n").indexOf(presetId) >= 0

            readonly property string summary: damaged ? reason : PresetsText.summary(row.isActive ? page.active.status : "", row.unsaved, row.saved, row.notReviewed, ruleCount, broadCount, disabledCount, unreadableLines)

            width: ListView.view.width
            hoverEnabled: false
            down: false
            highlighted: ListView.isCurrentItem

            Accessible.role: Accessible.ListItem
            Accessible.name: damaged ? PresetsText.unusableFile(name) : PresetsText.presetAccessible(name, summary)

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
                        QQC2.ToolTip.text: Words.presetsNotReviewedHint
                    }
                }

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    visible: !row.damaged || row.saved
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: Words.presetsSave
                            icon.name: "document-save"
                            visible: row.unsaved
                            enabled: !page.library.waiting && page.storeKnown
                            tooltip: Words.presetsSaveHint
                            onTriggered: page.askSave(row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: row.isActive ? Words.presetsReapply : Words.presetsApplyAsks
                            icon.name: "dialog-ok-apply"
                            visible: !row.damaged
                            // with the store only the saved copy is applied: a draft never saved cannot be
                            enabled: row.applyEnabled
                            tooltip: row.applyTooltip
                            onTriggered: page.askApply(row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: Words.presetsDiscardChanges
                            icon.name: "edit-undo"
                            visible: row.unsaved && row.saved
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            tooltip: Words.presetsDiscardHint
                            onTriggered: {
                                page.targetId = row.presetId;
                                page.targetName = row.name;
                                discardDialog.open();
                            }
                        },
                        Kirigami.Action {
                            text: Words.presetsEditRules
                            icon.name: "document-edit"
                            visible: !row.damaged
                            onTriggered: page.editRules(row.presetId)
                        },
                        Kirigami.Action {
                            text: Words.presetsEditAsText
                            icon.name: "text-plain"
                            visible: !row.damaged
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            onTriggered: page.editText(row.presetId)
                        },
                        Kirigami.Action {
                            text: Words.presetsRenameAsks
                            icon.name: "edit-rename"
                            visible: !row.damaged
                            enabled: !page.library.waiting
                            onTriggered: page.openDialog("rename", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: Words.presetsExportAsks
                            icon.name: "document-export"
                            visible: !row.damaged
                            displayHint: Kirigami.DisplayHint.AlwaysHide
                            enabled: row.unreadableLines === 0
                            tooltip: row.unreadableLines > 0 ? Words.presetsNotUnderstood : Words.presetsExportHint
                            onTriggered: page.askExport(row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: Words.presetsDuplicateAsks
                            icon.name: "edit-copy"
                            visible: !row.damaged
                            onTriggered: page.openDialog("duplicate", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: Words.presetsDeleteAsks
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
