import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// A command for the user to copy and run in a terminal: read-only, selectable text and a Copy button.
// The app never runs it (ADR 0004).
ColumnLayout {
    id: box

    // What the command is for, one short line.
    property string label: ""
    property string command: ""

    Layout.fillWidth: true
    spacing: Kirigami.Units.smallSpacing

    QQC2.Label {
        Layout.fillWidth: true
        visible: box.label.length > 0
        text: box.label
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.bold: true
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing

        QQC2.TextArea {
            id: area

            Layout.fillWidth: true
            Layout.alignment: Qt.AlignTop
            readOnly: true
            selectByMouse: true
            textFormat: TextEdit.PlainText
            wrapMode: TextEdit.WrapAnywhere
            font: Kirigami.Theme.fixedWidthFont
            text: box.command

            Accessible.role: Accessible.EditableText
            Accessible.name: box.label.length > 0 ? AppText.command(box.label) : Words.appCommand
            Accessible.description: box.command
        }

        QQC2.Button {
            Layout.alignment: Qt.AlignTop
            text: copiedTimer.running ? Words.appCopied : Words.appCopy
            icon.name: "edit-copy"
            onClicked: {
                area.selectAll();
                area.copy();
                area.deselect();
                copiedTimer.restart();
            }
            Accessible.name: Words.appCopyCommand
        }
    }

    Timer {
        id: copiedTimer

        interval: Kirigami.Units.humanMoment
    }
}
