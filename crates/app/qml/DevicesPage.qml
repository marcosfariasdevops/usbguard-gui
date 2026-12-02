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

    // What the last action was for, to name it in the message and the dialogs that follow.
    property int actingHandle: -1
    property string actingLabel: ""
    property string actingPort: ""
    property string actingScope: ""
    // The input devices a confirmed Block would stop, one per line, and how sure that is.
    property string lockoutNames: ""
    property bool lockoutCertain: false

    title: i18nc("@title", "Devices")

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
        const why = page.lockoutCertain ? i18nc("@info %1 is a device name", "Blocking “%1” leaves no keyboard or mouse that is known to keep working. It may then be impossible to allow anything again from this computer.", page.actingLabel) : i18nc("@info %1 is a device name", "Blocking “%1” may leave no keyboard or mouse working, depending on conditions in the rules. It may then be impossible to allow anything again from this computer.", page.actingLabel);
        return i18nc("@info %1 is why blocking is risky, %2 a list of device names, one per line", "%1\n\nThese would stop working:\n%2", why, page.lockoutNames);
    }

    function begin(handle, label, port, scope) {
        message.visible = false;
        actingHandle = handle;
        actingLabel = nameOf(label);
        actingPort = port;
        actingScope = scope;
    }

    // Allow Always for the device begin() named, as from its button.
    function askAlways() {
        alwaysDialog.open();
    }

    function show(type, text) {
        message.type = type;
        message.text = text;
        message.visible = true;
    }

    function finished(handle, result, detail, names, policyChanged) {
        const device = page.actingLabel;
        switch (result) {
        case "done":
            message.visible = false;
            break;
        case "confirmCertain":
        case "confirmPossible":
            page.lockoutCertain = result === "confirmCertain";
            page.lockoutNames = names;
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

        Kirigami.InlineMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }

    KirigamiDialogs.PromptDialog {
        id: lockoutDialog

        title: page.lockoutCertain ? i18nc("@title:window", "Block the only keyboard or mouse?") : i18nc("@title:window", "Block a keyboard or mouse?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        subtitle: page.lockoutText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Block Anyway")
                icon.name: "dialog-cancel"
                onTriggered: {
                    lockoutDialog.close();
                    page.connection.block(page.actingHandle, true);
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: alwaysDialog

        title: i18nc("@title:window", "Allow Always")
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Allow Always")
                icon.name: "dialog-ok-apply"
                onTriggered: {
                    alwaysDialog.close();
                    page.connection.allowAlways(page.actingHandle, onlyPort.checked);
                }
            }
        ]

        ColumnLayout {
            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: {
                    if (page.actingScope === "anyOfModel" && !onlyPort.checked) {
                        return i18nc("@info %1 is a device name", "“%1” has no serial number, so the rule allows any device of this model, in any port.", page.actingLabel);
                    }
                    if (onlyPort.checked) {
                        return i18nc("@info %1 is a device name, %2 a port", "The rule allows “%1” only in port %2.", page.actingLabel, page.actingPort);
                    }
                    return i18nc("@info %1 is a device name", "The rule allows “%1” in any port.", page.actingLabel);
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

        onClosed: onlyPort.checked = false
    }

    ListView {
        id: list

        model: page.connection
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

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

            readonly property string title: page.nameOf(label)
            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property string kindText: alsoKinds.length > 0 ? i18nc("@info %1 is the kind of device, %2 more kinds", "%1, also %2", page.kindLabel(kind), page.alsoLabel(alsoKinds)) : page.kindLabel(kind)

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: i18nc("@info accessible name of a device: %1 name, %2 kind, %3 port, %4 state", "%1, %2, port %3, %4", title, kindText, port, page.stateLabel(deviceState))
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.kindIcon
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
                        text: row.title
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: text.length > 0
                        text: row.maker.length > 0 ? i18nc("@info %1 vendor and product from the USB ID database, %2 the USB ID", "%1 (%2)", row.maker, row.deviceId) : row.deviceId
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        opacity: 0.8
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: i18nc("@info %1 is the kind of device, %2 the port", "%1 · port %2", row.kindText, row.port)
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        opacity: 0.8
                    }

                    RowLayout {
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
                            visible: row.scope === "anyOfModel"
                            text: i18nc("@info next to the Allow Always button", "Allow Always: any device of this model")
                            opacity: 0.8
                        }
                    }
                }

                Kirigami.ActionToolBar {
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
                            enabled: !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.label, row.port, row.scope);
                                alwaysDialog.open();
                            }
                        }
                    ]
                }
            }
        }
    }
}
