import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
// qmllint disable unqualified

// The broad rules among some rules (#72), shown apart from the rest: a warning icon and heading, then each rule with why it
// is broad. The warning is the icon and the words, never the colour alone. `rules` is the JSON the bridges give,
// [{rule, kinds}]; the block is hidden when it is empty. `limit` > 0 shows only that many rules and counts the rest.
ColumnLayout {
    id: root

    property string rules: "[]"
    // A sentence under the heading that says what to do about them.
    property string intro: ""
    property int limit: 0

    readonly property var entries: {
        try {
            return JSON.parse(root.rules);
        } catch (e) {
            return [];
        }
    }
    readonly property var shown: root.limit > 0 ? root.entries.slice(0, root.limit) : root.entries

    // The reason a rule is broad, from the key core gives it.
    function reason(kind) {
        switch (kind) {
        case "bare":
            return Words.appBroadBare;
        case "interfaceOnly":
            return Words.appBroadInterfaceOnly;
        case "noId":
            return Words.appBroadNoId;
        case "condition":
            return Words.appBroadCondition;
        case "unappliable":
            return Words.appBroadUnappliable;
        default:
            return "";
        }
    }

    // The reasons of one rule, as sentences in one text.
    function reasons(kinds) {
        return kinds.map(kind => root.reason(kind)).join(" ");
    }

    visible: root.entries.length > 0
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
            text: AppText.broadRules(root.entries.length)
        }
    }

    QQC2.Label {
        Layout.fillWidth: true
        visible: root.intro.length > 0
        wrapMode: Text.Wrap
        text: root.intro
    }

    Repeater {
        model: root.shown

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
                visible: entry.modelData.live === true
                wrapMode: Text.Wrap
                text: Words.appBroadInPolicy
            }

            QQC2.Label {
                Layout.fillWidth: true
                text: root.reasons(entry.modelData.kinds)
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                color: Kirigami.Theme.neutralTextColor
            }
        }
    }

    QQC2.Label {
        Layout.fillWidth: true
        visible: root.entries.length > root.shown.length
        wrapMode: Text.Wrap
        text: AppText.broadRulesMore(root.entries.length - root.shown.length)
    }
}
