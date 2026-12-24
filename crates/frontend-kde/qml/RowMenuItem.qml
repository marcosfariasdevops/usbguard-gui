import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

// An action in a row's menu. `hint` says beside it what it does, or why it cannot be chosen now.
QQC2.MenuItem {
    id: item

    property string hint

    QQC2.ToolTip.text: item.hint
    QQC2.ToolTip.visible: item.hovered && item.hint.length > 0
    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
}
