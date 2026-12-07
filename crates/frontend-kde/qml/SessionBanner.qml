import QtQuick
import org.kde.kirigami as Kirigami

// A banner over every page, as the session says it: whether it shows, its text and how grave it is. What its action
// does is the banner's that uses this.
Kirigami.InlineMessage {
    id: banner

    // {shown, text, tone, action}; tone is "information", "positive", "warning" or "error".
    required property var shown

    readonly property var tones: ({
            "information": Kirigami.MessageType.Information,
            "positive": Kirigami.MessageType.Positive,
            "warning": Kirigami.MessageType.Warning,
            "error": Kirigami.MessageType.Error
        })

    visible: shown.shown
    position: Kirigami.InlineMessage.Position.Header
    type: tones[shown.tone]
    text: shown.text

    Accessible.role: Accessible.AlertMessage
    Accessible.name: text
}
