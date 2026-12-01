import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The app's own options. Each switch is saved as it changes; a settings file this version cannot
// use is named and left alone.
Kirigami.ScrollablePage {
    id: page

    required property AppSettings settings

    title: i18nc("@title", "Settings")

    header: Kirigami.InlineMessage {
        width: parent ? parent.width : implicitWidth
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

    Kirigami.FormLayout {
        QQC2.Switch {
            Kirigami.FormData.label: i18nc("@title:group", "Startup:")
            text: i18nc("@option:check", "Start with the session")
            checked: page.settings.autostart
            onToggled: page.settings.change("autostart", checked)
        }

        QQC2.Switch {
            text: i18nc("@option:check", "Start minimized to the tray")
            enabled: page.settings.autostart
            checked: page.settings.startMinimized
            onToggled: page.settings.change("startMinimized", checked)
        }

        QQC2.Label {
            Layout.maximumWidth: Kirigami.Units.gridUnit * 24
            wrapMode: Text.Wrap
            font: Kirigami.Theme.smallFont
            text: i18nc("@info", "The tray icon and the notifications about blocked devices only work while the app runs. Opening the app from the menu always shows the window.")
        }
    }
}
