import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The user's presets: named, complete rule sets kept as files in the data directory. Here they are made (empty, from
// the text of rules, or from the devices that are allowed now), renamed, copied, edited as text and deleted. A preset
// file that cannot be used is listed with the reason and left as it is. Applying a preset is not here yet.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PresetLibrary library

    // What the open dialog does: "new", "generate", "rename", "duplicate" or "rules"; and to which preset.
    property string mode: ""
    property string targetId: ""
    property string targetName: ""
    // The name the last action was for, to say it in the message that follows.
    property string actingName: ""

    title: i18nc("@title", "Presets")

    readonly property bool namesTheTarget: page.mode !== "rules"
    readonly property bool takesRules: page.mode === "new" || page.mode === "rules"
    readonly property string nameKey: page.namesTheTarget ? page.library.nameProblem(nameField.text, page.mode === "rename" ? page.targetId : "") : ""
    readonly property bool canSave: page.namesTheTarget ? page.nameKey.length === 0 : true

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
        case "duplicate":
            nameField.text = i18nc("@item %1 is the name of a preset", "%1 copy", name);
            break;
        case "rules":
            rulesField.text = page.library.rulesText(id);
            break;
        }
        editor.open();
        if (page.namesTheTarget) {
            nameField.forceActiveFocus();
            nameField.selectAll();
        } else {
            rulesField.forceActiveFocus();
        }
    }

    function save() {
        const name = nameField.text.trim();
        page.actingName = page.mode === "rules" ? page.targetName : name;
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
        case "rules":
            page.library.setRules(page.targetId, rulesField.text);
            break;
        }
    }

    function dialogTitle() {
        switch (page.mode) {
        case "generate":
            return i18nc("@title:window", "Preset From Connected Devices");
        case "rename":
            return i18nc("@title:window", "Rename Preset");
        case "duplicate":
            return i18nc("@title:window", "Duplicate Preset");
        case "rules":
            return i18nc("@title:window %1 is the name of a preset", "Rules of “%1”", page.targetName);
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
        case "rules":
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
            return i18nc("@info", "A name has at most 100 characters and no line breaks.");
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

    function damagedText(problem, detail) {
        if (problem === "newer") {
            return i18nc("@info", "This preset was saved by a newer version of the app. It is left as it is and not used.");
        }
        return i18nc("@info %1 is the system's error message", "This preset file cannot be read (%1). It is left as it is and not used. Fix or remove the file to see it here again.", detail);
    }

    function show(type, text) {
        message.type = type;
        message.text = text;
        message.visible = true;
    }

    function finished(action, id, key, detail) {
        const name = page.actingName;
        switch (key) {
        case "":
            if (action === "generate") {
                page.show(Kirigami.MessageType.Positive, i18nc("@info %1 is the name of a preset", "Preset “%1” allows the devices that are allowed now. The rules USBGuard has now are unchanged.", name));
            }
            break;
        case "notFound":
            page.show(Kirigami.MessageType.Warning, i18nc("@info", "That preset no longer exists."));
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
            onTriggered: page.openDialog("new", "", "")
        },
        Kirigami.Action {
            text: i18nc("@action:button", "From Connected Devices…")
            icon.name: "drive-removable-media-usb"
            enabled: page.connection.state === "connected" && !page.library.busy
            onTriggered: page.openDialog("generate", "", "")
        }
    ]

    Connections {
        target: page.library

        function onFinished(action, id, key, detail) {
            page.finished(action, id, key, detail);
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
            visible: page.library.problem.length > 0
            type: Kirigami.MessageType.Warning
            text: page.directoryText()
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        Kirigami.InlineMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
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
                visible: page.namesTheTarget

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

    KirigamiDialogs.PromptDialog {
        id: deleteDialog

        title: i18nc("@title:window", "Delete this preset?")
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

    ListView {
        id: list

        model: page.library
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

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
            required property bool damaged
            required property string problem
            required property string detail

            readonly property string summary: {
                if (damaged) {
                    return page.damagedText(problem, detail);
                }
                const parts = [i18ncp("@info", "%1 rule", "%1 rules", ruleCount)];
                if (unreadableLines > 0) {
                    parts.push(i18ncp("@info", "%1 line is not understood and kept as written", "%1 lines are not understood and kept as written", unreadableLines));
                }
                return parts.join(" · ");
            }

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: damaged ? i18nc("@info accessible name of a preset file that cannot be used: %1 its path", "Unusable preset file %1", name) : i18nc("@info accessible name of a preset: %1 its name, %2 what it holds", "Preset %1, %2", name, summary)

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    source: row.damaged ? "dialog-warning" : "document-multiple"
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
                        opacity: 0.8
                    }
                }

                Kirigami.ActionToolBar {
                    Layout.alignment: Qt.AlignVCenter
                    visible: !row.damaged
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: i18nc("@action:button", "Edit Rules…")
                            icon.name: "document-edit"
                            onTriggered: page.openDialog("rules", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Rename…")
                            icon.name: "edit-rename"
                            onTriggered: page.openDialog("rename", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Duplicate…")
                            icon.name: "edit-copy"
                            onTriggered: page.openDialog("duplicate", row.presetId, row.name)
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Delete…")
                            icon.name: "edit-delete"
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
