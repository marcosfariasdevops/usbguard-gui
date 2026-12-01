import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// org.usbguard1 is activatable but has no owner. The app never asks the service to start (ADR 0004).
GuidePage {
    title: i18nc("@title", "Start USBGuard")
    iconName: "system-run"
    heading: i18nc("@info", "USBGuard is not running")
    explanation: i18nc("@info", "USBGuard blocks every USB device that no rule allows, the keyboard you are typing on included, so it must not be started before it has rules. This command makes the rules from the devices that are connected now, only if /etc/usbguard/rules.conf has none (rules already there are left alone), and then enables and starts USBGuard. Run it in a terminal; it asks for your password. It allows every device that is connected now, so unplug any you do not trust first. This app cannot make the rules itself, because listing devices needs USBGuard to be running.")

    CommandBox {
        label: i18nc("@label", "Create the rules, then start USBGuard")
        command: setup.command("setup")
    }

    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        text: i18nc("@info", "When it is done, press Retry. If USBGuard does not start, these commands show why:")
    }

    CommandBox {
        command: setup.command("diagnose")
    }
}
