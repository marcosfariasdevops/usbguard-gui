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

    // The preset Save reviews, its name, and what the review shows (from PresetLibrary.saveReview).
    property string saveId: ""
    property string saveName: ""
    property var saveChanges: ({})
    // What the Save All review shows (from PresetLibrary.saveAllReview).
    property var saveAllChanges: ({})

    // What the open dialog does: "new", "generate", "rename", or "duplicate"; and to which preset.
    property string mode: ""
    property string targetId: ""
    property string targetName: ""

    title: Words.presetsTitle

    // The rules a change adds, removes and moves, one list each under its heading, as the Apply and Save reviews show
    // them: `changes` is the list the shared code gives, [{heading, rules}] (the rules one per line), with the lists that are not empty.
    component RuleChanges: ColumnLayout {
        id: changes

        property var lists: []

        spacing: Kirigami.Units.largeSpacing

        Repeater {
            model: changes.lists

            delegate: ColumnLayout {
                id: section

                required property var modelData

                Layout.fillWidth: true
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Heading {
                    level: 4
                    text: section.modelData.heading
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

    // What the name dialog says and offers for its mode, as core's name dialog; see name_dialog in the bridge.
    property var nameView: ({
            title: "",
            button: "",
            explained: "",
            defaultName: "",
            takesRules: false
        })
    // Whether the name typed can be used, and what to tell beside the field if it cannot.
    readonly property var nameCheck: page.library.namesKnown && page.mode.length > 0 ? page.library.checkName(page.mode, page.targetId, nameField.text) : ({
            usable: false,
            problem: ""
        })
    readonly property bool takesRules: page.nameView.takesRules
    readonly property string nameText: page.nameCheck.problem
    readonly property bool canSave: page.nameCheck.usable

    function openDialog(mode, id, name) {
        if (!page.library.namesKnown) {
            return;
        }
        page.mode = mode;
        page.targetId = id;
        page.targetName = name;
        page.nameView = page.library.nameDialog(mode, id, name);
        nameField.text = page.nameView.defaultName;
        if (page.takesRules) {
            rulesField.text = "";
        }
        editor.open();
        nameField.forceActiveFocus();
        nameField.selectAll();
    }

    function save() {
        const name = page.library.trimmedName(nameField.text);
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
    function applyFromEditor(id) {
        applicationWindow().pageStack.pop(page);
        page.askApply(id);
    }

    // Apply: read what changes first; the session asks after the review (applyDialog).
    function askApply(id) {
        message.visible = false;
        page.active.review(id);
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

    // Export: the file dialog proposes a file named after the preset.
    function askExport(id, name) {
        page.targetId = id;
        page.targetName = name;
        exportDialog.selectedFile = exportDialog.currentFolder + "/" + encodeURIComponent(page.library.exportName(name));
        exportDialog.open();
    }

    // How a change that ended is shown: its words and the kind of message (tone) come with it.
    function finished(action, id, key, text, tone) {
        if (key === "" && action === "import") {
            list.currentIndex = page.library.rowOf(id);
            list.positionViewAtIndex(list.currentIndex, ListView.Contain);
        }
        if (text !== "") {
            message.tell(tone, text);
        }
    }

    actions: [
        Kirigami.Action {
            text: Words.presetsNewPreset
            icon.name: "list-add"
            shortcut: StandardKey.New
            // why: the editors are pushed beside this page and keep it alive, so the shortcut only counts on the page in front
            enabled: page.isCurrentPage && page.library.namesKnown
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
            displayHint: Kirigami.DisplayHint.AlwaysHide
            enabled: page.library.canGenerate && page.library.namesKnown
            onTriggered: page.openDialog("generate", "", "")
        },
        Kirigami.Action {
            text: Words.presetsSaveAll
            icon.name: "document-save-all"
            tooltip: Words.presetsSaveAllHint
            visible: page.library.unsavedCount > 0
            enabled: page.library.canSave
            onTriggered: page.askSaveAll()
        },
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    Connections {
        target: page.library

        function onFinished(action, id, key, text, tone) {
            page.finished(action, id, key, text, tone);
        }
    }

    Connections {
        target: page.active

        // every review answers the user's Apply: why one did not go through is said
        function onReviewDone(id, key, text, tone) {
            if (key !== "ok") {
                message.tell(tone, text);
            }
        }

        // an apply refused for a lock-out says nothing: the session reviews the preset again by itself, reviewDone
        // follows, and asks
        function onApplyDone(id, key, unfinished, text, tone) {
            page.finished("apply", id, key, text, tone);
        }

        function onSaved(action, key, text, tone) {
            page.finished(action, "", key, text, tone);
        }
    }

    header: ColumnLayout {
        spacing: 0

        StateBanners {
            Layout.fillWidth: true
            connection: page.connection
            host: page
        }

        // the one thing the page waits for, as the session picks it
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: text.length > 0
            type: Kirigami.MessageType.Information
            text: page.library.busyText
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.unprotected
            type: Kirigami.MessageType.Information
            text: Words.presetsUnprotected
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
            visible: page.library.modified
            type: Kirigami.MessageType.Warning
            text: PresetsText.activeModified(page.library.modifiedName)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
            actions: [
                Kirigami.Action {
                    text: Words.presetsSaveInto
                    icon.name: "document-save"
                    tooltip: Words.presetsSaveIntoHint
                    enabled: page.library.canSaveInto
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
                    onTriggered: page.askApply(page.library.modifiedId)
                }
            ]
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.library.offerSave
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
            visible: message.visible && entries.length > 0 && page.library.importedBroad.shown === true
            lines: page.library.importedBroad
        }
    }

    Component {
        id: rulesEditor

        PresetRulesPage {
            connection: page.connection
            rules: page.presetRules
            onApplyRequested: id => page.applyFromEditor(id)
            onTextRequested: applicationWindow().pageStack.push(textEditor)
        }
    }

    Component {
        id: textEditor

        PresetTextPage {
            connection: page.connection
            rules: page.presetRules
            onApplyRequested: id => page.applyFromEditor(id)
        }
    }

    KirigamiDialogs.Dialog {
        id: editor

        title: page.nameView.title
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: page.nameView.button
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
                visible: page.nameView.explained.length > 0
                wrapMode: Text.Wrap
                text: page.nameView.explained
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

    // The session's question after a review, with what the review found; the session holds the apply, and a close
    // without Apply cancels it.
    KirigamiDialogs.Dialog {
        id: applyDialog

        // The question was answered or withdrawn: a close then answers nothing.
        property bool settled: true

        function answer(confirm) {
            if (applyDialog.settled) {
                return;
            }
            applyDialog.settled = true;
            applyDialog.close();
            applyQuestion.answer(confirm);
        }

        readonly property SessionQuestion question: SessionQuestion {
            id: applyQuestion

            asking: "apply"
            onAsked: {
                applyQuestion.claim();
                applyDialog.settled = false;
                if (!applyDialog.opened) {
                    applyDialog.open();
                }
            }
            onWithdrawn: {
                applyDialog.settled = true;
                applyDialog.close();
            }
        }

        title: applyQuestion.title
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: applyQuestion.confirm
                icon.name: applyQuestion.risky ? "dialog-warning" : "dialog-ok-apply"
                enabled: page.library.canApply
                onTriggered: {
                    message.visible = false;
                    applyDialog.answer(true);
                }
            }
        ]
        onClosed: applyDialog.answer(false)
        Component.onDestruction: applyDialog.answer(false)

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.preferredWidth: Kirigami.Units.gridUnit * 30
                wrapMode: Text.Wrap
                text: applyQuestion.text
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.reviewLines.lockout?.shown === true
                wrapMode: Text.Wrap
                color: Kirigami.Theme.negativeTextColor
                textFormat: Text.PlainText
                text: page.active.reviewLines.lockout?.text ?? ""
            }

            Repeater {
                model: page.active.reviewLines.held ?? []

                delegate: QQC2.Label {
                    required property string modelData

                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: modelData
                }
            }

            BroadRules {
                Layout.fillWidth: true
                lines: page.active.reviewLines.broad ?? ({})
            }

            RuleChanges {
                Layout.fillWidth: true
                lists: page.active.reviewLines.changes ?? []
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.reviewLines.removesEverything?.shown === true
                wrapMode: Text.Wrap
                color: Kirigami.Theme.disabledTextColor
                text: page.active.reviewLines.removesEverything?.text ?? ""
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: saveDialog

        title: PresetsText.saveTitle(page.saveName)
        padding: Kirigami.Units.largeSpacing
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.presetsSave
                icon.name: "document-save"
                enabled: page.library.canSave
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
                text: page.saveChanges.intro ?? ""
            }

            RuleChanges {
                Layout.fillWidth: true
                lists: page.saveChanges.changes ?? []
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
                enabled: page.library.canSave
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
                text: page.saveAllChanges.intro ?? ""
            }

            Repeater {
                model: page.saveAllChanges.presets ?? []

                delegate: QQC2.Label {
                    id: summary

                    required property string modelData

                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    textFormat: Text.PlainText
                    text: summary.modelData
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
        defaultSuffix: PresetsText.exportSuffix()
        currentFolder: StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        nameFilters: [Words.presetsConfFiles]
        onAccepted: {
            message.visible = false;
            page.library.exportPreset(page.targetId, exportDialog.selectedFile);
        }
    }

    KirigamiDialogs.PromptDialog {
        id: deleteDialog

        maximumWidth: Kirigami.Units.gridUnit * 25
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

        maximumWidth: Kirigami.Units.gridUnit * 25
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
            required property bool canExport
            required property string exportTooltip
            required property bool damaged
            required property bool saved
            required property bool unsaved
            // its unsaved changes can be discarded, as the session says
            required property bool canDiscard
            // The one action on the row: Save for a draft that was never saved, which cannot be applied, else Apply.
            // The active preset says Active in its place, and Re-apply is in its menu.
            readonly property bool savesFirst: row.unsaved && !row.saved
            readonly property bool applies: !row.damaged && !row.isActive && !row.savesFirst
            // How the preset stands and what its row says, as the session gives it with the presets: whether it is the
            // active one, imported and not applied since, carries the warning icon, what it holds in words, and
            // whether Apply works and why not.
            required property bool isActive
            required property bool notReviewed
            required property bool warns
            required property string summary
            required property bool applyEnabled
            required property string applyTooltip
            // the row's name for a screen reader, as core builds it
            required property string accessibleName

            width: ListView.view.width
            hoverEnabled: false
            down: false
            highlighted: ListView.isCurrentItem

            Accessible.role: Accessible.ListItem
            Accessible.name: accessibleName

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.warns ? "dialog-warning" : "document-multiple"
                    Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.name
                        textFormat: Text.PlainText
                        elide: row.damaged ? Text.ElideMiddle : Text.ElideRight
                        font.bold: row.isActive
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.summary
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor

                        HoverHandler {
                            id: summaryHover
                        }

                        QQC2.ToolTip.visible: summaryHover.hovered && row.notReviewed
                        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                        QQC2.ToolTip.text: Words.presetsNotReviewedHint
                    }
                }

                Kirigami.Icon {
                    Accessible.ignored: true
                    visible: row.isActive
                    source: "checkmark"
                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                }

                QQC2.Label {
                    visible: row.isActive
                    text: Words.presetsActive
                    color: Kirigami.Theme.positiveTextColor
                }

                QQC2.Button {
                    visible: row.savesFirst && !row.damaged
                    text: Words.presetsSave
                    icon.name: "document-save"
                    enabled: page.library.canSave
                    onClicked: page.askSave(row.presetId, row.name)
                    QQC2.ToolTip.text: Words.presetsSaveHint
                    QQC2.ToolTip.visible: hovered || visualFocus
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }

                QQC2.Button {
                    visible: row.applies
                    text: Words.presetsApplyAsks
                    icon.name: "dialog-ok-apply"
                    // with the store only the saved copy is applied: a draft never saved cannot be
                    enabled: row.applyEnabled
                    onClicked: page.askApply(row.presetId)
                    QQC2.ToolTip.text: row.applyTooltip
                    QQC2.ToolTip.visible: (hovered || visualFocus) && row.applyTooltip.length > 0
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }

                RowMenu {
                    visible: !row.damaged || row.saved

                    RowMenuItem {
                        text: Words.presetsSave
                        icon.name: "document-save"
                        visible: row.unsaved && !row.savesFirst
                        enabled: page.library.canSave
                        hint: Words.presetsSaveHint
                        onTriggered: page.askSave(row.presetId, row.name)
                    }

                    RowMenuItem {
                        text: Words.presetsReapply
                        icon.name: "view-refresh"
                        visible: row.isActive && !row.damaged
                        enabled: row.applyEnabled
                        hint: row.applyTooltip
                        onTriggered: page.askApply(row.presetId)
                    }

                    RowMenuItem {
                        text: Words.presetsDiscardChanges
                        icon.name: "edit-undo"
                        visible: row.canDiscard
                        hint: Words.presetsDiscardHint
                        onTriggered: {
                            page.targetId = row.presetId;
                            page.targetName = row.name;
                            discardDialog.open();
                        }
                    }

                    RowMenuItem {
                        text: Words.presetsEditRules
                        icon.name: "document-edit"
                        visible: !row.damaged
                        onTriggered: page.editRules(row.presetId)
                    }

                    RowMenuItem {
                        text: Words.presetsEditAsText
                        icon.name: "text-plain"
                        visible: !row.damaged
                        onTriggered: page.editText(row.presetId)
                    }

                    RowMenuItem {
                        text: Words.presetsRenameAsks
                        icon.name: "edit-rename"
                        visible: !row.damaged
                        enabled: page.library.canRename
                        onTriggered: page.openDialog("rename", row.presetId, row.name)
                    }

                    RowMenuItem {
                        text: Words.presetsDuplicateAsks
                        icon.name: "edit-copy"
                        visible: !row.damaged
                        onTriggered: page.openDialog("duplicate", row.presetId, row.name)
                    }

                    RowMenuItem {
                        text: Words.presetsExportAsks
                        icon.name: "document-export"
                        visible: !row.damaged
                        enabled: row.canExport
                        hint: row.exportTooltip
                        onTriggered: page.askExport(row.presetId, row.name)
                    }

                    RowMenuItem {
                        text: Words.presetsDeleteAsks
                        icon.name: "edit-delete"
                        enabled: page.library.canDelete
                        onTriggered: {
                            page.targetId = row.presetId;
                            page.targetName = row.name;
                            deleteDialog.open();
                        }
                    }
                }
            }
        }
    }
}
