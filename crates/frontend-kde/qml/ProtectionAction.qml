import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: applicationWindow() is Kirigami's, which qmllint cannot resolve
// qmllint disable unqualified

// The protection state at the end of a page's toolbar: a button that names it, whose menu changes it (ADR 0038). What it
// is called, what it means and what can be chosen are the session's.
Kirigami.Action {
    id: state

    required property DaemonConnection connection
    required property Kirigami.Page host

    readonly property var icons: ({
            "protected": "security-high",
            "locked": "object-locked",
            "paused": "security-low",
            "custom": "security-medium",
            "failed": "dialog-error",
            "notConnected": "network-disconnect"
        })

    // {protected, locked, paused}, each {enabled, checked, hint}
    readonly property var choices: state.connection.protectionChoices

    // A click checks the item by itself; the state is the session's, so each item goes back to what it says.
    function follow() {
        toProtected.checked = Qt.binding(() => state.choices.protected.checked);
        toLocked.checked = Qt.binding(() => state.choices.locked.checked);
        toPaused.checked = Qt.binding(() => state.choices.paused.checked);
    }

    // with an editor beside the list there are two toolbars: the button is on the last
    visible: applicationWindow().pageStack.lastItem === state.host
    text: state.connection.protectionName
    tooltip: state.connection.protectionHint
    icon.name: state.icons[state.connection.protectionIcon]
    displayHint: Kirigami.DisplayHint.KeepVisible

    Kirigami.Action {
        id: toProtected

        text: Words.appProtected
        icon.name: "security-high"
        checkable: true
        autoExclusive: true
        checked: state.choices.protected.checked
        enabled: state.choices.protected.enabled
        tooltip: state.choices.protected.hint
        onTriggered: {
            state.follow();
            state.connection.protect("protected", false);
        }
    }

    Kirigami.Action {
        id: toLocked

        text: Words.appLocked
        icon.name: "object-locked"
        checkable: true
        autoExclusive: true
        checked: state.choices.locked.checked
        enabled: state.choices.locked.enabled
        onTriggered: {
            state.follow();
            state.connection.protect("locked", false);
        }
    }

    Kirigami.Action {
        id: toPaused

        text: Words.appPaused
        icon.name: "security-low"
        checkable: true
        autoExclusive: true
        checked: state.choices.paused.checked
        enabled: state.choices.paused.enabled
        onTriggered: {
            state.follow();
            applicationWindow().askPause();
        }
    }
}
