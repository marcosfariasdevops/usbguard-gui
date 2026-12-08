import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
// qmllint disable unqualified

// The broad rules among some rules (#72), shown apart from the rest: a warning icon and heading, then each rule with why it
// is broad. The warning is the icon and the words, never the colour alone. `lines` is the object the bridges give
// (`broad_lines` in variant.rs), finished by the shared code: the block shows when `lines.shown`.
ColumnLayout {
    id: root

    property var lines: ({
            "shown": false,
            "rules": []
        })

    visible: root.lines.shown === true
    spacing: Kirigami.Units.smallSpacing

    RowLayout {
        Layout.fillWidth: true
        spacing: Kirigami.Units.smallSpacing

        Kirigami.Icon {
            Accessible.ignored: true
            source: "dialog-warning"
            Layout.preferredWidth: Kirigami.Units.iconSizes.smallMedium
            Layout.preferredHeight: Kirigami.Units.iconSizes.smallMedium
        }

        Kirigami.Heading {
            Layout.fillWidth: true
            level: 4
            wrapMode: Text.Wrap
            text: root.lines.heading ?? ""
        }
    }

    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.Wrap
        text: root.lines.intro ?? ""
    }

    Repeater {
        model: root.lines.rules

        delegate: ColumnLayout {
            id: entry

            required property var modelData

            Layout.fillWidth: true
            spacing: 0

            QQC2.Label {
                Layout.fillWidth: true
                text: entry.modelData.rule
                textFormat: Text.PlainText
                wrapMode: Text.WrapAnywhere
                font: Kirigami.Theme.fixedWidthFont
            }

            QQC2.Label {
                Layout.fillWidth: true
                visible: entry.modelData.inPolicy.shown
                wrapMode: Text.Wrap
                text: entry.modelData.inPolicy.text
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: entry.modelData.why
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Kirigami.Theme.neutralTextColor
            }
        }
    }

    QQC2.Label {
        Layout.fillWidth: true
        visible: root.lines.more?.shown === true
        wrapMode: Text.Wrap
        text: root.lines.more?.text ?? ""
    }
}
