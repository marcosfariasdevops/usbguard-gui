import QtQuick
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// org.usbguard1 is neither on the bus nor activatable: USBGuard or its D-Bus service is not installed.
GuidePage {
    title: i18nc("@title", "Install USBGuard")
    iconName: "system-software-install"
    heading: i18nc("@info", "USBGuard is not installed")
    explanation: i18nc("@info", "This app needs the USBGuard service and its D-Bus service (usbguard-dbus), version 1.1.2 or newer. Install them with your distribution's package manager, in a terminal on this computer, then press Retry. On Fedora and Arch Linux installing starts nothing, and this app helps you set up the policy before USBGuard is started. On Debian and Ubuntu installing writes a policy from the devices connected at that moment and starts USBGuard right away.")

    CommandBox {
        label: i18nc("@label distribution", "Fedora")
        command: setup.command("install-fedora")
    }

    CommandBox {
        label: i18nc("@label distribution", "Debian and Ubuntu")
        command: setup.command("install-debian")
    }

    CommandBox {
        label: i18nc("@label distribution", "Arch Linux")
        command: setup.command("install-arch")
    }
}
