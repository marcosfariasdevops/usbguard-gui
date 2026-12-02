import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The connected USB devices, live from USBGuard, with Allow, Block and Allow Always for each.
// Device strings are shown as plain text only (textFormat PlainText), and core has already removed
// control and bidi characters and cut them to a length.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection

    // The devices actions were begun for, by handle: {label, port, scope}. The messages and dialogs
    // that follow an action name the device of its own handle, not the last one begun.
    property var known: ({})
    // The input devices a confirmed Block would stop, one per line, and how sure that is.
    property string lockoutNames: ""
    property bool lockoutCertain: false

    title: i18nc("@title", "Devices")

    // The list as columns once it has room for them, and more of them the wider it is (#205): 0 the
    // stacked lines, 1 kind, connection and state in columns, 2 also the port and the USB ID.
    readonly property int columns: list.width >= Kirigami.Units.gridUnit * 64 ? 2 : list.width >= Kirigami.Units.gridUnit * 54 ? 1 : 0
    // The widths of the columns, shared by the header and the rows.
    readonly property real kindWidth: Kirigami.Units.gridUnit * 7
    readonly property real linkWidth: Kirigami.Units.gridUnit * 10
    readonly property real portWidth: Kirigami.Units.gridUnit * 4
    readonly property real idWidth: Kirigami.Units.gridUnit * 5
    readonly property real stateWidth: Kirigami.Units.gridUnit * 6
    readonly property real actionsWidth: Kirigami.Units.gridUnit * 17

    // A column of the list: exactly its width, whatever its text, so the columns line up row under row.
    component Cell: QQC2.Label {
        property real cellWidth

        Layout.preferredWidth: cellWidth
        Layout.minimumWidth: cellWidth
        Layout.maximumWidth: cellWidth
        textFormat: Text.PlainText
        elide: Text.ElideRight
    }

    function kindLabel(key) {
        switch (key) {
        case "keyboard":
            return i18nc("@label kind of USB device", "Keyboard");
        case "mouse":
            return i18nc("@label kind of USB device", "Mouse");
        case "input":
            return i18nc("@label kind of USB device", "Input device");
        case "storage":
            return i18nc("@label kind of USB device", "Storage");
        case "hub":
            return i18nc("@label kind of USB device", "Hub");
        case "bluetooth":
            return i18nc("@label kind of USB device", "Bluetooth adapter");
        case "audio":
            return i18nc("@label kind of USB device", "Audio");
        case "camera":
            return i18nc("@label kind of USB device", "Camera");
        case "printer":
            return i18nc("@label kind of USB device", "Printer");
        case "network":
            return i18nc("@label kind of USB device", "Network or modem");
        case "smartCard":
            return i18nc("@label kind of USB device", "Smart card reader");
        default:
            return i18nc("@label kind of USB device", "Other device");
        }
    }

    function alsoLabel(keys) {
        return keys.split(",").map(key => page.kindLabel(key)).join(", ");
    }

    // How a device reaches the computer, in words; empty when the daemon does not say.
    function linkLabel(key, hub) {
        switch (key) {
        case "builtIn":
            return i18nc("@info how a device is connected", "Built in");
        case "computer":
            return i18nc("@info how a device is connected", "Plugged into the computer");
        case "hub":
            return hub.length > 0 ? i18nc("@info how a device is connected, %1 is the hub's name", "Behind hub “%1”", hub) : i18nc("@info how a device is connected", "Behind a hub");
        default:
            return "";
        }
    }

    function stateLabel(key) {
        switch (key) {
        case "allowed":
            return i18nc("@label device state", "Allowed");
        case "blocked":
            return i18nc("@label device state", "Blocked");
        default:
            return i18nc("@label device state", "Rejected");
        }
    }

    function stateIcon(key) {
        switch (key) {
        case "allowed":
            return "emblem-success";
        case "blocked":
            return "emblem-locked";
        default:
            return "emblem-error";
        }
    }

    function nameOf(label) {
        return label.length > 0 ? label : i18nc("@item device without a name", "Unnamed device");
    }

    function lockoutText() {
        const why = page.lockoutCertain ? i18nc("@info %1 is a device name", "Blocking “%1” leaves no keyboard or mouse that is known to keep working. You may not be able to allow anything again from this computer.", lockoutDialog.label) : i18nc("@info %1 is a device name", "Blocking “%1” may leave no keyboard or mouse working, depending on conditions in the rules. You may not be able to allow anything again from this computer.", lockoutDialog.label);
        return i18nc("@info %1 is why blocking is risky, %2 a list of device names, one per line", "%1\n\nThese would stop working:\n%2", why, page.lockoutNames);
    }

    // Closes the dialogs without their answer being taken as a Cancel.
    function closeDialogs() {
        lockoutDialog.answered = true;
        lockoutDialog.close();
        alwaysDialog.close();
    }

    // An action starts for this device: a dialog still open for another one is closed first.
    function begin(handle, label, port, scope) {
        page.closeDialogs();
        message.visible = false;
        const devices = page.known;
        devices[handle] = {
            label: nameOf(label),
            port: port,
            scope: scope
        };
        page.known = devices;
    }

    // Allow Always for the device begin() named, as from its button.
    function askAlways(handle) {
        const device = page.known[handle];
        alwaysDialog.handle = handle;
        alwaysDialog.label = device.label;
        alwaysDialog.port = device.port;
        alwaysDialog.scope = device.scope;
        alwaysDialog.open();
    }

    // Closes a dialog whose device is not in the list any more.
    function closeGoneDialogs() {
        for (const dialog of [lockoutDialog, alwaysDialog]) {
            if (dialog.opened && page.connection.describe(dialog.handle) === "{}") {
                if (dialog === lockoutDialog) {
                    lockoutDialog.answered = true;
                }
                dialog.close();
            }
        }
    }

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    function finished(handle, result, detail, names, policyChanged) {
        const device = page.known[handle] === undefined ? "" : page.known[handle].label;
        switch (result) {
        case "done":
            message.visible = false;
            break;
        case "confirmCertain":
        case "confirmPossible":
            page.lockoutCertain = result === "confirmCertain";
            page.lockoutNames = names;
            lockoutDialog.handle = handle;
            lockoutDialog.label = device;
            lockoutDialog.open();
            break;
        case "denied":
            page.show(Kirigami.MessageType.Error, policyChanged ? i18nc("@info %1 is a device name", "The rule for “%1” was added, but it was not allowed to work now: the password prompt was refused or cancelled. It is still blocked.", device) : i18nc("@info %1 is a device name", "“%1” was not changed: the password prompt was refused or cancelled.", device));
            break;
        case "notRunning":
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is a device name", "“%1” was not changed: the USBGuard service is not running.", device));
            break;
        case "gone":
            page.show(Kirigami.MessageType.Warning, i18nc("@info %1 is a device name", "“%1” is no longer connected, so nothing was changed.", device));
            break;
        case "shadowed":
            page.show(Kirigami.MessageType.Warning, i18nc("@info %1 is a device name", "“%1” is allowed now, but an earlier rule still blocks it when it is plugged in again. Review the rules.", device));
            break;
        case "busy":
            break;
        default:
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is a device name, %2 the system's error message", "“%1” was not changed: %2", device, detail));
        }
    }

    Connections {
        target: page.connection

        function onActionFinished(handle, result, detail, names, policyChanged) {
            page.finished(handle, result, detail, names, policyChanged);
        }

        function onRowsRemoved() {
            page.closeGoneDialogs();
        }

        function onStateChanged() {
            if (page.connection.state !== "connected") {
                page.closeDialogs();
            }
        }
    }

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.connection.busy
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Waiting for the password prompt…")
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        PlainMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
        }
    }

    PlainPromptDialog {
        id: lockoutDialog

        // The device this dialog was opened for, and whether it was answered with Block Anyway (or
        // closed by the page); a close without either is a Cancel.
        property int handle: -1
        property string label: ""
        property bool answered: false

        title: page.lockoutCertain ? i18nc("@title:window", "Block the Only Keyboard or Mouse?") : i18nc("@title:window", "Block a Keyboard or Mouse?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: page.lockoutText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Block Anyway")
                icon.name: "dialog-cancel"
                onTriggered: {
                    const handle = lockoutDialog.handle;
                    lockoutDialog.answered = true;
                    lockoutDialog.close();
                    page.connection.block(handle, true);
                }
            }
        ]
        onAboutToShow: answered = false
        onClosed: {
            if (!answered) {
                page.show(Kirigami.MessageType.Information, i18nc("@info %1 is a device name", "“%1” was not blocked and stays allowed.", label));
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: alwaysDialog

        // The device this dialog was opened for.
        property int handle: -1
        property string label: ""
        property string port: ""
        property string scope: ""

        title: i18nc("@title:window", "Allow Always")
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Allow Always")
                icon.name: "dialog-ok-apply"
                onTriggered: {
                    // read before close(): without animations the dialog is reset inside it
                    const handle = alwaysDialog.handle;
                    const only = onlyPort.checked;
                    alwaysDialog.close();
                    page.connection.allowAlways(handle, only);
                }
            }
        ]

        ColumnLayout {
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: {
                    if (alwaysDialog.scope === "anyOfModel" && !onlyPort.checked) {
                        return i18nc("@info %1 is a device name", "“%1” has no serial number, so the rule allows any device of this model, in any port.", alwaysDialog.label);
                    }
                    if (onlyPort.checked) {
                        return i18nc("@info %1 is a device name, %2 a port", "The rule allows “%1” only in port %2.", alwaysDialog.label, alwaysDialog.port);
                    }
                    return i18nc("@info %1 is a device name", "The rule allows “%1” in any port.", alwaysDialog.label);
                }
            }

            QQC2.CheckBox {
                id: onlyPort

                text: i18nc("@option:check", "Only in this port")
                checked: false
            }

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: i18nc("@info", "Two password prompts follow: one to add the rule and one to allow the device now.")
            }
        }

        onAboutToShow: onlyPort.checked = false
    }

    ListView {
        id: list

        model: page.connection
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

        // stays at the top while the list scrolls under it
        headerPositioning: ListView.OverlayHeader
        header: QQC2.ItemDelegate {
            // an ItemDelegate like the rows, so its padding and spacing put each title over its column
            width: ListView.view.width
            visible: page.columns > 0
            height: visible ? implicitHeight : 0
            z: 2
            hoverEnabled: false
            down: false
            focusPolicy: Qt.NoFocus
            Accessible.ignored: true
            background: Rectangle {
                color: Kirigami.Theme.backgroundColor

                Kirigami.Separator {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                }
            }

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Item {
                    Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                    Layout.minimumWidth: Kirigami.Units.iconSizes.medium
                }

                QQC2.Label {
                    // the space the other columns leave, whatever its text
                    Layout.fillWidth: true
                    Layout.preferredWidth: 0
                    text: i18nc("@title:column", "Name")
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.kindWidth
                    text: i18nc("@title:column", "Kind")
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.linkWidth
                    text: i18nc("@title:column how a device is connected", "Connection")
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.portWidth
                    visible: page.columns > 1
                    text: i18nc("@title:column", "Port")
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.idWidth
                    visible: page.columns > 1
                    text: i18nc("@title:column", "USB ID")
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.stateWidth
                    text: i18nc("@title:column", "State")
                    font.bold: true
                    elide: Text.ElideRight
                }

                Item {
                    Layout.preferredWidth: page.actionsWidth
                    Layout.minimumWidth: page.actionsWidth
                }
            }
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.largeSpacing * 4
            visible: page.connection.state === "connected" && list.count === 0
            icon.name: "drive-removable-media-usb"
            text: i18nc("@info", "No USB devices are connected")
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int handle
            required property string deviceName
            required property string vendor
            required property string product
            required property string deviceId
            required property string kind
            required property string kindIcon
            required property string alsoKinds
            required property string port
            required property string deviceState
            required property string scope
            required property bool input
            required property string label
            // the daemon describes it in words this app cannot read: deviceName is that text
            required property bool unreadable
            // how it reaches the computer: builtIn, computer, hub (behind hubName, empty when not listed) or unknown
            required property string link
            required property string hubName

            readonly property string title: unreadable ? i18nc("@label a device this app cannot read", "Unreadable device") : page.nameOf(label)
            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property bool anyOfModel: !unreadable && scope === "anyOfModel"
            readonly property string linkText: page.linkLabel(link, hubName)
            readonly property string kindText: alsoKinds.length > 0 ? i18nc("@info %1 is the kind of device, %2 more kinds", "%1, also %2", page.kindLabel(kind), page.alsoLabel(alsoKinds)) : page.kindLabel(kind)

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: linkText.length > 0 ? i18nc("@info accessible name of a device: %1 name, %2 kind, %3 how it is connected, %4 port, %5 state", "%1, %2, %3, port %4, %5", title, kindText, linkText, port, page.stateLabel(deviceState)) : i18nc("@info accessible name of a device: %1 name, %2 kind, %3 port, %4 state", "%1, %2, port %3, %4", title, kindText, port, page.stateLabel(deviceState))
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.kindIcon
                    Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                    Layout.alignment: page.columns > 0 ? Qt.AlignVCenter : Qt.AlignTop
                }

                ColumnLayout {
                    // with columns, the space the others leave, whatever its text
                    Layout.fillWidth: true
                    Layout.preferredWidth: page.columns > 0 ? 0 : -1
                    spacing: 0

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 4
                        text: row.title
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: text.length > 0
                        // with a USB ID column the ID is not repeated here
                        text: row.unreadable ? row.deviceName : page.columns > 1 ? row.maker : row.maker.length > 0 ? i18nc("@info %1 vendor and product from the USB ID database, %2 the USB ID", "%1 (%2)", row.maker, row.deviceId) : row.deviceId
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: page.columns === 0
                        text: row.linkText.length > 0 ? i18nc("@info %1 is the kind of device, %2 how it is connected, %3 the port", "%1 · %2 · port %3", row.kindText, row.linkText, row.port) : i18nc("@info %1 is the kind of device, %2 the port", "%1 · port %2", row.kindText, row.port)
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }

                    RowLayout {
                        visible: page.columns === 0
                        spacing: Kirigami.Units.smallSpacing

                        Kirigami.Icon {
                            Accessible.ignored: true
                            source: page.stateIcon(row.deviceState)
                            Layout.preferredWidth: Kirigami.Units.iconSizes.small
                            Layout.preferredHeight: Kirigami.Units.iconSizes.small
                        }

                        QQC2.Label {
                            text: page.stateLabel(row.deviceState)
                            font.bold: true
                        }

                        QQC2.Label {
                            visible: row.anyOfModel
                            text: i18nc("@info next to the Allow Always button", "Allow Always: any device of this model")
                            color: Kirigami.Theme.disabledTextColor
                        }
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: page.columns > 0 && row.anyOfModel
                        text: i18nc("@info next to the Allow Always button", "Allow Always: any device of this model")
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }
                }

                Cell {
                    cellWidth: page.kindWidth
                    visible: page.columns > 0
                    text: row.kindText
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.linkWidth
                    visible: page.columns > 0
                    text: row.linkText
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.portWidth
                    visible: page.columns > 1
                    text: row.port
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.idWidth
                    visible: page.columns > 1
                    text: row.deviceId
                    textFormat: Text.PlainText
                    elide: Text.ElideRight
                }

                RowLayout {
                    Layout.preferredWidth: page.stateWidth
                    Layout.minimumWidth: page.stateWidth
                    Layout.maximumWidth: page.stateWidth
                    visible: page.columns > 0
                    spacing: Kirigami.Units.smallSpacing

                    Kirigami.Icon {
                        Accessible.ignored: true
                        source: page.stateIcon(row.deviceState)
                        Layout.preferredWidth: Kirigami.Units.iconSizes.small
                        Layout.preferredHeight: Kirigami.Units.iconSizes.small
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: page.stateLabel(row.deviceState)
                        font.bold: true
                        elide: Text.ElideRight
                    }
                }

                Kirigami.ActionToolBar {
                    // a column of its own when there are columns, so the buttons line up row under row
                    Layout.preferredWidth: page.columns > 0 ? page.actionsWidth : -1
                    Layout.minimumWidth: page.columns > 0 ? page.actionsWidth : -1
                    Layout.maximumWidth: page.columns > 0 ? page.actionsWidth : Number.POSITIVE_INFINITY
                    Layout.fillWidth: page.columns === 0
                    Layout.alignment: Qt.AlignVCenter
                    alignment: Qt.AlignRight
                    actions: [
                        Kirigami.Action {
                            text: i18nc("@action:button", "Allow")
                            icon.name: "dialog-ok-apply"
                            enabled: row.deviceState !== "allowed" && !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.label, row.port, row.scope);
                                page.connection.allow(row.handle);
                            }
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Block")
                            icon.name: "dialog-cancel"
                            enabled: !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.label, row.port, row.scope);
                                page.connection.block(row.handle, false);
                            }
                        },
                        Kirigami.Action {
                            text: i18nc("@action:button", "Allow Always…")
                            icon.name: "list-add"
                            // a rule cannot be written from a description that cannot be read
                            visible: !row.unreadable
                            enabled: !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.label, row.port, row.scope);
                                page.askAlways(row.handle);
                            }
                        }
                    ]
                }
            }
        }
    }
}
