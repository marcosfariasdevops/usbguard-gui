import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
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

    // The ports as core groups them, see usbguard_gui_core::ports::Outline::to_json.
    readonly property var outline: JSON.parse(page.connection.portMap)
    // Every port as a tree, instead of the outline.
    property bool treeShown: false
    // The id of the port the dialog shows, and that port as the outline has it now.
    property string chosenId: ""
    readonly property var chosen: page.find(page.chosenId)
    // The layouts, see usbguard_gui_core::ports::Layouts::to_json; active is -1 while there is none.
    readonly property var layouts: JSON.parse(page.connection.portLayouts)
    readonly property bool hasLayout: page.layouts.active >= 0
    // What the layout dialog does: "new", "duplicate" or "rename".
    property string layoutMode: "new"

    // Whether any port is corrected, so Reset All to Firmware has something to do.
    readonly property bool corrected: page.outline.tree.some(line => line.depth > 0 && line.port.corrected)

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
        const json = templateRules.portTemplateOf(page.chosenId, page.chosen.viaPorts.join(","));
        return json.length > 0 ? JSON.parse(json) : null;
    }

    PresetRules {
        id: templateRules

        onEdited: (action, key, detail, names, position) => {
            if (action !== "portTemplate") {
                return;
            }
            page.templateRevision++;
            if (key === "") {
                page.presetEdited();
                page.showTemplateMessage(Kirigami.MessageType.Positive, i18nc("@info %1 is a preset's name", "The template was written into “%1”. Apply the preset to make it work.", page.active.activeName));
            } else if (key === "lockout") {
                page.lockoutNames = names;
                templateLockoutDialog.open();
            } else {
                page.showTemplateMessage(Kirigami.MessageType.Error, i18nc("@info %1 is the reason", "The template was not written: %1", detail.length > 0 ? detail : key));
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

    title: i18nc("@title", "Ports")

    actions: [
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "Show as Tree")
            icon.name: "view-list-tree"
            checkable: true
            checked: page.treeShown
            onToggled: page.treeShown = checked
        },
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "New Layout…")
            icon.name: "list-add"
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.askLayoutName("new")
        },
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "Duplicate Layout…")
            icon.name: "edit-copy"
            enabled: page.hasLayout
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.askLayoutName("duplicate")
        },
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "Rename Layout…")
            icon.name: "edit-rename"
            enabled: page.hasLayout
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.askLayoutName("rename")
        },
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "Delete Layout…")
            icon.name: "edit-delete"
            enabled: page.hasLayout
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: deleteLayoutDialog.open()
        },
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "Reset All to Firmware")
            icon.name: "edit-reset"
            enabled: page.corrected
            displayHint: Kirigami.DisplayHint.AlwaysHide
            onTriggered: page.connection.resetPorts("")
        },
        Kirigami.Action {
            text: i18nc("@action:intoolbar", "Refresh")
            icon.name: "view-refresh"
            shortcut: StandardKey.Refresh
            onTriggered: page.connection.refreshPorts()
        }
    ]

    Component.onCompleted: {
        page.connection.refreshPorts();
        templateRules.open(page.active.activeId);
    }

    function stateLabel(key) {
        switch (key) {
        case "allowed":
            return i18nc("@label device state", "Allowed");
        case "blocked":
            return i18nc("@label device state", "Blocked");
        case "rejected":
            return i18nc("@label device state", "Rejected");
        default:
            return i18nc("@label device state", "Not listed by USBGuard");
        }
    }

    function statusLabel(port) {
        switch (port.status) {
        case "empty":
            return i18nc("@label port state", "Empty");
        case "allowed":
            return i18nc("@label port state", "Allowed");
        case "blocked":
            return i18nc("@label port state", "Blocked");
        default:
            return i18nc("@label port state", "Not listed by USBGuard");
        }
    }

    function statusIcon(status) {
        switch (status) {
        case "allowed":
            return "emblem-success";
        case "blocked":
        case "rejected":
            return "emblem-locked";
        case "empty":
            return "drive-removable-media-usb";
        default:
            return "dialog-question";
        }
    }

    function nameOf(label) {
        return label.length > 0 ? label : i18nc("@item device without a name", "Unnamed device");
    }

    // What is in a port, in a few words: the first device, and how many more.
    function contents(port) {
        if (port.devices.length === 0) {
            return i18nc("@label port state", "Empty");
        }
        const first = page.nameOf(port.devices[0].label);
        return port.devices.length === 1 ? first : i18ncp("@label %1 is a device name, %2 how many more devices", "%1 and %2 more", "%1 and %2 more", first, port.devices.length - 1);
    }

    // The kernel's names for the port, as a rule's via-port writes them.
    function names(port) {
        return port.viaPorts.join(", ");
    }

    // The user's name for the port, else its kernel names.
    function portName(port) {
        return port.name.length > 0 ? port.name : i18nc("@label %1 is the kernel's names for a USB port, such as 1-2", "Port %1", page.names(port));
    }

    function layoutName(name) {
        return name.length > 0 ? name : i18nc("@item a port layout the user did not name", "Unnamed layout");
    }

    function activeLayoutName() {
        return page.hasLayout ? page.layoutName(page.layouts.names[page.layouts.active]) : "";
    }

    function askLayoutName(mode) {
        page.layoutMode = mode;
        layoutNameField.text = mode === "rename" ? page.layouts.names[page.layouts.active] : "";
        layoutDialog.open();
        layoutNameField.forceActiveFocus();
    }

    function layoutSaveText() {
        return page.layoutMode === "rename" ? i18nc("@action:button", "Rename") : i18nc("@action:button", "Create");
    }

    function layoutHint() {
        switch (page.layoutMode) {
        case "duplicate":
            return i18nc("@info %1 is a layout's name", "The new layout starts with the corrections of “%1”.", page.activeLayoutName());
        case "new":
            return i18nc("@info", "The new layout starts with the ports where the firmware puts them.");
        default:
            return i18nc("@info", "A name such as “Laptop alone” or “Laptop + dock”.");
        }
    }

    function saveLayoutName() {
        const name = layoutNameField.text.trim();
        if (name.length === 0) {
            return;
        }
        if (page.layoutMode === "rename") {
            page.connection.renameLayout(page.layouts.active, name);
        } else {
            page.connection.addLayout(name, page.layoutMode === "duplicate");
        }
        layoutDialog.close();
    }

    function writeTemplate(choice, handles, confirmed) {
        page.templateChoice = choice;
        page.templateHandles = handles;
        templateMessage.visible = false;
        templateRules.portTemplate(page.chosenId, page.chosen.viaPorts.join(","), choice, handles, confirmed);
    }

    function templateLockoutText() {
        return i18nc("@info %1 is a list of device names, one per line", "With this template the preset leaves no keyboard or mouse that is known to keep working. These would stop working once it is applied:\n%1", page.lockoutNames);
    }

    function showTemplateMessage(type, text) {
        templateMessage.type = type;
        templateMessage.plainText = text;
        templateMessage.visible = true;
    }

    function kindLabel(key) {
        switch (key) {
        case "input":
            return i18nc("@item:inlistbox kind of USB device", "Keyboards, mice and other input devices");
        case "storage":
            return i18nc("@item:inlistbox kind of USB device", "Storage");
        case "audio":
            return i18nc("@item:inlistbox kind of USB device", "Audio");
        case "camera":
            return i18nc("@item:inlistbox kind of USB device", "Cameras");
        case "printer":
            return i18nc("@item:inlistbox kind of USB device", "Printers");
        case "network":
            return i18nc("@item:inlistbox kind of USB device", "Network adapters and modems");
        case "smartCard":
            return i18nc("@item:inlistbox kind of USB device", "Smart card readers");
        case "hub":
            return i18nc("@item:inlistbox kind of USB device", "Hubs and docks");
        default:
            return i18nc("@item:inlistbox kind of USB device", "Bluetooth adapters");
        }
    }

    // What the port's template does, in a sentence.
    function templateText() {
        const t = page.template;
        if (t === null) {
            return i18nc("@info", "No template: the preset's other rules decide what this port lets in.");
        }
        switch (t.template) {
        case "block":
            return i18nc("@info", "Blocks every device in this port.");
        case "devices":
            return i18ncp("@info", "Allows %1 listed device in this port and blocks the rest.", "Allows %1 listed devices in this port and blocks the rest.", t.devices);
        case "kind":
            return i18nc("@info %1 is a kind of device, as the list of kinds names it", "Allows one kind of device in this port and blocks the rest: %1.", page.kindLabel(t.kind));
        default:
            return i18nc("@info", "This port's template rules were changed by hand.");
        }
    }

    function chosenName() {
        return page.chosen === null ? "" : page.chosen.name;
    }

    // The port with this id, from the tree, which holds every port; null when there is none.
    function find(id) {
        const line = page.outline.tree.find(l => l.depth > 0 && l.port.id === id);
        return line === undefined ? null : line.port;
    }

    function sideLabel(key) {
        switch (key) {
        case "left":
            return i18nc("@label side of the computer", "Left");
        case "right":
            return i18nc("@label side of the computer", "Right");
        case "back":
            return i18nc("@label side of the computer", "Back");
        default:
            return i18nc("@label side of the computer", "Front");
        }
    }

    // The side the port is drawn on: the user's, else the firmware's; "" for none or hidden.
    function sideOf(port) {
        if (port === null || port.hidden) {
            return "";
        }
        return port.side.length > 0 ? port.side : port.firmwareSide;
    }

    function accessibleName(port) {
        return i18nc("@info accessible name of a port: %1 its name, %2 what is in it, %3 its state", "%1: %2, %3", page.portName(port), page.contents(port), page.statusLabel(port));
    }

    function open(port) {
        page.chosenId = port.id;
        portDialog.open();
    }

    // Whether a rule's ports, as the rules list gives them ("1-1, 1-2"), name the chosen port.
    function namesChosen(rulePorts) {
        if (page.chosen === null || rulePorts.length === 0) {
            return false;
        }
        return rulePorts.split(", ").some(name => page.chosen.viaPorts.indexOf(name) >= 0);
    }

    function targetLabel(key) {
        switch (key) {
        case "allow":
            return i18nc("@label rule target", "Allow");
        case "block":
            return i18nc("@label rule target", "Block");
        default:
            return i18nc("@label rule target", "Reject");
        }
    }

    // A port on the outline: what is in it and its state, as text and icon.
    component PortButton: QQC2.Button {
        id: button

        required property var modelData

        icon.name: page.statusIcon(button.modelData.status)
        text: button.modelData.name.length > 0 ? i18nc("@label %1 is the user's name for a port, %2 what is in it", "%1: %2", button.modelData.name, page.contents(button.modelData)) : page.contents(button.modelData)
        flat: false
        display: QQC2.AbstractButton.TextUnderIcon
        Layout.maximumWidth: Kirigami.Units.gridUnit * 9
        Accessible.name: page.accessibleName(button.modelData)
        Accessible.description: page.statusLabel(button.modelData)
        QQC2.ToolTip.text: i18nc("@info:tooltip %1 is a port's name, %2 its state", "%1 · %2", page.portName(button.modelData), page.statusLabel(button.modelData))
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
        Accessible.name: page.accessibleName(row.port)
        onClicked: page.open(row.port)

        contentItem: RowLayout {
            spacing: Kirigami.Units.largeSpacing

            Kirigami.Icon {
                Accessible.ignored: true
                source: page.statusIcon(row.port.status)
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
                    text: page.contents(row.port)
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    font.bold: true
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    text: {
                        const parts = [page.portName(row.port), page.statusLabel(row.port)];
                        if (!row.port.external) {
                            parts.push(i18nc("@label a port wired inside the computer", "Internal"));
                        }
                        if (row.port.dock) {
                            parts.push(i18nc("@label a port on a dock or another hub that can be unplugged", "On a hub"));
                        }
                        if (row.port.hidden) {
                            parts.push(i18nc("@label a port the user hid from the outline", "Hidden"));
                        }
                        if (row.port.usb3) {
                            parts.push(i18nc("@label", "USB 3"));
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
            text: i18nc("@info %1 is the system's error message", "Changes to the ports last until the app quits: they could not be saved. %1", page.connection.portsProblem)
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
                    text: i18nc("@action:button", "Go to Presets")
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
                text: i18nc("@label:listbox", "Layout:")
            }

            QQC2.ComboBox {
                id: layoutBox

                Layout.minimumWidth: Kirigami.Units.gridUnit * 10
                enabled: page.hasLayout
                model: page.hasLayout ? page.layouts.names.map(name => page.layoutName(name)) : [i18nc("@item:inlistbox no port layout yet", "As the firmware says")]
                currentIndex: Math.max(0, page.layouts.active)
                onActivated: index => page.connection.switchLayout(index)
                Accessible.name: i18nc("@label", "Port layout")
            }

            QQC2.ToolButton {
                text: i18nc("@action:button", "New Layout…")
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
            text: i18nc("@info", "No USB ports were found")
            explanation: i18nc("@info", "The computer shows no USB controller, or its list of ports could not be read.")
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
                Accessible.name: i18nc("@label side of the computer", "Back")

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
                Accessible.name: i18nc("@label side of the computer", "Left")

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
                    text: i18nc("@label the outline of the computer", "This computer")
                    color: Kirigami.Theme.disabledTextColor
                }
            }

            ColumnLayout {
                Layout.alignment: Qt.AlignVCenter | Qt.AlignLeft
                spacing: Kirigami.Units.smallSpacing
                Accessible.role: Accessible.Grouping
                Accessible.name: i18nc("@label side of the computer", "Right")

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
                Accessible.name: i18nc("@label side of the computer", "Front")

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
            text: page.outline.placed ? i18nc("@title the ports the outline cannot place", "Other Ports") : i18nc("@title", "Ports")
        }

        QQC2.Label {
            Layout.fillWidth: true
            Layout.leftMargin: Kirigami.Units.largeSpacing
            Layout.rightMargin: Kirigami.Units.largeSpacing
            visible: !page.treeShown && !page.outline.placed && page.outline.ports.length > 0
            wrapMode: Text.Wrap
            text: i18nc("@info", "The computer's firmware does not say where its ports are, so they are listed here.")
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
            text: i18nc("@title", "Ports on a Hub or Dock")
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
            text: i18ncp("@info", "%1 port is hidden. Show as Tree to see it.", "%1 ports are hidden. Show as Tree to see them.", page.outline.hidden)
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
                    text: i18nc("@title %1 is where the USB controller is in the computer", "USB controller %1", line.modelData.controller ?? "")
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

        title: i18nc("@title:window", "Only Devices I List")
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 28
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Write Template")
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
                text: i18nc("@info", "The devices you tick are allowed in this port, each matched as Allow always matches it; every other device in this port is blocked. They need to be plugged in now, in any port.")
            }

            Repeater {
                id: deviceChoices

                model: page.connection

                QQC2.CheckBox {
                    id: choice

                    required property int handle
                    required property string label
                    required property string port

                    text: i18nc("@option:check %1 is a device name, %2 the port it is in", "%1 (port %2)", page.nameOf(choice.label), choice.port)
                    checked: page.chosen !== null && page.chosen.viaPorts.indexOf(choice.port) >= 0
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

        readonly property var kinds: ["input", "storage", "audio", "camera", "printer", "network", "smartCard", "hub", "bluetooth"]
        readonly property string picked: kindDialog.kinds[kindBox.currentIndex]

        title: i18nc("@title:window", "Only a Kind of Device")
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 28
        standardButtons: KirigamiDialogs.Dialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Write Template")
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
                text: i18nc("@info", "A device is allowed in this port only when everything it is belongs to the kind; every other device in this port is blocked.")
            }

            QQC2.ComboBox {
                id: kindBox

                Layout.fillWidth: true
                model: kindDialog.kinds.map(key => page.kindLabel(key))
                Accessible.name: i18nc("@label", "Kind of device")
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: kindDialog.picked === kindDialog.kinds[0]
                type: Kirigami.MessageType.Warning
                text: i18nc("@info", "A device that attacks the computer (BadUSB) shows up as a keyboard, so this lets it in through this port. Safer: Only Devices I List, with your own keyboard or mouse.")
            }
        }
    }

    PlainPromptDialog {
        id: templateLockoutDialog

        title: i18nc("@title:window", "Block a Keyboard or Mouse?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: page.templateLockoutText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Write Anyway")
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
                return i18nc("@title:window", "Rename Layout");
            case "duplicate":
                return i18nc("@title:window", "Duplicate Layout");
            default:
                return i18nc("@title:window", "New Layout");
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
                Accessible.name: i18nc("@label:textbox", "Name")
                maximumLength: 200
                placeholderText: i18nc("@info:placeholder", "For example, Laptop + dock")
                onAccepted: page.saveLayoutName()
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: deleteLayoutDialog

        title: i18nc("@title:window %1 is a layout's name", "Delete “%1”?", page.activeLayoutName())
        subtitle: i18nc("@info", "Its corrections to the ports are lost. Nothing in USBGuard changes.")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Delete")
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

        title: page.chosen === null ? i18nc("@title:window", "Port") : page.portName(page.chosen)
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

                    Kirigami.FormData.label: i18nc("@label:textbox", "Name:")
                    Accessible.name: i18nc("@label:textbox", "Name")
                    placeholderText: i18nc("@info:placeholder", "For example, left USB-C")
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

                    Kirigami.FormData.label: i18nc("@label:listbox", "Side:")
                    Accessible.name: i18nc("@label:listbox", "Side")
                    model: [page.chosen !== null && page.chosen.firmwareSide.length > 0 ? i18nc("@item:inlistbox %1 is the side the firmware gives", "As the firmware says (%1)", page.sideLabel(page.chosen.firmwareSide)) : i18nc("@item:inlistbox", "As the firmware says (none)"), page.sideLabel("left"), page.sideLabel("right"), page.sideLabel("back"), page.sideLabel("front")]
                    currentIndex: page.chosen === null ? 0 : Math.max(0, sideBox.keys.indexOf(page.chosen.side))
                    onActivated: index => page.connection.placePort(page.chosenId, sideBox.keys[index])
                }

                RowLayout {
                    Kirigami.FormData.label: i18nc("@label", "Place along the side:")
                    enabled: page.sideOf(page.chosen).length > 0

                    QQC2.Button {
                        readonly property bool across: page.sideOf(page.chosen) === "back" || page.sideOf(page.chosen) === "front"

                        text: across ? i18nc("@action:button move a port along its side", "Move Left") : i18nc("@action:button move a port along its side", "Move Up")
                        icon.name: across ? "go-previous" : "go-up"
                        onClicked: page.connection.movePort(page.chosenId, -1)
                    }

                    QQC2.Button {
                        readonly property bool across: page.sideOf(page.chosen) === "back" || page.sideOf(page.chosen) === "front"

                        text: across ? i18nc("@action:button move a port along its side", "Move Right") : i18nc("@action:button move a port along its side", "Move Down")
                        icon.name: across ? "go-next" : "go-down"
                        onClicked: page.connection.movePort(page.chosenId, 1)
                    }
                }

                QQC2.CheckBox {
                    text: i18nc("@option:check", "Hide this port")
                    checked: page.chosen !== null && page.chosen.hidden
                    onToggled: page.connection.hidePort(page.chosenId, checked)
                    QQC2.ToolTip.text: i18nc("@info:tooltip", "For a port inside the computer, such as the webcam's. A hidden port stays in the tree.")
                    QQC2.ToolTip.visible: hovered || visualFocus
                    Accessible.description: QQC2.ToolTip.text
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }

                QQC2.Button {
                    text: i18nc("@action:button", "Reset to Firmware")
                    icon.name: "edit-reset"
                    enabled: page.chosen !== null && page.chosen.corrected
                    onClicked: page.connection.resetPorts(page.chosenId)
                }
            }

            Kirigami.ListSectionHeader {
                Layout.fillWidth: true
                text: i18nc("@title", "Rule Template")
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.active.activeId.length === 0
                wrapMode: Text.Wrap
                text: i18nc("@info", "A template is written into the active preset, and there is none. Apply a preset first, or save the rules USBGuard has now as one.")
            }

            QQC2.Button {
                visible: page.active.activeId.length === 0
                text: i18nc("@action:button", "Go to Presets")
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
                text: page.templateText()
            }

            Kirigami.InlineMessage {
                Layout.fillWidth: true
                visible: page.template !== null && page.template.stale
                type: Kirigami.MessageType.Warning
                text: i18nc("@info", "The computer names this port differently since the template was written, so the template no longer matches it.")
                actions: [
                    Kirigami.Action {
                        text: i18nc("@action:button", "Regenerate")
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
                    text: i18nc("@action:button", "Block Everything")
                    icon.name: "dialog-cancel"
                    onClicked: page.writeTemplate("block", "", false)
                }

                QQC2.Button {
                    text: i18nc("@action:button", "Only Devices I List…")
                    icon.name: "view-list-details"
                    onClicked: devicesDialog.open()
                }

                QQC2.Button {
                    text: i18nc("@action:button", "Only a Kind of Device…")
                    icon.name: "view-filter"
                    onClicked: kindDialog.open()
                }

                QQC2.Button {
                    text: i18nc("@action:button", "Remove Template")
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
                text: i18nc("@info %1 is a preset's name", "Written first in “%1”, so it decides before the preset's other rules. Nothing changes until the preset is applied.", page.active.activeName)
            }

            Kirigami.ListSectionHeader {
                Layout.fillWidth: true
                text: i18nc("@title", "Devices")
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: page.chosen !== null && page.chosen.devices.length === 0
                wrapMode: Text.Wrap
                text: i18nc("@info", "Nothing is plugged into this port.")
            }

            Repeater {
                model: page.chosen === null ? [] : page.chosen.devices

                RowLayout {
                    id: device

                    required property var modelData

                    Layout.fillWidth: true
                    spacing: Kirigami.Units.largeSpacing
                    Accessible.role: Accessible.ListItem
                    Accessible.name: i18nc("@info accessible name of a device: %1 name, %2 state", "%1, %2", page.nameOf(device.modelData.label), page.stateLabel(device.modelData.state))

                    Kirigami.Icon {
                        Accessible.ignored: true
                        source: page.statusIcon(device.modelData.state)
                        Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
                        Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: page.nameOf(device.modelData.label)
                            textFormat: Text.PlainText
                            elide: Text.ElideRight
                            font.bold: true
                        }

                        QQC2.Label {
                            text: page.stateLabel(device.modelData.state)
                            color: Kirigami.Theme.disabledTextColor
                        }
                    }

                    Kirigami.ActionToolBar {
                        Layout.alignment: Qt.AlignVCenter
                        alignment: Qt.AlignRight
                        visible: device.modelData.handle >= 0
                        actions: [
                            Kirigami.Action {
                                text: i18nc("@action:button", "Allow")
                                icon.name: "dialog-ok-apply"
                                enabled: device.modelData.state !== "allowed" && !page.connection.busy
                                onTriggered: {
                                    portDialog.close();
                                    page.deviceAction(device.modelData.handle, "allow");
                                }
                            },
                            Kirigami.Action {
                                text: i18nc("@action:button", "Block")
                                icon.name: "dialog-cancel"
                                enabled: !page.connection.busy
                                onTriggered: {
                                    portDialog.close();
                                    page.deviceAction(device.modelData.handle, "block");
                                }
                            },
                            Kirigami.Action {
                                text: i18nc("@action:button", "Allow Always…")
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
                text: i18nc("@title", "Rules for This Port")
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: rulesForPort.shown === 0
                wrapMode: Text.Wrap
                text: i18nc("@info", "No rule names this port. Rules that match a device in any port still apply to it.")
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

                    required property string port
                    required property string target
                    required property string label
                    required property string ruleText

                    Layout.fillWidth: true
                    visible: page.namesChosen(rule.port)
                    onVisibleChanged: rulesForPort.recount()
                    text: i18nc("@info %1 is Allow, Block or Reject, %2 the device or the rule's text", "%1: %2", page.targetLabel(rule.target), rule.label.length > 0 ? rule.label : rule.ruleText)
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                }
            }
        }
    }
}
