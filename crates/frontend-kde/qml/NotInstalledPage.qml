import QtQuick
import dev.marcosfarias.usbguardgui

// org.usbguard1 is neither on the bus nor activatable: USBGuard or its D-Bus service is not installed.
GuidePage {
    id: page

    title: Words.guideInstallTitle
    iconName: "system-software-install"
    heading: Words.guideNotInstalled
    explanation: Words.guideNotInstalledText

    CommandBox {
        label: Words.guideFedora
        command: page.setup.command("install-fedora")
    }

    CommandBox {
        label: Words.guideDebianUbuntu
        command: page.setup.command("install-debian")
    }

    CommandBox {
        label: Words.guideArch
        command: page.setup.command("install-arch")
    }
}
