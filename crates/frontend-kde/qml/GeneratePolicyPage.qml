pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// USBGuard runs and has no rules, so it blocks every device. Choose the devices to allow: the rules are shown,
// and written over D-Bus after a confirmation. A device that is not ticked gets no rule and stays blocked.
// Device strings are shown as plain text only, and core has already cleaned them.
Kirigami.ScrollablePage {
    id: page

    required property DaemonConnection connection

    required property PolicySetup setup

    // The user chose to carry on without making a policy.
    signal skipped

    title: Words.guideSetUpTitle

    actions: [
        Kirigami.Action {
            text: Words.guideApplyRules
            icon.name: "dialog-ok-apply"
            enabled: page.setup.canApply
            onTriggered: confirm.open()
        },
        Kirigami.Action {
            text: Words.guideNotNow
            icon.name: "dialog-cancel"
            enabled: page.setup.canSkip
            onTriggered: page.skipped()
        },
        ProtectionAction {
            connection: page.connection
            host: page
        }
    ]

    // What the session tells of an answer, if anything; what follows the answer is the session's.
    function told(text, tone) {
        if (text.length > 0) {
            message.tell(tone, text);
        }
    }

    Connections {
        target: page.setup

        function onLoadDone(result, text, tone) {
            if (result === "ok") {
                message.visible = false;
            }
            page.told(text, tone);
        }

        function onReviewDone(result, text, tone) {
            page.told(text, tone);
        }

        function onGenerateDone(result, text, tone, unfinished, prompts) {
            page.told(text, tone);
        }
    }

    header: ColumnLayout {
        spacing: 0

        StateBanners {
            Layout.fillWidth: true
            connection: page.connection
            host: page
        }

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.setup.applying
            type: Kirigami.MessageType.Information
            text: Words.guideWaitingForPrompt
            Accessible.role: Accessible.AlertMessage
            Accessible.name: text
        }

        PlainMessage {
            id: message

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
        }

        PlainMessage {
            Layout.fillWidth: true
            visible: page.setup.lockoutWarning.length > 0
            type: Kirigami.MessageType.Warning
            plainText: page.setup.lockoutWarning
        }
    }

    KirigamiDialogs.PromptDialog {
        id: confirm

        maximumWidth: Kirigami.Units.gridUnit * 25
        title: Words.guideWriteTitle
        subtitle: GuideText.writeConfirm(page.setup.ruleCount, page.setup.prompts)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.guideWriteRules
                icon.name: "dialog-ok-apply"
                onTriggered: {
                    confirm.close();
                    page.setup.generate();
                }
            }
        ]
    }

    ListView {
        id: list

        model: page.setup
        spacing: Kirigami.Units.smallSpacing
        reuseItems: false

        header: ColumnLayout {
            width: list.width
            spacing: Kirigami.Units.largeSpacing

            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                Layout.topMargin: Kirigami.Units.largeSpacing
                wrapMode: Text.Wrap
                text: Words.guideGenerateIntro
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                wrapMode: Text.Wrap
                text: Words.guideGenerateUnticked
            }
        }

        delegate: QQC2.ItemDelegate {
            id: row

            required property int index
            required property int handle
            // what heads the row: the device's name or ID, or the words for a device without one
            required property string title
            // the vendor and product from the USB ID database, the ones that are known
            required property string maker
            // the maker with the USB ID, or the ID alone
            required property string makerLine
            required property string details
            required property string kindIcon
            required property string port
            required property string callOut
            required property bool callOutWarns
            required property bool tickable
            required property bool chosen
            required property string rule
            // the row's name for a screen reader, as core builds it
            required property string accessibleName

            width: ListView.view.width
            hoverEnabled: false
            enabled: row.tickable
            onClicked: page.setup.setChecked(row.index, !row.chosen)

            Accessible.role: Accessible.CheckBox
            Accessible.checkable: true
            Accessible.checked: row.chosen
            Accessible.name: accessibleName
            Accessible.description: maker

            contentItem: RowLayout {
                spacing: Kirigami.Units.largeSpacing

                QQC2.CheckBox {
                    checked: row.chosen
                    enabled: row.enabled
                    focusPolicy: Qt.NoFocus
                    Accessible.ignored: true
                    onToggled: page.setup.setChecked(row.index, checked)
                }

                Kirigami.Icon {
                    Accessible.ignored: true
                    source: row.kindIcon
                    Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                    Layout.alignment: Qt.AlignTop
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    Kirigami.Heading {
                        Layout.fillWidth: true
                        level: 4
                        text: row.title
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: text.length > 0
                        text: row.makerLine
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: row.details
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        color: Kirigami.Theme.disabledTextColor
                    }

                    RowLayout {
                        visible: row.callOut.length > 0
                        spacing: Kirigami.Units.smallSpacing

                        Kirigami.Icon {
                            Accessible.ignored: true
                            source: row.callOutWarns ? "dialog-warning" : "dialog-information"
                            Layout.preferredWidth: Kirigami.Units.iconSizes.small
                            Layout.preferredHeight: Kirigami.Units.iconSizes.small
                        }

                        QQC2.Label {
                            Layout.fillWidth: true
                            text: row.callOut
                            wrapMode: Text.Wrap
                            color: row.callOutWarns ? Kirigami.Theme.neutralTextColor : Kirigami.Theme.textColor
                        }
                    }
                }
            }
        }

        footer: ColumnLayout {
            width: list.width
            spacing: Kirigami.Units.smallSpacing

            Kirigami.Heading {
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                Layout.topMargin: Kirigami.Units.largeSpacing
                level: 3
                text: Words.guideRulesToWrite
            }

            QQC2.TextArea {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                readOnly: true
                selectByMouse: true
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.WrapAnywhere
                font: Kirigami.Theme.fixedWidthFont
                text: page.setup.rules
                Accessible.role: Accessible.EditableText
                Accessible.name: Words.guideRulesToWriteText
            }

            QQC2.Label {
                Layout.fillWidth: true
                Layout.leftMargin: Kirigami.Units.largeSpacing
                Layout.rightMargin: Kirigami.Units.largeSpacing
                wrapMode: Text.Wrap
                text: GuideText.rulesToWrite(page.setup.ruleCount, page.setup.prompts)
            }
        }
    }
}
