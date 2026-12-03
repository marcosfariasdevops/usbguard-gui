import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// The app's own options. Each switch is saved as it changes; a settings or state file this version
// cannot use is named and left alone.
Kirigami.ScrollablePage {
    id: page

    required property AppSettings settings
    required property DaemonConnection connection
    // The input devices Locked would block as they are next plugged in, one per line; empty when
    // another keyboard or mouse would keep working.
    property string lockOutNames: ""

    title: Words.portsSettingsSettings

    header: ColumnLayout {
        spacing: 0

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.settings.problem.length > 0
            position: Kirigami.InlineMessage.Position.Header
            type: Kirigami.MessageType.Warning
            text: page.settings.problemText
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }
    }

    Kirigami.FormLayout {
        QQC2.CheckBox {
            Kirigami.FormData.label: Words.portsSettingsStartup
            text: Words.portsSettingsStartWithSession
            checked: page.settings.autostart
            onToggled: page.settings.change("autostart", checked)
        }

        QQC2.CheckBox {
            text: Words.portsSettingsStartMinimized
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
            text: Words.portsSettingsTrayNote
        }

        Kirigami.Separator {
            Kirigami.FormData.isSection: true
            visible: page.connection.helper
        }

        // Offered only with the helper: the switch happens behind the lock screen, where nobody can
        // answer a password prompt.
        QQC2.CheckBox {
            Kirigami.FormData.label: Words.portsSettingsScreenLock
            visible: page.connection.helper
            // turning it off stays possible, as the way out of a lock kept after its source went
            enabled: (page.settings.screenLockAvailable && page.settings.helperKeepsState) || page.settings.lockOnScreenLock
            text: Words.portsSettingsLockedWhileLocked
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
            text: !page.settings.screenLockAvailable ? Words.portsSettingsLockUnavailable : !page.settings.helperKeepsState ? Words.portsSettingsLockHelperOld : Words.portsSettingsLockNote
        }

        PlainMessage {
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            Layout.fillWidth: true
            visible: page.connection.helper && page.settings.lockOnScreenLock && page.lockOutNames.length > 0
            type: Kirigami.MessageType.Warning
            plainText: PortsSettingsText.lockOut(page.lockOutNames)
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
