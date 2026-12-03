import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import dev.marcosfarias.usbguardgui

// org.usbguard1 is activatable but has no owner. The app never asks the service to start (ADR 0004).
GuidePage {
    id: page

    title: Words.guideStartTitle
    iconName: "system-run"
    heading: Words.guideNotRunning
    explanation: Words.guideNotRunningText

    CommandBox {
        label: Words.guideCreateThenStart
        command: page.setup.command("setup")
    }

    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        text: Words.guideWhenDone
    }

    CommandBox {
        command: page.setup.command("diagnose")
    }
}
