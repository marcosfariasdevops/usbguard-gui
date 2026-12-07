import QtQuick
import org.kde.kirigami as Kirigami

// An InlineMessage that shows plainText as plain text. Kirigami's message draws its text with Qt's auto text format and
// has no textFormat, so a device name that looks like a tag would turn into rich text. The text is escaped and wrapped
// in a tag, which makes it rich text that reads exactly as written. Use it for every message that holds a string a
// device (or a rule written from one) supplied.
Kirigami.InlineMessage {
    id: message

    property string plainText: ""

    // The kind of message each tone of the shared code is shown as.
    readonly property var tones: ({
            "information": Kirigami.MessageType.Information,
            "positive": Kirigami.MessageType.Positive,
            "warning": Kirigami.MessageType.Warning,
            "error": Kirigami.MessageType.Error
        })

    // Shows plain the way the shared code says with its tone; the page chooses neither.
    function tell(tone, plain) {
        message.type = message.tones[tone];
        message.plainText = plain;
        message.visible = true;
    }

    // plain text as rich text that reads the same: the three characters rich text reads, and the line breaks, are escaped
    function rich(plain) {
        return "<span>" + plain.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/\n/g, "<br>") + "</span>";
    }

    text: message.rich(message.plainText)

    Accessible.role: Accessible.AlertMessage
    Accessible.name: message.plainText
}
