import QtQuick
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context, see Main.qml
// qmllint disable unqualified

// The daemon answers, but polkit refuses listRules, listDevices or getParameter to this session.
GuidePage {
    title: i18nc("@title", "Allow Reading USBGuard")
    heading: i18nc("@info", "The system does not let you see USBGuard's devices and rules")
    explanation: i18nc("@info", "USBGuard is running, but the system's authorization service (polkit) refuses this session to read its devices and rules. Some distributions ask an administrator for that, which cannot work in the background; a session that is not at the computer itself (for example over SSH) is refused too. This rule gives the reading back to a user who is logged in at the computer, and nothing more: every change still asks for your password. Run it in a terminal, then press Retry.")

    CommandBox {
        label: i18nc("@label", "Allow reading for the user at the computer")
        command: setup.command("allowReads")
    }
}
