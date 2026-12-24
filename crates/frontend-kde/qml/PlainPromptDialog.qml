import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs

// A PromptDialog that shows plainSubtitle as plain text, as PlainMessage does for a message: the subtitle is drawn
// with Qt's auto text format, so a device name that looks like a tag would turn into rich text. Use it for every
// dialog whose text holds a string a device supplied.
KirigamiDialogs.PromptDialog {
    id: dialog

    property string plainSubtitle: ""

    // plain text as rich text that reads the same: the three characters rich text reads, and the line breaks, are escaped
    function rich(plain) {
        return "<span>" + plain.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/\n/g, "<br>") + "</span>";
    }

    // a dialog is as wide as its longest line until this, which keeps a line of text readable
    maximumWidth: Kirigami.Units.gridUnit * 25
    subtitle: dialog.rich(dialog.plainSubtitle)
}
