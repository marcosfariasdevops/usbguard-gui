import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// A question the session asks before a change (SessionQuestion of the kind `asking`): its title, its text and the
// word of its button are core's, finished. The session holds the change; the dialog only answers it, confirm with
// the button and cancel with any other close, and closes without an answer when the session withdraws it. A page
// whose kind another page shares opens it only while `mine` is true.
PlainPromptDialog {
    id: dialog

    property alias asking: sessionQuestion.asking
    // Whether the question is this page's to show.
    property bool mine: true
    // The icon of the button that makes the change.
    property string confirmIcon: "dialog-ok"
    // The question was answered or withdrawn: a close then answers nothing.
    property bool settled: true

    readonly property SessionQuestion question: SessionQuestion {
        id: sessionQuestion

        onAsked: {
            if (!dialog.mine) {
                return;
            }
            sessionQuestion.claim();
            dialog.settled = false;
            if (!dialog.opened) {
                dialog.open();
            }
        }
        onWithdrawn: {
            dialog.settled = true;
            dialog.close();
        }
    }

    function answer(confirm) {
        if (dialog.settled) {
            return;
        }
        dialog.settled = true;
        dialog.close();
        sessionQuestion.answer(confirm);
    }

    title: sessionQuestion.title
    dialogType: sessionQuestion.risky ? KirigamiDialogs.PromptDialog.Warning : KirigamiDialogs.PromptDialog.None
    plainSubtitle: sessionQuestion.text
    standardButtons: KirigamiDialogs.PromptDialog.Cancel
    customFooterActions: [
        Kirigami.Action {
            text: sessionQuestion.confirm
            icon.name: dialog.confirmIcon
            onTriggered: dialog.answer(true)
        }
    ]
    onClosed: dialog.answer(false)
    Component.onDestruction: dialog.answer(false)
}
