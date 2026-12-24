import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// The button at the end of a row that opens the menu of its other actions, so that a row shows two controls at most.
QQC2.ToolButton {
    id: button

    default property alias items: menu.contentData

    text: Words.presetsMoreActions
    icon.name: "overflow-menu"
    display: QQC2.AbstractButton.IconOnly
    down: menu.visible || pressed
    Accessible.role: Accessible.ButtonMenu

    QQC2.ToolTip.text: text
    QQC2.ToolTip.visible: hovered && !menu.visible
    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay

    onClicked: menu.popup(button, 0, button.height)

    QQC2.Menu {
        id: menu
    }
}
