import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// The app's own options. Each switch is saved as it changes; a settings or state file this version
// cannot use is named and left alone.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection

    required property AppSettings settings

    title: Words.portsSettingsSettings

    actions: [
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    header: ColumnLayout {
        spacing: 0

        StateBanners {
            Layout.fillWidth: true
            connection: page.connection
            host: page
        }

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
        QQC2.Switch {
            Kirigami.FormData.label: Words.portsSettingsStartup
            text: Words.portsSettingsStartWithSession
            checked: page.settings.autostart
            onToggled: page.settings.change("autostart", checked)
        }

        QQC2.Switch {
            text: Words.portsSettingsStartMinimized
            Accessible.description: trayNote.text
            enabled: page.settings.startMinimizedUsable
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
            visible: page.settings.lockOffered
        }

        // Offered only where the session says (with the Helper: the switch happens behind the lock screen, where
        // nobody can answer a password prompt).
        QQC2.Switch {
            Kirigami.FormData.label: Words.portsSettingsScreenLock
            visible: page.settings.lockOffered
            // the session says when: where it can work, and to turn it off
            enabled: page.settings.lockUsable
            text: Words.portsSettingsLockedWhileLocked
            Accessible.description: lockNote.text
            checked: page.settings.lockOnScreenLock
            onToggled: page.settings.change("lockOnScreenLock", checked)
        }

        QQC2.Label {
            id: lockNote

            Accessible.ignored: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            visible: page.settings.lockOffered
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            text: page.settings.lockNote
        }

        PlainMessage {
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            Layout.fillWidth: true
            visible: page.settings.lockOutWarning.length > 0
            type: Kirigami.MessageType.Warning
            plainText: page.settings.lockOutWarning
        }
    }

    // the session looks again at what its options need each time the page opens
    Component.onCompleted: page.settings.opened()
}
