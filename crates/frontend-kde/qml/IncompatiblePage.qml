import QtQuick
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The service answers but is not USBGuard 1.1.2 or newer.
GuidePage {
    id: page

    title: i18nc("@title", "Update USBGuard")
    heading: i18nc("@info", "This version of USBGuard is not supported")
    explanation: connection.detail.length > 0 ? i18nc("@info %1 is what is missing, in English", "This app needs USBGuard 1.1.2 or newer. The service answers, but %1. Update USBGuard with your distribution's package manager, then press Retry.", connection.detail) : i18nc("@info", "This app needs USBGuard 1.1.2 or newer. Update USBGuard with your distribution's package manager, then press Retry.")

    CommandBox {
        label: i18nc("@label", "Show the installed version")
        command: setup.command("version")
    }
}
