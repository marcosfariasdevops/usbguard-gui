import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// USBGuard runs and has no rules, so it blocks every device. Choose the devices to allow: the rules are shown,
// and written over D-Bus after a confirmation. A device that is not ticked gets no rule and stays blocked.
// Device strings are shown as plain text only, and core has already cleaned them.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PolicySetup setup

    // The user chose to carry on without making a policy.
    signal skipped

    // True from the confirmation until the answer: the password prompts are open.
    property bool applying: false
    readonly property bool canApply: setup.ruleCount > 0 && setup.lockout.length === 0 && !setup.busy

    title: i18nc("@title", "Set Up USBGuard")

    actions: [
        Kirigami.Action {
            text: i18nc("@action:button", "Apply Rules…")
            icon.name: "dialog-ok-apply"
            enabled: page.canApply
            onTriggered: confirm.open()
        },
        Kirigami.Action {
            text: i18nc("@action:button", "Not Now")
            icon.name: "dialog-cancel"
            enabled: !page.setup.busy
            onTriggered: page.skipped()
        }
    ]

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

    function nameOf(label) {
        return label.length > 0 ? label : i18nc("@item device without a name", "Unnamed device");
    }

    function show(type, text) {
        message.type = type;
        message.text = text;
        message.visible = true;
    }

    function loaded(result, detail) {
        switch (result) {
        case "ok":
            message.visible = false;
            break;
        case "notEmpty":
            // someone else made a policy meanwhile
            page.connection.retry();
            break;
        case "denied":
            page.show(Kirigami.MessageType.Error, i18nc("@info", "The system refused to list the USB devices."));
            break;
        case "notRunning":
            page.show(Kirigami.MessageType.Error, i18nc("@info", "The USBGuard service is not running."));
            break;
        default:
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is the system's error message", "The USB devices could not be listed: %1", detail));
        }
    }

    function generated(result, detail, names, unfinished, prompts) {
        page.applying = false;
        switch (result) {
        case "done":
            // the connection reads the policy again and the window moves on
            page.connection.retry();
            break;
        case "notEmpty":
            page.connection.retry();
            break;
        case "pending":
            page.setup.checkPending();
            break;
        case "lockout":
            page.show(Kirigami.MessageType.Warning, i18nc("@info %1 is a list of device names, one per line", "Nothing was changed: no keyboard or mouse would work after the next restart. These would stop working:\n%1", names));
            break;
        case "nothingChosen":
            page.show(Kirigami.MessageType.Warning, i18nc("@info", "Nothing was changed: there is no device to allow."));
            break;
        case "denied":
            if (unfinished) {
                page.setup.checkPending();
            } else {
                page.show(Kirigami.MessageType.Error, i18nc("@info", "Nothing was changed: the password prompt was refused or cancelled."));
            }
            break;
        case "notRunning":
            page.show(unfinished ? Kirigami.MessageType.Warning : Kirigami.MessageType.Error, i18nc("@info", "The USBGuard service stopped. Nothing more was changed."));
            if (unfinished) {
                page.setup.checkPending();
            }
            break;
        default:
            if (unfinished) {
                page.setup.checkPending();
            } else {
                page.show(Kirigami.MessageType.Error, i18nc("@info %1 is the system's error message", "Nothing was changed: %1", detail));
            }
        }
    }

    Component.onCompleted: page.setup.load()

    Connections {
        target: page.setup

        function onLoadDone(result, detail) {
            page.loaded(result, detail);
        }

        function onReviewDone(result, detail) {
            if (result !== "ok") {
                page.loaded(result, detail);
            }
        }

        function onGenerateDone(result, detail, names, unfinished, prompts) {
            page.generated(result, detail, names, unfinished, prompts);
        }
    }

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.applying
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

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.setup.lockout.length > 0 && !page.applying
            type: Kirigami.MessageType.Warning
            text: i18nc("@info %1 is a list of device names, one per line", "No keyboard or mouse would work after the next restart. Tick your keyboard or mouse, or you could not use this computer. These would stop working:\n%1", page.setup.lockout)
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }

    KirigamiDialogs.PromptDialog {
        id: confirm

        title: i18nc("@title:window", "Write These Rules?")
        subtitle: i18nc("@info %1 says how many rules are written, %2 how many password prompts follow", "%1 %2 The devices that are ticked are allowed now. The others get no rule and stay blocked.", i18np("%1 rule will be written.", "%1 rules will be written.", page.setup.ruleCount), i18np("The password is asked for once.", "The password is asked for %1 times.", page.setup.prompts))
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Write Rules")
                icon.name: "dialog-ok-apply"
                onTriggered: {
                    confirm.close();
                    page.applying = true;
                    page.setup.generate(i18nc("@label the name of a change in the password prompt", "the rules for the devices you chose"));
                }
            }
        ]
    }

    ListView {
        id: list

        model: page.setup
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

        header: ColumnLayout {
            width: list.width
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.topMargin: Kirigami.Units.largeSpacing
                wrapMode: Text.Wrap
                text: i18nc("@info", "USBGuard is running and has no rules yet, so it blocks every USB device. Choose the devices to allow. A device you leave unticked gets no rule and stays blocked until you allow it.")
            }

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: i18nc("@info", "Devices in a port you can plug into, and storage devices, are not ticked: tick only what you trust. A USB keyboard or mouse counts too, so tick the ones you use.")
            }
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property int handle
            required property string label
            required property string vendor
            required property string product
            required property string deviceId
            required property string kind
            required property string kindIcon
            required property string port
            required property bool external
            required property bool storage
            required property bool always
            required property bool chosen
            required property string rule

            readonly property string title: page.nameOf(label)
            readonly property string maker: [vendor, product].filter(part => part.length > 0).join(" ")
            readonly property string callOut: {
                if (always) {
                    return i18nc("@info", "Part of the computer's own USB controller: always allowed");
                }
                if (external && storage) {
                    return i18nc("@info", "External storage device: it can hold files");
                }
                if (storage) {
                    return i18nc("@info", "Storage device: it can hold files");
                }
                if (external) {
                    return i18nc("@info", "External device: in a port you can plug into");
                }
                return "";
            }

            width: ListView.view.width
            hoverEnabled: false
            enabled: !row.always && !page.setup.busy
            onClicked: page.setup.setChecked(row.index, !row.chosen)

            Accessible.role: Accessible.CheckBox
            Accessible.checkable: true
            Accessible.checked: row.chosen
            Accessible.name: row.callOut.length > 0 ? i18nc("@info accessible name of a device to allow: %1 name, %2 kind, %3 port, %4 what is called out", "%1, %2, port %3, %4", title, page.kindLabel(kind), port, callOut) : i18nc("@info accessible name of a device to allow: %1 name, %2 kind, %3 port", "%1, %2, port %3", title, page.kindLabel(kind), port)
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                QQC2.CheckBox {
                    checked: row.chosen
                    enabled: row.enabled
                    focusPolicy: Qt.NoFocus
                    Accessible.ignored: true
                    onToggled: page.setup.setChecked(row.index, checked)
                }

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
                        text: i18nc("@info %1 is the kind of device, %2 the port", "%1 · port %2", page.kindLabel(row.kind), row.port)
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        opacity: 0.8
                    }

                    RowLayout {
                        visible: row.callOut.length > 0
                        spacing: Kirigami.Units.smallSpacing

                        Kirigami.Icon {
                            Accessible.ignored: true
                            source: row.always ? "dialog-information" : "dialog-warning"
                            Layout.preferredWidth: Kirigami.Units.iconSizes.small
                            Layout.preferredHeight: Kirigami.Units.iconSizes.small
                        }

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: row.callOut
                            wrapMode: Text.Wrap
                            color: row.always ? Kirigami.Theme.textColor : Kirigami.Theme.neutralTextColor
                        }
                    }
                }
            }
        }

        footer: ColumnLayout {
            width: list.width
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Heading {
                Layout.topMargin: Kirigami.Units.largeSpacing
                level: 3
                text: i18nc("@title", "Rules to Write")
            }

            QQC2.TextArea {
                Layout.fillWidth: true
                readOnly: true
                selectByMouse: true
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.WrapAnywhere
                font: Kirigami.Theme.fixedWidthFont
                text: page.setup.rules
                Accessible.role: Accessible.EditableText
                Accessible.name: i18nc("@info:accessible", "Rules to write")
            }

            QQC2.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: i18nc("@info %1 says how many rules there are, %2 how many password prompts writing them takes", "%1 %2", i18np("%1 rule.", "%1 rules.", page.setup.ruleCount), i18np("Writing them asks for the password once.", "Writing them asks for the password %1 times.", page.setup.prompts))
            }
        }
    }
}
