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

    // The ports as core groups them, see usbguard_gui_core::ports::Outline::to_json.
    readonly property var outline: JSON.parse(page.connection.portMap)
    // Every port as a tree, instead of the outline.
    property bool treeShown: false
    // The port the dialog shows.
    property var chosen: null

    // A device action asked for from the port dialog; Main runs it on the Devices page.
    signal deviceAction(int handle, string action)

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
            text: i18nc("@action:intoolbar", "Refresh")
            icon.name: "view-refresh"
            onTriggered: page.connection.refreshPorts()
        }
    ]

    Component.onCompleted: page.connection.refreshPorts()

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

    function portName(port) {
        return i18nc("@label %1 is the kernel's names for a USB port, such as 1-2", "Port %1", page.names(port));
    }

    function accessibleName(port) {
        return i18nc("@info accessible name of a port: %1 its name, %2 what is in it, %3 its state", "%1: %2, %3", page.portName(port), page.contents(port), page.statusLabel(port));
    }

    function open(port) {
        page.chosen = port;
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
        text: page.contents(button.modelData)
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
                source: page.statusIcon(row.port.status)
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
                        if (row.port.usb3) {
                            parts.push(i18nc("@label", "USB 3"));
                        }
                        return parts.join(" · ");
                    }
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                    opacity: 0.8
                }
            }
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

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
                    opacity: 0.7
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
            opacity: 0.8
        }

        Repeater {
            model: page.treeShown ? [] : page.outline.ports

            PortRow {
                required property var modelData

                port: modelData
            }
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
        id: portDialog

        title: page.chosen === null ? i18nc("@title:window", "Port") : page.portName(page.chosen)
        padding: Kirigami.Units.largeSpacing
        preferredWidth: Kirigami.Units.gridUnit * 38
        standardButtons: KirigamiDialogs.Dialog.Close

        ColumnLayout {
            spacing: Kirigami.Units.largeSpacing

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
                            opacity: 0.8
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
                opacity: 0.8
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
