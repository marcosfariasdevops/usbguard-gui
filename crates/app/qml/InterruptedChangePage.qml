import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// An earlier change to the rules (writing a policy, restoring one) did not end: a record of it is kept so
// this can be settled. Ask which way to go: put the old rules back, or finish the change.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PolicySetup setup

    // The system's text when the record itself cannot be read; empty otherwise.
    property string unreadable: ""
    // The way the user chose, to carry on after the lock-out question.
    property bool restoring: false
    property string lockoutNames: ""

    // The change was settled: `restored` the old rules, else finished.
    signal changeSettled(bool restored)

    title: i18nc("@title", "Unfinished Change")

    function show(type, text) {
        message.type = type;
        message.text = text;
        message.visible = true;
    }

    // What the helper's password prompt calls the change.
    function promptLabel(restore) {
        return restore ? i18nc("@label the name of a change in the password prompt", "the rules from before the unfinished change") : i18nc("@label the name of a change in the password prompt", "the rules of the unfinished change");
    }

    function ask(restore) {
        page.restoring = restore;
        page.lockoutNames = restore ? page.setup.restoreLockout : page.setup.finishLockout;
        if (page.lockoutNames.length > 0) {
            lockoutDialog.open();
        } else {
            page.setup.settle(restore, false, page.promptLabel(restore));
        }
    }

    function settled(result, detail, names) {
        switch (result) {
        case "done":
            message.visible = false;
            page.changeSettled(page.restoring);
            // read the policy again: the window moves on by itself
            page.setup.checkPending();
            page.connection.retry();
            break;
        case "lockout":
            page.lockoutNames = names;
            lockoutDialog.open();
            break;
        case "denied":
            page.show(Kirigami.MessageType.Error, i18nc("@info", "Nothing more was changed: the password prompt was refused or cancelled. The change is still unfinished."));
            page.setup.checkPending();
            break;
        case "notRunning":
            page.show(Kirigami.MessageType.Error, i18nc("@info", "The USBGuard service is not running."));
            break;
        default:
            page.show(Kirigami.MessageType.Error, i18nc("@info %1 is the system's error message", "The change is still unfinished: %1", detail));
        }
    }

    Connections {
        target: page.setup

        function onSettleDone(result, detail, names) {
            page.settled(result, detail, names);
        }
    }

    actions: [
        Kirigami.Action {
            text: i18nc("@action:button", "Retry")
            icon.name: "view-refresh"
            enabled: !page.setup.busy
            onTriggered: {
                page.setup.checkPending();
                page.connection.retry();
            }
        }
    ]

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.setup.busy
            type: Kirigami.MessageType.Information
            text: i18nc("@info", "Working… a password prompt may be waiting.")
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

        title: page.restoring ? i18nc("@title:window", "Restore the Old Rules?") : i18nc("@title:window", "Finish the Change?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        subtitle: i18nc("@info %1 is a list of device names, one per line", "No keyboard or mouse would work after the next restart. These would stop working:\n%1", page.lockoutNames)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Continue Anyway")
                icon.name: "dialog-warning"
                onTriggered: {
                    lockoutDialog.close();
                    page.setup.settle(page.restoring, true, page.promptLabel(page.restoring));
                }
            }
        ]
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            visible: page.unreadable.length > 0
            icon.name: "dialog-error"
            text: i18nc("@info", "The record of an unfinished change cannot be read")
            explanation: i18nc("@info %1 is the system's error message, naming the file", "USBGuard's rules were not touched. Move or delete the file this message names, then press Retry. %1", page.unreadable)
        }

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            visible: page.unreadable.length === 0
            icon.name: "dialog-warning"
            text: i18nc("@info", "An earlier change to the rules was not finished")
            explanation: {
                switch (page.setup.pending) {
                case "old":
                    return i18nc("@info", "The rules in USBGuard are still the ones from before the change. Choose what to do with the rest of it.");
                case "target":
                    return i18nc("@info", "The rules in USBGuard are the ones the change was going to make. Some devices may still be blocked. Choose what to do with the rest of it.");
                default:
                    return i18nc("@info", "Some of the change was written: the rules in USBGuard are a mix of before and after. Choose what to do with the rest of it.");
                }
            }
        }

        Kirigami.Card {
            Layout.fillWidth: true
            visible: page.unreadable.length === 0

            contentItem: ColumnLayout {
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Heading {
                    level: 3
                    text: i18nc("@title", "Put the Old Rules Back")
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: i18nc("@info %1 says how many rules come back, %2 how many password prompts it takes", "%1 %2", i18np("Go back to the %1 rule USBGuard had before the change.", "Go back to the %1 rules USBGuard had before the change.", page.setup.pendingOld), i18np("The password is asked for once.", "The password is asked for %1 times.", page.setup.restorePrompts))
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    visible: page.setup.restoreLockout.length > 0
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.neutralTextColor
                    text: i18nc("@info", "No keyboard or mouse would work after the next restart.")
                }

                QQC2.Button {
                    text: i18nc("@action:button", "Restore the Old Rules")
                    icon.name: "edit-undo"
                    enabled: !page.setup.busy
                    onClicked: page.ask(true)
                }
            }
        }

        Kirigami.Card {
            Layout.fillWidth: true
            visible: page.unreadable.length === 0

            contentItem: ColumnLayout {
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Heading {
                    level: 3
                    text: i18nc("@title", "Finish the Change")
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: i18nc("@info %1 says how many rules are written, %2 how many password prompts it takes", "%1 %2", i18np("Make the rules the %1 rule the change was going to write, and allow its devices.", "Make the rules the %1 rules the change was going to write, and allow its devices.", page.setup.pendingTarget), i18np("The password is asked for once.", "The password is asked for %1 times.", page.setup.finishPrompts))
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    visible: page.setup.finishLockout.length > 0
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.neutralTextColor
                    text: i18nc("@info", "No keyboard or mouse would work after the next restart.")
                }

                QQC2.Button {
                    text: i18nc("@action:button", "Finish the Change")
                    icon.name: "dialog-ok-apply"
                    enabled: !page.setup.busy
                    onClicked: page.ask(false)
                }
            }
        }
    }
}
