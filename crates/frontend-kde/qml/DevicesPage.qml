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

    title: Words.devicesDevicesTitle

    actions: [
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    // Closes the dialogs. A Block that would leave no keyboard or mouse is the session's question (Main.qml), which it
    // withdraws by itself.
    function closeDialogs() {
        alwaysDialog.close();
    }

    // An action starts for a device: a dialog still open for another one is closed first.
    function begin() {
        page.closeDialogs();
        message.visible = false;
    }

    // Allow Always for the device begin() named, as from its button.
    function askAlways(handle) {
        alwaysDialog.handle = handle;
        alwaysDialog.open();
    }

    // Closes Allow always's dialog when its device is not in the list any more.
    function closeGoneDialogs() {
        if (alwaysDialog.opened && page.connection.describe(alwaysDialog.handle).label === undefined) {
            alwaysDialog.close();
        }
    }

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    // What came of an action: its words and how they are shown (tone) are core's. A Block that would leave no keyboard
    // or mouse ("asked") is the session's question.
    function finished(handle, result, tone, text) {
        switch (result) {
        case "done":
            message.visible = false;
            break;
        case "asked":
            break;
        default:
            if (text.length > 0) {
                message.tell(tone, text);
            }
        }
    }

    Connections {
        target: page.connection

        function onActionFinished(handle, result, tone, text) {
            page.finished(handle, result, tone, text);
        }

        function onRowsRemoved() {
            // why: a device whose state changed leaves its group and comes back in the other, so only its absence after
            // the change counts
            Qt.callLater(page.closeGoneDialogs);
        }

        function onConnectedChanged() {
            if (!page.connection.connected) {
                page.closeDialogs();
            }
        }
    }

    header: ColumnLayout {
        spacing: 0

        StateBanners {
            Layout.fillWidth: true
            connection: page.connection
            host: page
        }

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

    KirigamiDialogs.PromptDialog {
        id: alwaysDialog

        maximumWidth: Kirigami.Units.gridUnit * 25
        // The device this dialog was opened for.
        property int handle: -1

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
                // which sentence it is, is core's
                text: page.connection.alwaysQuestion(alwaysDialog.handle, onlyPort.checked)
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
        reuseItems: false

        // the blocked devices first, then the allowed ones, as core orders them
        section.property: "group"
        section.delegate: Kirigami.ListSectionHeader {
            required property string section

            width: ListView.view.width
            text: page.connection.groupTitles[section]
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
            // its maker and USB ID, what it is, how it is connected and its port, in one line
            required property string details
            // "blocked" or "allowed": which of the two actions its state asks for
            required property string group
            required property string kindIcon
            // Allow always lets in any device of the model, which its item in the menu says
            required property bool anyOfModel
            // Allow always is on the row: not for a device whose description this app cannot read
            required property bool offersAllowAlways
            // whether each action takes a click now, as core says of the device and of the request that waits
            required property bool canAllow
            required property bool canBlock
            required property bool canAllowAlways
            // the row's name for a screen reader, as core builds it
            required property string accessibleName

            readonly property bool blocked: row.group === "blocked"

            function allow() {
                page.begin();
                page.connection.allow(row.handle);
            }

            function block() {
                page.begin();
                page.connection.block(row.handle);
            }

            width: ListView.view.width
            hoverEnabled: false
            down: false

            Accessible.role: Accessible.ListItem
            Accessible.name: accessibleName
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.kindIcon
                    Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.title
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.details
                        textFormat: Text.PlainText
                        wrapMode: Text.Wrap
                        font: Kirigami.Theme.smallFont
                        color: Kirigami.Theme.disabledTextColor
                    }
                }

                // the one action the state asks for; the others are in the menu beside it
                QQC2.Button {
                    text: row.blocked ? Words.devicesAllow : Words.devicesBlock
                    icon.name: row.blocked ? "dialog-ok-apply" : "dialog-cancel"
                    enabled: row.blocked ? row.canAllow : row.canBlock
                    onClicked: row.blocked ? row.allow() : row.block()
                }

                RowMenu {
                    visible: row.offersAllowAlways || row.blocked

                    RowMenuItem {
                        text: Words.devicesAllowAlways
                        icon.name: "list-add"
                        visible: row.offersAllowAlways
                        enabled: row.canAllowAlways
                        hint: row.anyOfModel ? Words.devicesAnyOfModel : ""
                        onTriggered: {
                            page.begin();
                            page.askAlways(row.handle);
                        }
                    }

                    RowMenuItem {
                        text: Words.devicesBlock
                        icon.name: "dialog-cancel"
                        visible: row.blocked
                        enabled: row.canBlock
                        onTriggered: row.block()
                    }
                }
            }
        }
    }
}
