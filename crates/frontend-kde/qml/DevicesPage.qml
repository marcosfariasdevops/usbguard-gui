import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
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

    title: Words.devicesDevicesTitle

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

    // Closes the dialogs without their answer being taken as a Cancel.
    function closeDialogs() {
        lockoutDialog.answered = true;
        lockoutDialog.close();
        alwaysDialog.close();
    }

    // An action starts for this device, named as a sentence names it: a dialog still open for another one is closed first.
    function begin(handle, label, port, scope) {
        page.closeDialogs();
        message.visible = false;
        const devices = page.known;
        devices[handle] = {
            label: label,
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
            if (dialog.opened && page.connection.describe(dialog.handle).label === undefined) {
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

    function finished(handle, result, names, text) {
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
        case "gone":
        case "shadowed":
            page.show(Kirigami.MessageType.Warning, text);
            break;
        case "busy":
            break;
        default:
            // denied, notRunning and any other failure
            page.show(Kirigami.MessageType.Error, text);
        }
    }

    Connections {
        target: page.connection

        function onActionFinished(handle, result, detail, names, text) {
            page.finished(handle, result, names, text);
        }

        function onRowsRemoved() {
            page.closeGoneDialogs();
        }

        function onConnectedChanged() {
            if (!page.connection.connected) {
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
            text: Words.devicesWaitingForPrompt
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

        title: LockoutText.blockTitle(page.lockoutCertain)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: LockoutText.blockText(page.lockoutCertain, lockoutDialog.label, page.lockoutNames)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.devicesBlockAnyway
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
                page.show(Kirigami.MessageType.Information, DevicesText.notBlocked(label));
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

        title: Words.devicesAlwaysTitle
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.devicesAlwaysButton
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
                        return DevicesText.alwaysAnyOfModel(alwaysDialog.label);
                    }
                    if (onlyPort.checked) {
                        return DevicesText.alwaysOnlyPort(alwaysDialog.label, alwaysDialog.port);
                    }
                    return DevicesText.alwaysAnyPort(alwaysDialog.label);
                }
            }

            QQC2.CheckBox {
                id: onlyPort

                text: Words.devicesOnlyThisPort
                checked: false
            }

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: Words.devicesTwoPrompts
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
                    text: Words.devicesColumnName
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.kindWidth
                    text: Words.devicesColumnKind
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.linkWidth
                    text: Words.devicesColumnConnection
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.portWidth
                    visible: page.columns > 1
                    text: Words.devicesColumnPort
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.idWidth
                    visible: page.columns > 1
                    text: Words.devicesColumnUsbId
                    font.bold: true
                    elide: Text.ElideRight
                }

                Cell {
                    cellWidth: page.stateWidth
                    text: Words.devicesColumnState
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
            visible: page.connection.connected && list.count === 0
            icon.name: "drive-removable-media-usb"
            text: Words.devicesNoDevices
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int handle
            // what heads the row: the device's name or ID, or the words for a device without one
            required property string title
            // the vendor and product from the USB ID database, the ones that are known
            required property string maker
            // the line under the title, with the USB ID; a device that cannot be read shows the daemon's text there
            required property string makerLine
            // the same line without the USB ID, for the layout that shows the ID in a column
            required property string makerAlone
            required property string deviceId
            required property string kindText
            required property string kindIcon
            required property string port
            required property string deviceState
            required property string scope
            required property bool input
            // how a sentence names the device: its name or ID, or the words for a device without one
            required property string sentenceName
            // the daemon describes it in words this app cannot read
            required property bool unreadable
            // how it reaches the computer, in words; empty when the daemon does not say
            required property string linkText
            // the device's state in words
            required property string stateText

            readonly property bool anyOfModel: !unreadable && scope === "anyOfModel"

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: DevicesText.deviceAccessible(title, kindText, linkText, port, stateText)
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
                        text: page.columns > 1 ? row.makerAlone : row.makerLine
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: page.columns === 0
                        text: DevicesText.kindLinkPort(row.kindText, row.linkText, row.port)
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
                            text: row.stateText
                            font.bold: true
                        }

                        QQC2.Label {
                            visible: row.anyOfModel
                            text: Words.devicesAnyOfModel
                            color: Kirigami.Theme.disabledTextColor
                        }
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: page.columns > 0 && row.anyOfModel
                        text: Words.devicesAnyOfModel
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
                        text: row.stateText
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
                            text: Words.devicesAllow
                            icon.name: "dialog-ok-apply"
                            enabled: row.deviceState !== "allowed" && !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.sentenceName, row.port, row.scope);
                                page.connection.allow(row.handle);
                            }
                        },
                        Kirigami.Action {
                            text: Words.devicesBlock
                            icon.name: "dialog-cancel"
                            enabled: !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.sentenceName, row.port, row.scope);
                                page.connection.block(row.handle, false);
                            }
                        },
                        Kirigami.Action {
                            text: Words.devicesAllowAlways
                            icon.name: "list-add"
                            // a rule cannot be written from a description that cannot be read
                            visible: !row.unreadable
                            enabled: !page.connection.busy
                            onTriggered: {
                                page.begin(row.handle, row.sentenceName, row.port, row.scope);
                                page.askAlways(row.handle);
                            }
                        }
                    ]
                }
            }
        }
    }
}
