import QtQuick
import dev.marcosfarias.usbguardgui

// The daemon answers, but polkit refuses listRules, listDevices or getParameter to this session.
GuidePage {
    id: page

    title: Words.guideAllowReadingTitle
    heading: Words.guideReadsDenied
    explanation: Words.guideReadsDeniedText

    CommandBox {
        label: Words.guideAllowReading
        command: page.setup.command("allowReads")
    }
}
