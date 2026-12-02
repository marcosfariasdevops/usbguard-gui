import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

// why: i18n* come from the engine's root context, see Main.qml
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
            return i18nc("@info why a rule is broad", "Allows every device.");
        case "interfaceOnly":
            return i18nc("@info why a rule is broad", "Allows any device with this kind of interface, whoever made it.");
        case "noId":
            return i18nc("@info why a rule is broad", "Names neither a vendor nor a device, so it can fit many devices.");
        case "condition":
            return i18nc("@info why a rule is broad", "Depends on a condition that the preset does not show.");
        case "unappliable":
            return i18nc("@info why a rule is broad", "USBGuard cannot apply a match or device rule.");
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
            text: i18ncp("@title", "%1 broad rule", "%1 broad rules", root.entries.length)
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
                text: i18nc("@info a broad rule the policy has already", "Already in the policy.")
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
        text: i18ncp("@info %1 is a number of rules not listed", "and %1 more broad rule", "and %1 more broad rules", root.entries.length - root.shown.length)
    }
}
