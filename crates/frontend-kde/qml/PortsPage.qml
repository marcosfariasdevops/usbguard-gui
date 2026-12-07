import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: the inline components and delegates read the page's id, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
// qmllint disable unqualified

// The computer's USB ports (#18): a plain outline of the computer with the ports the firmware places
// on a side, the rest in one group, and every port as a tree. Each port shows what is in it and
// whether that is allowed, by text and icon. Device names come from core already made safe and are
// shown as plain text only.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property RulesModel rules
    required property ActivePreset active

    // The ports as core groups them, see the Outline conversion in the bridge's variant.rs.
    readonly property var outline: page.connection.portMap
    // Every port as a tree, instead of the outline.
    property bool treeShown: false
    // The id of the port the dialog shows, and that port as the outline has it now.
    property string chosenId: ""
    readonly property var chosen: page.outline.byId[page.chosenId] ?? null
    // The kernel names of the chosen port, which the rules list tells its rules apart by (RulesModel's namesPort).
    readonly property string chosenNames: page.chosen === null ? "" : page.chosen.viaNames
    onChosenNamesChanged: page.rules.setPort(page.chosenNames)
    // The side the chosen port is drawn on, and whether its ports run left to right; "" and false for none.
    readonly property string chosenSide: page.chosen === null ? "" : page.chosen.drawnSide
    readonly property bool chosenAcross: page.chosen !== null && page.chosen.across
    // The layouts, see the Layouts conversion in the bridge's variant.rs; active is -1 while there is none.
    readonly property var layouts: page.connection.portLayouts
    readonly property bool hasLayout: page.layouts.active >= 0
    // What the layout dialog does: "new", "duplicate" or "rename".
    property string layoutMode: "new"

    // Whether any port is corrected, so Reset All to Firmware has something to do.
    readonly property bool corrected: page.outline.corrected

    // A device action asked for from the port dialog; Main runs it on the Devices page.
    signal deviceAction(int handle, string action)
    // The user wants the Presets page, to apply the preset a template was written into.
    signal showPresets
    // A template changed the active preset's file.
    signal presetEdited

    // Goes up when a template is written, so what the dialog says about the port's template is read again.
    property int templateRevision: 0
    // The last template asked for, to send again once a lock-out warning is confirmed.
    property string templateChoice: ""
    property string templateHandles: ""
    property string lockoutNames: ""
    // The port's template in the active preset, see PresetRules.portTemplateOf; null for none.
    readonly property var template: {
        page.templateRevision;
        if (page.chosen === null || page.active.activeId.length === 0) {
            return null;
        }
        return templateRules.portTemplateOf(page.chosenId, page.chosen.viaNames) ?? null;
    }

    PresetRules {
        id: templateRules

        onEdited: (action, key, names, position, text) => {
            if (action !== "portTemplate") {
                return;
            }
            page.templateRevision++;
            if (key === "") {
                page.presetEdited();
                page.showTemplateMessage(Kirigami.MessageType.Positive, PortsSettingsText.templateWritten(page.active.activeName));
            } else if (key === "lockout") {
                page.lockoutNames = names;
                templateLockoutDialog.open();
            } else {
                page.showTemplateMessage(Kirigami.MessageType.Error, PortsSettingsText.templateNotWritten(text));
            }
        }
    }

    Connections {
        target: page.active

        function onActiveIdChanged() {
            templateRules.open(page.active.activeId);
            page.templateRevision++;
        }
    }

    title: Words.portsSettingsPorts

    actions: [
        Kirigami.Action {
            text: Words.portsSettingsShowAsTree
            icon.name: "view-list-tree"
            checkable: true
            checked: page.treeShown
            onToggled: page.treeShown = checked
        },
        Kirigami.Action {
            text: Words.portsSettingsNewLayout
            icon.name: "list-add"
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.askLayoutName("new")
        },
        Kirigami.Action {
            text: Words.portsSettingsDuplicateLayout
            icon.name: "edit-copy"
            enabled: page.hasLayout
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.askLayoutName("duplicate")
        },
        Kirigami.Action {
            text: Words.portsSettingsRenameLayout
            icon.name: "edit-rename"
            enabled: page.hasLayout
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.askLayoutName("rename")
        },
        Kirigami.Action {
            text: Words.portsSettingsDeleteLayout
            icon.name: "edit-delete"
            enabled: page.hasLayout
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: deleteLayoutDialog.open()
        },
        Kirigami.Action {
            text: Words.portsSettingsResetAll
            icon.name: "edit-reset"
            enabled: page.corrected
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.connection.resetPorts("")
        },
        Kirigami.Action {
            text: Words.portsSettingsRefresh
            icon.name: "view-refresh"
            shortcut: StandardKey.Refresh
            onTriggered: page.connection.refreshPorts()
        }
    ]

    // The rules model is shared with the Rules page: it asks about no port once this page is gone.
    Component.onDestruction: page.rules.setPort("")

    Component.onCompleted: {
        page.rules.setPort(page.chosenNames);
        page.connection.refreshPorts();
        templateRules.open(page.active.activeId);
    }

    function askLayoutName(mode) {
        page.layoutMode = mode;
        layoutNameField.text = mode === "rename" ? page.layouts.names[page.layouts.active] : "";
        layoutDialog.open();
        layoutNameField.forceActiveFocus();
    }

    function layoutSaveText() {
        return page.layoutMode === "rename" ? Words.portsSettingsRename : Words.portsSettingsCreate;
    }

    function layoutHint() {
        switch (page.layoutMode) {
        case "duplicate":
            return PortsSettingsText.duplicateLayoutHint(page.layouts.activeName);
        case "new":
            return Words.portsSettingsNewLayoutHint;
        default:
            return Words.portsSettingsRenameLayoutHint;
        }
    }

    function saveLayoutName() {
        const saved = page.layoutMode === "rename" ? page.connection.renameLayout(page.layouts.active, layoutNameField.text) : page.connection.addLayout(layoutNameField.text, page.layoutMode === "duplicate");
        if (saved) {
            layoutDialog.close();
        }
    }

    function writeTemplate(choice, handles, confirmed) {
        page.templateChoice = choice;
        page.templateHandles = handles;
        templateMessage.visible = false;
        templateRules.portTemplate(page.chosenId, page.chosen.viaNames, choice, handles, confirmed);
    }

    function showTemplateMessage(type, text) {
        templateMessage.type = type;
        templateMessage.plainText = text;
        templateMessage.visible = true;
    }

    function chosenName() {
        return page.chosen === null ? "" : page.chosen.name;
    }

    function open(port) {
        page.chosenId = port.id;
        portDialog.open();
    }

    // A port on the outline: what is in it and its state, as text and icon.
    component PortButton: QQC2.Button {
        id: button

        required property var modelData

        icon.name: button.modelData.icon
        text: button.modelData.buttonText
        flat: false
        display: QQC2.AbstractButton.TextUnderIcon
        Layout.maximumWidth: Kirigami.Units.gridUnit * 9
        Accessible.name: button.modelData.accessibleName
        Accessible.description: button.modelData.statusText
        QQC2.ToolTip.text: button.modelData.tooltip
        QQC2.ToolTip.visible: button.hovered || button.visualFocus
        QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
        onClicked: page.open(button.modelData)
    }

    // A port as a row, in the "Ports" group and the tree.
    component PortRow: QQC2.ItemDelegate {
        id: row

        required property var port
        property int depth: 0

        Layout.fillWidth: true
        leftPadding: Kirigami.Units.largeSpacing + row.depth * Kirigami.Units.gridUnit
        Accessible.name: row.port.accessibleName
        onClicked: page.open(row.port)

        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing

            Kirigami.Icon {
                Accessible.ignored: true
                source: row.port.icon
                // why: an empty port is drawn faint; its state is also in the text next to the icon, so nothing hangs on the opacity
                opacity: row.port.status === "empty" ? 0.4 : 1
                Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                Layout.preferredHeight: Kirigami.Units.iconSizes.medium
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0

                QQC2.Label {
                    Layout.fillWidth: true
                    text: row.port.contents
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.bold: true
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    text: {
                        const parts = [row.port.title, row.port.statusText];
                        if (!row.port.external) {
                            parts.push(Words.portsSettingsInternal);
                        }
                        if (row.port.dock) {
                            parts.push(Words.portsSettingsOnHub);
                        }
                        if (row.port.hidden) {
                            parts.push(Words.portsSettingsHidden);
                        }
                        if (row.port.usb3) {
                            parts.push(Words.portsSettingsUsb3);
                        }
                        return parts.join(" · ");
                    }
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    color: Kirigami.Theme.disabledTextColor
                }
            }
        }
    }

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.connection.portsProblem.length > 0
            type: Kirigami.MessageType.Error
            text: PortsSettingsText.portsNotSaved(page.connection.portsProblem)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        PlainMessage {
            id: templateMessage

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
            actions: [
                Kirigami.Action {
                    text: Words.portsSettingsGoToPresets
                    icon.name: "document-multiple"
                    visible: templateMessage.type === Kirigami.MessageType.Positive
                    onTriggered: page.showPresets()
                }
            ]
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            spacing: Kirigami.Units.smallSpacing
            visible: page.outline.tree.length > 0

            QQC2.Label {
                text: Words.portsSettingsLayout
            }

            QQC2.ComboBox {
                id: layoutBox

                Layout.minimumWidth: Kirigami.Units.gridUnit * 10
                enabled: page.hasLayout
                model: page.hasLayout ? page.layouts.displayNames : [Words.portsSettingsAsTheFirmwareSays]
                currentIndex: Math.max(0, page.layouts.active)
                onActivated: index => page.connection.switchLayout(index)
                Accessible.name: Words.portsSettingsPortLayout
            }

            QQC2.ToolButton {
                text: Words.portsSettingsNewLayout
                icon.name: "list-add"
                display: QQC2.AbstractButton.IconOnly
                onClicked: page.askLayoutName("new")
                QQC2.ToolTip.text: text
                QQC2.ToolTip.visible: hovered || visualFocus
                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
            }
        }

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            visible: page.outline.tree.length === 0
            icon.name: "drive-removable-media-usb"
            text: Words.portsSettingsNoPorts
            explanation: Words.portsSettingsNoPortsExplained
        }

        // The outline: the back of the computer at the top, the front at the bottom, as seen from above.
        GridLayout {
            Layout.alignment: Qt.AlignHCenter
            Layout.margins: Kirigami.Units.largeSpacing
            visible: page.outline.placed && !page.treeShown
            columns: 3
            rowSpacing: Kirigami.Units.largeSpacing
            columnSpacing: Kirigami.Units.largeSpacing

            Item {
                Layout.preferredWidth: 1
            }

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: Kirigami.Units.smallSpacing
                Accessible.role: Accessible.Grouping
                Accessible.name: page.outline.sideNames.back

                Repeater {
                    model: page.outline.sides.back

                    PortButton {}
                }
            }

            Item {
                Layout.preferredWidth: 1
            }

            ColumnLayout {
                Layout.alignment: Qt.AlignVCenter | Qt.AlignRight
                spacing: Kirigami.Units.smallSpacing
                Accessible.role: Accessible.Grouping
                Accessible.name: page.outline.sideNames.left

                Repeater {
                    model: page.outline.sides.left

                    PortButton {}
                }
            }

            Rectangle {
                Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                Layout.preferredHeight: Kirigami.Units.gridUnit * 10
                Layout.minimumHeight: Kirigami.Units.gridUnit * 6
                radius: Kirigami.Units.cornerRadius
                color: Kirigami.Theme.alternateBackgroundColor
                border.color: Kirigami.ColorUtils.linearInterpolation(Kirigami.Theme.backgroundColor, Kirigami.Theme.textColor, 0.3)
                border.width: 1
                Accessible.ignored: true

                QQC2.Label {
                    anchors.centerIn: parent
                    text: Words.portsSettingsThisComputer
                    color: Kirigami.Theme.disabledTextColor
                }
            }

            ColumnLayout {
                Layout.alignment: Qt.AlignVCenter | Qt.AlignLeft
                spacing: Kirigami.Units.smallSpacing
                Accessible.role: Accessible.Grouping
                Accessible.name: page.outline.sideNames.right

                Repeater {
                    model: page.outline.sides.right

                    PortButton {}
                }
            }

            Item {
                Layout.preferredWidth: 1
            }

            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: Kirigami.Units.smallSpacing
                Accessible.role: Accessible.Grouping
                Accessible.name: page.outline.sideNames.front

                Repeater {
                    model: page.outline.sides.front

                    PortButton {}
                }
            }

            Item {
                Layout.preferredWidth: 1
            }
        }

        // Ports the outline cannot place: no location from the firmware, or on a hub.
        Kirigami.ListSectionHeader {
            Layout.fillWidth: true
            visible: !page.treeShown && page.outline.ports.length > 0
            text: page.outline.placed ? Words.portsSettingsOtherPorts : Words.portsSettingsPorts
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            visible: !page.treeShown && !page.outline.placed && page.outline.ports.length > 0
            wrapMode: Text.Wrap
            text: Words.portsSettingsNotPlaced
            color: Kirigami.Theme.disabledTextColor
        }

        Repeater {
            model: page.treeShown ? [] : page.outline.ports

            PortRow {
                required property var modelData

                port: modelData
            }
        }

        // A dock's ports, or another hub's that can be unplugged.
        Kirigami.ListSectionHeader {
            Layout.fillWidth: true
            visible: !page.treeShown && page.outline.dock.length > 0
            text: Words.portsSettingsOnHubPorts
        }

        Repeater {
            model: page.treeShown ? [] : page.outline.dock

            PortRow {
                required property var modelData

                port: modelData
            }
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            visible: !page.treeShown && page.outline.hidden > 0
            wrapMode: Text.Wrap
            text: PortsSettingsText.hiddenPorts(page.outline.hidden)
            color: Kirigami.Theme.disabledTextColor
        }

        // Every port, below its controller and its hub.
        Repeater {
            model: page.treeShown ? page.outline.tree : []

            ColumnLayout {
                id: line

                required property var modelData

                Layout.fillWidth: true
                spacing: 0

                Kirigami.ListSectionHeader {
                    Layout.fillWidth: true
                    visible: line.modelData.depth === 0
                    text: line.modelData.controllerName ?? ""
                }

                Loader {
                    Layout.fillWidth: true
                    active: line.modelData.depth > 0
                    visible: active

                    sourceComponent: PortRow {
                        port: line.modelData.port
                        depth: line.modelData.depth - 1
                    }
                }
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: devicesDialog

        title: Words.portsSettingsOnlyDevicesTitle
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 28
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.portsSettingsWriteTemplate
                icon.name: "dialog-ok-apply"
                enabled: devicesDialog.picked().length > 0
                onTriggered: {
                    const handles = devicesDialog.picked().join(",");
                    devicesDialog.close();
                    page.writeTemplate("devices", handles, false);
                }
            }
        ]

        // Each device's box, by handle: true when ticked.
        property var ticked: ({})

        function mark(handle, on) {
            const next = Object.assign({}, devicesDialog.ticked);
            next[handle] = on;
            devicesDialog.ticked = next;
        }

        function picked() {
            return Object.keys(devicesDialog.ticked).filter(handle => devicesDialog.ticked[handle]);
        }

        ColumnLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: Words.portsSettingsOnlyDevicesExplained
            }

            Repeater {
                id: deviceChoices

                model: page.connection

                QQC2.CheckBox {
                    id: choice

                    required property int handle
                    required property string label
                    required property string port

                    text: PortsSettingsText.deviceChoice(choice.label, choice.port)
                    // those in this port are ticked at first, as core says
                    checked: page.chosen !== null && page.connection.portHolds(page.chosenId, choice.port)
                    // a device names itself, so its label is plain text
                    contentItem: QQC2.Label {
                        text: choice.text
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        verticalAlignment: Text.AlignVCenter
                        leftPadding: choice.indicator.width + choice.spacing
                    }
                    onCheckedChanged: devicesDialog.mark(choice.handle, choice.checked)
                    Component.onCompleted: devicesDialog.mark(choice.handle, choice.checked)
                }
            }
        }
    }

    KirigamiDialogs.Dialog {
        id: kindDialog

        readonly property var kinds: templateRules.portKinds()
        readonly property string picked: kindDialog.kinds[kindBox.currentIndex].key
        // What core warns of for the kind picked; empty for none.
        readonly property string warning: kindDialog.kinds[kindBox.currentIndex].warning

        title: Words.portsSettingsOnlyKindTitle
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 28
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.portsSettingsWriteTemplate
                icon.name: "dialog-ok-apply"
                onTriggered: {
                    kindDialog.close();
                    page.writeTemplate("kind:" + kindDialog.picked, "", false);
                }
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: Words.portsSettingsOnlyKindExplained
            }

            QQC2.ComboBox {
                id: kindBox

                Layout.fillWidth: true
                model: kindDialog.kinds.map(kind => kind.name)
                Accessible.name: Words.portsSettingsKindOfDevice
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: kindDialog.warning.length > 0
                type: Kirigami.MessageType.Warning
                text: kindDialog.warning
            }
        }
    }

    PlainPromptDialog {
        id: templateLockoutDialog

        title: LockoutText.templateTitle()
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: LockoutText.templateText(page.lockoutNames)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.portsSettingsWriteAnyway
                icon.name: "dialog-warning"
                onTriggered: {
                    templateLockoutDialog.close();
                    page.writeTemplate(page.templateChoice, page.templateHandles, true);
                }
            }
        ]
    }

    KirigamiDialogs.Dialog {
        id: layoutDialog

        title: {
            switch (page.layoutMode) {
            case "rename":
                return Words.portsSettingsRenameLayoutTitle;
            case "duplicate":
                return Words.portsSettingsDuplicateLayoutTitle;
            default:
                return Words.portsSettingsNewLayoutTitle;
            }
        }
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 22
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: page.layoutSaveText()
                icon.name: "dialog-ok-apply"
                enabled: layoutNameField.text.trim().length > 0
                onTriggered: page.saveLayoutName()
            }
        ]

        ColumnLayout {
            spacing: Kirigami.Units.smallSpacing

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: page.layoutHint()
            }

            QQC2.TextField {
                id: layoutNameField

                Layout.fillWidth: true
                Accessible.name: Words.portsSettingsName
                maximumLength: 200
                placeholderText: Words.portsSettingsLayoutExample
                onAccepted: page.saveLayoutName()
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: deleteLayoutDialog

        title: PortsSettingsText.deleteLayout(page.layouts.activeName)
        subtitle: Words.portsSettingsDeleteLayoutExplained
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.portsSettingsDelete
                icon.name: "edit-delete"
                onTriggered: {
                    deleteLayoutDialog.close();
                    page.connection.removeLayout(page.layouts.active);
                }
            }
        ]
    }

    KirigamiDialogs.Dialog {
        id: portDialog

        title: page.chosen === null ? Words.portsSettingsPort : page.chosen.title
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 38
        standardButtons: KirigamiDialogs.Dialog.Close
        // a name still being typed is kept when the dialog closes
        onClosed: nameField.editingFinished()

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

            Kirigami.FormLayout {
                Layout.fillWidth: true
                visible: page.chosen !== null

                QQC2.TextField {
                    id: nameField

                    Kirigami.FormData.label: Words.portsSettingsNameLabel
                    Accessible.name: Words.portsSettingsName
                    placeholderText: Words.portsSettingsPortExample
                    maximumLength: 200
                    text: page.chosenName()
                    onEditingFinished: {
                        if (page.chosen !== null && text !== page.chosen.name) {
                            page.connection.renamePort(page.chosenId, text);
                        }
                    }
                }

                QQC2.ComboBox {
                    id: sideBox

                    readonly property var keys: ["", "left", "right", "back", "front"]

                    Kirigami.FormData.label: Words.portsSettingsSideLabel
                    Accessible.name: Words.portsSettingsSide
                    model: [page.chosen !== null && page.chosen.firmwareSide.length > 0 ? PortsSettingsText.firmwareSide(page.chosen.firmwareSideText) : Words.portsSettingsNoFirmwareSide, page.outline.sideNames.left, page.outline.sideNames.right, page.outline.sideNames.back, page.outline.sideNames.front]
                    currentIndex: page.chosen === null ? 0 : Math.max(0, sideBox.keys.indexOf(page.chosen.side))
                    onActivated: index => page.connection.placePort(page.chosenId, sideBox.keys[index])
                }

                RowLayout {
                    Kirigami.FormData.label: Words.portsSettingsPlaceAlong
                    enabled: page.chosenSide.length > 0

                    QQC2.Button {
                        readonly property bool across: page.chosenAcross

                        text: across ? Words.portsSettingsMoveLeft : Words.portsSettingsMoveUp
                        icon.name: across ? "go-previous" : "go-up"
                        onClicked: page.connection.movePort(page.chosenId, -1)
                    }

                    QQC2.Button {
                        readonly property bool across: page.chosenAcross

                        text: across ? Words.portsSettingsMoveRight : Words.portsSettingsMoveDown
                        icon.name: across ? "go-next" : "go-down"
                        onClicked: page.connection.movePort(page.chosenId, 1)
                    }
                }

                QQC2.CheckBox {
                    text: Words.portsSettingsHidePort
                    checked: page.chosen !== null && page.chosen.hidden
                    onToggled: page.connection.hidePort(page.chosenId, checked)
                    QQC2.ToolTip.text: Words.portsSettingsHidePortHint
                    QQC2.ToolTip.visible: hovered || visualFocus
                    Accessible.description: QQC2.ToolTip.text
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }

                QQC2.Button {
                    text: Words.portsSettingsResetPort
                    icon.name: "edit-reset"
                    enabled: page.chosen !== null && page.chosen.corrected
                    onClicked: page.connection.resetPorts(page.chosenId)
                }
            }

            Kirigami.ListSectionHeader {
                Layout.fillWidth: true
                text: Words.portsSettingsRuleTemplate
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.activeId.length === 0
                wrapMode: Text.Wrap
                text: Words.portsSettingsNoActivePreset
            }

            QQC2.Button {
                visible: page.active.activeId.length === 0
                text: Words.portsSettingsGoToPresets
                icon.name: "document-multiple"
                onClicked: {
                    portDialog.close();
                    page.showPresets();
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.activeId.length > 0
                wrapMode: Text.Wrap
                text: page.template === null ? Words.portsSettingsNoTemplate : page.template.text
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: page.template !== null && page.template.stale
                type: Kirigami.MessageType.Warning
                text: Words.portsSettingsTemplateStale
                actions: [
                    Kirigami.Action {
                        text: Words.portsSettingsRegenerate
                        icon.name: "view-refresh"
                        enabled: !templateRules.busy
                        onTriggered: page.writeTemplate("regenerate", "", false)
                    }
                ]
            }

            Flow {
                Layout.fillWidth: true
                visible: page.active.activeId.length > 0
                spacing: Kirigami.Units.smallSpacing
                enabled: !templateRules.busy

                QQC2.Button {
                    text: Words.portsSettingsBlockEverything
                    icon.name: "dialog-cancel"
                    onClicked: page.writeTemplate("block", "", false)
                }

                QQC2.Button {
                    text: Words.portsSettingsOnlyDevices
                    icon.name: "view-list-details"
                    onClicked: devicesDialog.open()
                }

                QQC2.Button {
                    text: Words.portsSettingsOnlyKind
                    icon.name: "view-filter"
                    onClicked: kindDialog.open()
                }

                QQC2.Button {
                    text: Words.portsSettingsRemoveTemplate
                    icon.name: "edit-delete"
                    enabled: page.template !== null
                    onClicked: page.writeTemplate("remove", "", false)
                }
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.activeId.length > 0
                wrapMode: Text.Wrap
                color: Kirigami.Theme.disabledTextColor
                text: PortsSettingsText.writtenFirst(page.active.activeName)
            }

            Kirigami.ListSectionHeader {
                Layout.fillWidth: true
                text: Words.portsSettingsDevices
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.chosen !== null && page.chosen.devices.length === 0
                wrapMode: Text.Wrap
                text: Words.portsSettingsNothingPlugged
            }

            Repeater {
                model: page.chosen === null ? [] : page.chosen.devices

                RowLayout {
                    id: device

                    required property var modelData

                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Accessible.role: Accessible.ListItem
                    Accessible.name: device.modelData.accessibleName

                    Kirigami.Icon {
                        Accessible.ignored: true
                        source: device.modelData.icon
                        Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                        Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: device.modelData.name
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            font.bold: true
                        }

                        QQC2.Label {
                            text: device.modelData.stateText
                            color: Kirigami.Theme.disabledTextColor
                        }
                    }

                    Kirigami.ActionToolBar {
                        Layout.alignment: Qt.AlignVCenter
                        alignment: Qt.AlignRight
                        visible: device.modelData.handle >= 0
                        actions: [
                            Kirigami.Action {
                                text: Words.portsSettingsAllow
                                icon.name: "dialog-ok-apply"
                                enabled: device.modelData.state !== "allowed" && !page.connection.busy
                                onTriggered: {
                                    portDialog.close();
                                    page.deviceAction(device.modelData.handle, "allow");
                                }
                            },
                            Kirigami.Action {
                                text: Words.portsSettingsBlock
                                icon.name: "dialog-cancel"
                                enabled: !page.connection.busy
                                onTriggered: {
                                    portDialog.close();
                                    page.deviceAction(device.modelData.handle, "block");
                                }
                            },
                            Kirigami.Action {
                                text: Words.portsSettingsAllowAlways
                                icon.name: "list-add"
                                enabled: !page.connection.busy
                                onTriggered: {
                                    portDialog.close();
                                    page.deviceAction(device.modelData.handle, "always");
                                }
                            }
                        ]
                    }
                }
            }

            Kirigami.ListSectionHeader {
                Layout.fillWidth: true
                text: Words.portsSettingsRulesForPort
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: rulesForPort.shown === 0
                wrapMode: Text.Wrap
                text: Words.portsSettingsNoRule
                color: Kirigami.Theme.disabledTextColor
            }

            Repeater {
                id: rulesForPort

                // how many rules name the chosen port
                property int shown: 0

                function recount() {
                    let n = 0;
                    for (let i = 0; i < rulesForPort.count; i++) {
                        const item = rulesForPort.itemAt(i);
                        if (item !== null && item.visible) {
                            n++;
                        }
                    }
                    rulesForPort.shown = n;
                }

                model: page.rules
                onItemAdded: rulesForPort.recount()
                onItemRemoved: rulesForPort.recount()

                QQC2.Label {
                    id: rule

                    required property string targetText
                    required property string lineLabel
                    required property bool namesPort

                    Layout.fillWidth: true
                    visible: rule.namesPort
                    onVisibleChanged: rulesForPort.recount()
                    text: PortsSettingsText.ruleLine(rule.targetText, rule.lineLabel)
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                }
            }
        }
    }
}
