import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// An earlier change to the rules (writing a policy, restoring one) did not end: a record of it is kept so
// this can be settled. Ask which way to go: put the old rules back, or finish the change.
Kirigami.ScrollablePage {
    id: page

    required property PolicySetup setup

    // What is said when the record itself cannot be read; empty otherwise.
    property string unreadable: ""
    // The way the user chose, to say which once it is settled.
    property bool restoring: false

    // The change was settled: `restored` the old rules, else finished.
    signal changeSettled(bool restored)

    title: Words.guideUnfinishedTitle

    // When the way chosen would leave no keyboard or mouse the session holds it (settleDone with "lockout") and asks
    // (lockoutDialog); a confirm settles it as chosen.
    function ask(restore) {
        page.restoring = restore;
        page.setup.settle(restore);
    }

    function settled(result, text, tone) {
        switch (result) {
        case "done":
            // the session looks again and reads the policy again: the window moves on by itself
            message.visible = false;
            page.changeSettled(page.restoring);
            break;
        case "lockout":
            break;
        default:
            // a refused password prompt, a stopped service and any other failure, shown as the session says
            message.tell(tone, text);
        }
    }

    Connections {
        target: page.setup

        function onSettleDone(result, text, tone) {
            page.settled(result, text, tone);
        }
    }

    actions: [
        Kirigami.Action {
            text: Words.appRetry
            icon.name: "view-refresh"
            enabled: !page.setup.busy
            onTriggered: page.setup.retry()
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

    QuestionDialog {
        id: lockoutDialog

        asking: "settle"
        confirmIcon: "dialog-warning"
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
                    text: page.setup.restoreLockout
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
                    text: page.setup.finishLockout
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
