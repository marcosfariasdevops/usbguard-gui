import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The app's own options. Each switch is saved as it changes; a settings or state file this version
// cannot use is named and left alone.
Kirigami.ScrollablePage {
    id: page

    required property AppSettings settings
    required property DaemonConnection connection
    // The input devices Locked would block as they are next plugged in, one per line; empty when
    // another keyboard or mouse would keep working.
    property string lockOutNames: ""

    title: i18nc("@title", "Settings")

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.settings.problem.length > 0
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Warning
            text: {
                switch (page.settings.problem) {
                case "newer":
                    return i18nc("@info %1 is a file path", "The settings in %1 were saved by a newer version of the app. They are left as they are; changes made here last until the app quits.", page.settings.path);
                case "unwritable":
                    return i18nc("@info %1 is the system's error message", "The settings cannot be saved: %1. Changes made here last until the app quits.", page.settings.problemDetail);
                default:
                    return i18nc("@info %1 is a file path, %2 the system's error message", "The settings in %1 cannot be read (%2). The file is left as it is and the defaults are used; changes made here last until the app quits. Fix or remove the file to save settings again.", page.settings.path, page.settings.problemDetail);
                }
            }
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        // The state file keeps when Paused ends; without it Paused is not offered (ADR 0010).
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.connection.stateProblem.length > 0
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Warning
            text: {
                switch (page.connection.stateProblem) {
                case "newer":
                    return i18nc("@info %1 is a file path", "The state in %1 was saved by a newer version of the app. It is left as it is, and Paused is not offered: the app could not keep a record of when Paused ends.", page.connection.statePath);
                case "unwritable":
                    return i18nc("@info %1 is the system's error message", "The app's state cannot be saved: %1. Paused is not offered: the app could not keep a record of when Paused ends.", page.connection.stateProblemDetail);
                default:
                    return i18nc("@info %1 is a file path, %2 the system's error message", "The state in %1 cannot be read (%2). The file is left as it is, and Paused is not offered: the app could not keep a record of when Paused ends. Fix or remove the file, then start the app again.", page.connection.statePath, page.connection.stateProblemDetail);
                }
            }
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }

    Kirigami.FormLayout {
        QQC2.CheckBox {
            Kirigami.FormData.label: i18nc("@title:group", "Startup:")
            text: i18nc("@option:check", "Start with the session")
            checked: page.settings.autostart
            onToggled: page.settings.change("autostart", checked)
        }

        QQC2.CheckBox {
            text: i18nc("@option:check", "Start minimized to the tray")
            Accessible.description: trayNote.text
            enabled: page.settings.autostart
            checked: page.settings.startMinimized
            onToggled: page.settings.change("startMinimized", checked)
        }

        QQC2.Label {
            id: trayNote

            Accessible.ignored: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            text: i18nc("@info", "The tray icon and the notifications about blocked devices only work while the app runs. Opening the app from the menu always shows the window.")
        }

        Kirigami.Separator {
            Kirigami.FormData.isSection: true
            visible: page.connection.helper
        }

        // Offered only with the helper: the switch happens behind the lock screen, where nobody can
        // answer a password prompt.
        QQC2.CheckBox {
            Kirigami.FormData.label: i18nc("@title:group", "Screen lock:")
            visible: page.connection.helper
            text: i18nc("@option:check", "Locked while the screen is locked")
            Accessible.description: lockNote.text
            checked: page.settings.lockOnScreenLock
            onToggled: {
                page.settings.change("lockOnScreenLock", checked);
                page.lockOutNames = "";
                if (checked) {
                    page.connection.checkLockOut();
                }
            }
        }

        QQC2.Label {
            id: lockNote

            Accessible.ignored: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            visible: page.connection.helper
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            text: i18nc("@info", "Every USB device plugged in while the screen is locked is blocked, and Paused ends. When you unlock, protection goes back to Protected and the devices blocked meanwhile are listed. A state you chose yourself is left as it is.")
        }

        PlainMessage {
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            Layout.fillWidth: true
            visible: page.connection.helper && page.settings.lockOnScreenLock && page.lockOutNames.length > 0
            type: Kirigami.MessageType.Warning
            plainText: i18nc("@info %1 is a list of device names, one per line", "These are the only keyboard or mouse that work:\n%1\nIf one reconnects while the screen is locked, as some do after suspend, it is blocked at the lock screen and you cannot type your password to unlock.", page.lockOutNames)
        }
    }

    Connections {
        target: page.connection

        function onLockOutChecked(names) {
            page.lockOutNames = names;
        }
    }

    Component.onCompleted: {
        if (page.settings.lockOnScreenLock) {
            page.connection.checkLockOut();
        }
    }
}
