import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// An earlier change to the rules (writing a policy, restoring one) did not end: a record of it is kept so
// this can be settled. Ask which way to go: put the old rules back, or finish the change.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection
    required property PolicySetup setup

    // What is said when the record itself cannot be read; empty otherwise.
    property string unreadable: ""
    // The way the user chose, to carry on after the lock-out question.
    property bool restoring: false
    property string lockoutNames: ""

    // The change was settled: `restored` the old rules, else finished.
    signal changeSettled(bool restored)

    title: Words.guideUnfinishedTitle

    function show(type, text) {
        message.type = type;
        message.plainText = text;
        message.visible = true;
    }

    // What the helper's password prompt calls the change.
    function promptLabel(restore) {
        return restore ? Words.guideRestoreChange : Words.guideFinishChange;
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

    function settled(result, text, names) {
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
            page.show(Kirigami.MessageType.Error, text);
            page.setup.checkPending();
            break;
        default:
            // notRunning and any other failure
            page.show(Kirigami.MessageType.Error, text);
        }
    }

    Connections {
        target: page.setup

        function onSettleDone(result, text, names) {
            page.settled(result, text, names);
        }
    }

    actions: [
        Kirigami.Action {
            text: Words.appRetry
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
            text: Words.guideWorking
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

        title: LockoutText.settleTitle(page.restoring)
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: LockoutText.settleText(page.lockoutNames)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.guideContinueAnyway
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
            text: Words.guideUnreadable
            explanation: page.unreadable
        }

        Kirigami.PlaceholderMessage {
            Layout.fillWidth: true
            visible: page.unreadable.length === 0
            icon.name: "dialog-warning"
            text: Words.guideNotFinished
            explanation: {
                switch (page.setup.pending) {
                case "old":
                    return Words.guideStillOld;
                case "target":
                    return Words.guideAtTarget;
                default:
                    return Words.guideMixed;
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
                    text: Words.guidePutBack
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: GuideText.restore(page.setup.pendingOld, page.setup.restorePrompts)
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    visible: page.setup.restoreLockout.length > 0
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.neutralTextColor
                    text: LockoutText.nextRestart()
                }

                QQC2.Button {
                    text: Words.guideRestoreButton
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
                    text: Words.guideFinish
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: GuideText.finish(page.setup.pendingTarget, page.setup.finishPrompts)
                }

                QQC2.Label {
                    Layout.fillWidth: true
                    visible: page.setup.finishLockout.length > 0
                    wrapMode: Text.Wrap
                    color: Kirigami.Theme.neutralTextColor
                    text: LockoutText.nextRestart()
                }

                QQC2.Button {
                    text: Words.guideFinishButton
                    icon.name: "dialog-ok-apply"
                    enabled: !page.setup.busy
                    onClicked: page.ask(false)
                }
            }
        }
    }
}
