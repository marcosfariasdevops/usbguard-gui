import QtQuick
import org.kde.kirigami as Kirigami

// A banner over every page, as the session says it: whether it shows, its text and how grave it is. What its action
// does is the banner's that uses this.
PlainMessage {
    id: banner

    // {shown, text, tone, action}; tone is one of PlainMessage's tones.
    required property var shown

    visible: shown.shown
    position: Kirigami.InlineMessage.Position.Header
    type: tones[shown.tone]
    plainText: shown.text
}
