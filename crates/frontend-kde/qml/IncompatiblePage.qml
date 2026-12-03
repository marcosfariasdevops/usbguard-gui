import QtQuick
import dev.marcosfarias.usbguardgui

// The service answers but is not USBGuard 1.1.2 or newer.
GuidePage {
    id: page

    title: Words.guideUpdateTitle
    heading: Words.guideIncompatible
    explanation: Words.guideIncompatibleText

    CommandBox {
        label: Words.guideShowVersion
        command: page.setup.command("version")
    }
}
