import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: the delegates and Components read ids of the outer component, which qmllint calls unqualified without
// pragma ComponentBehavior: Bound
// qmllint disable unqualified

Kirigami.ApplicationWindow {
    id: root

    // The page the drawer shows as current: "devices", "rules", "presets", "ports", "settings" or "about".
    property string current: "devices"

    title: Words.appTitle
    // shown when the session says so: at once, unless it started with the user's session to sit in the tray
    visible: false
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    // The page of the drawer that is current, as a component.
    property Component shown: devicesPage

    // We create PageRow items with a visual parent and own their lifetime until removed.
    property var ownedPages: []
    property bool navigationReady: false

    // True once the session said to quit, so closing the window then ends the app.
    property bool quitting: false

    // What the Quit dialog says beside the question, in the session's words.
    property string quitText: ""

    // Shows the window and brings it to the front.
    function raiseWindow() {
        root.show_();
        root.raise();
        root.requestActivate();
    }

    function show_() {
        if (root.visibility === Window.Hidden || root.visibility === Window.Minimized) {
            root.showNormal();
        }
    }

    // The session answers with the question (onConfirmQuit).
    function askQuit() {
        appDesktop.askQuit();
    }

    // A device the session shows on the Devices page: from a notification, the status icon's menu or
    // another page. "look" only shows it; "nothing" shows the change the session makes now;
    // "allowAlways" asks Allow always's question. Whether the window comes to the front for it is the
    // session's (raise).
    function showDevice(handle, ask, raise) {
        root.show("devices", devicesPage);
        if (raise) {
            root.raiseWindow();
        }
        const page = pageStack.currentItem as DevicesPage;
        const device = appConnection.describe(handle);
        if (page === null || device.label === undefined || ask === "look") {
            return;
        }
        page.begin();
        if (ask === "allowAlways") {
            page.askAlways(handle);
        }
    }

    // the session says whether the app keeps running in the background (onHideWindow) or quits (onQuitNow)
    onClosing: close => {
        if (!root.quitting) {
            close.accepted = false;
            appDesktop.windowClosed();
        }
    }

    // The first-run page the state calls for, as the session says, or "" when the pages of the drawer
    // apply. Which of the drawer's pages it covers is the session's too (pageOver).
    readonly property string guide: appSetup.guide

    // What the guide page that explains a state of the connection says, as core gives it (PolicySetup.explained); set
    // before that page is put on the stack, and left as it is once another page shows.
    property var explained: null

    // Paused asks for how long first.
    function askPause() {
        pauseDialog.open();
    }

    function show(page, component) {
        if (root.current === page && pageStack.depth > 0) {
            return;
        }
        root.current = page;
        root.shown = component;
        root.place();
        // the session does what the section's page needs: the rules or the first run's devices listed again
        appSetup.sectionShown(page);
    }

    // Kirigami creates Components under a nonvisual QtObject before inserting them (KDE bug 501674).
    // Create the page in the window's scene ourselves and let PageRow move it into its column.
    function pushOwnedPage(component: Component): void {
        const item = component.createObject(root.pageStack) as Kirigami.Page;
        if (!item) {
            return;
        }
        root.ownedPages.push(item);
        root.pageStack.push(item);
    }

    Connections {
        target: root.pageStack

        function onPageRemoved(page) {
            const index = root.ownedPages.indexOf(page);
            if (index >= 0) {
                root.ownedPages.splice(index, 1);
                // The PageRow emits removal before its pop animation has finished. Wait
                // for its column to restore the visual parent before destroying our item.
                if (page.parent === root.pageStack) {
                    page.destroy();
                } else {
                    const dispose = () => {
                        if (page.parent === root.pageStack) {
                            page.parentChanged.disconnect(dispose);
                            page.destroy();
                        }
                    };
                    page.parentChanged.connect(dispose);
                }
            }
        }
    }

    // Puts the page the session says the state calls for over the current page of the drawer, or else that page, on
    // the stack.
    function place() {
        pageStack.clear();
        const pages = {
            "checking": checkingPage,
            "interrupted": interruptedPage,
            "generate": generatePage
        };
        const explained = appSetup.explained(root.current);
        if (explained) {
            root.explained = explained;
            root.pushOwnedPage(explainedPage);
            return;
        }
        const over = appSetup.pageOver(root.current);
        root.pushOwnedPage(over in pages ? pages[over] : root.shown);
    }

    onGuideChanged: {
        if (root.navigationReady) {
            root.place();
        }
    }

    DaemonConnection {
        id: appConnection
    }

    PolicySetup {
        id: appSetup
    }

    RulesModel {
        id: appRules
    }

    // The session keeps the presets, the active preset and the editor in step: a change one makes
    // reaches the others without a call from here.
    PresetLibrary {
        id: presetLibrary
    }

    PresetRules {
        id: appPresetRules
    }

    ActivePreset {
        id: activePreset
    }

    // USBGuard says nothing when its rules change: the session lists them on connecting, when the
    // window gets focus, when the Rules section is shown and every few minutes while connected.
    onActiveChanged: appConnection.windowActive(root.active)
    // the session tells a failed change in a notification of its own while the window is hidden
    onVisibleChanged: appDesktop.windowShown(root.visible)

    DesktopShell {
        id: appDesktop

        onShowWindow: root.raiseWindow()
        onHideWindow: root.hide()
        onRaiseRequested: root.raiseWindow()
        onShowDevice: (handle, ask, raise) => root.showDevice(handle, ask, raise)
        onSay: text => root.showPassiveNotification(text)
        onConfirmQuit: text => {
            root.quitText = text;
            root.raiseWindow();
            quitDialog.open();
        }
        // Paused goes on: the helper ends it at its deadline (ADR 0025)
        onQuitNow: code => {
            root.quitting = true;
            Qt.exit(code);
        }
    }

    ActivityLog {
        id: appActivity
    }

    AppSettings {
        id: appSettings
    }

    // an edit's or a port template's question whose page has left, or that no editor page sent, is answered
    // cancelled, so the presets and the ports are not left waiting for it
    SessionQuestion {
        asking: "edit"
        fallback: true
    }

    SessionQuestion {
        asking: "template"
        fallback: true
    }

    Connections {
        target: appConnection

        // why nothing changed, and whether it stays or is said in passing, are core's; a Locked that would leave no
        // keyboard or mouse is asked about (lockedDialog)
        function onProtectFinished(result, text, tone, stays) {
            windowMessage.visible = false;
            if (text.length > 0) {
                if (stays)
                    windowMessage.tell(tone, text);
                else
                    root.showPassiveNotification(text);
            }
        }
    }

    // the session shows the window first: these questions may come from the tray or a notification with the window
    // hidden
    QuestionDialog {
        id: lockedDialog

        asking: "lock"
        confirmIcon: "object-locked"
    }

    // a Block from the Devices page, a notification or the status icon's menu; the session says so when it is cancelled
    QuestionDialog {
        id: blockDialog

        asking: "block"
        confirmIcon: "dialog-cancel"
    }

    KirigamiDialogs.PromptDialog {
        id: quitDialog

        maximumWidth: Kirigami.Units.gridUnit * 25
        title: Words.appQuitTitle
        subtitle: root.quitText
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.appQuitButton
                icon.name: "application-exit"
                onTriggered: {
                    quitDialog.close();
                    appDesktop.quitConfirmed();
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: pauseDialog

        // the lengths, their words and the one chosen at first are core's
        readonly property var lengths: appConnection.pauseChoices()
        // the length chosen now, in minutes
        property int minutes: -1

        title: Words.appPauseTitle
        maximumWidth: Kirigami.Units.gridUnit * 25
        subtitle: appDesktop.pauseExplained()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.appPauseButton
                icon.name: "security-low"
                onTriggered: {
                    pauseDialog.close();
                    appConnection.pause(pauseDialog.minutes);
                }
            }
        ]

        ColumnLayout {
            Repeater {
                id: pauseLengths

                model: pauseDialog.lengths

                QQC2.RadioButton {
                    required property var modelData

                    text: modelData.text
                    checked: modelData.chosen
                    onCheckedChanged: {
                        if (checked) {
                            pauseDialog.minutes = modelData.minutes;
                        }
                    }
                }
            }
        }

        // the one chosen at first is chosen again every time
        onClosed: {
            for (let at = 0; at < pauseLengths.count; at++) {
                const button = pauseLengths.itemAt(at) as QQC2.RadioButton;
                if (button) {
                    button.checked = pauseDialog.lengths[at].chosen;
                }
            }
        }
    }

    AppIdentity {
        id: identity
    }

    header: ColumnLayout {
        spacing: 0

        // what the session tells of the whole window and says stays: until the user closes it
        PlainMessage {
            id: windowMessage

            Layout.fillWidth: true
            visible: false
            showCloseButton: true
            position: Kirigami.InlineMessage.Position.Header
        }
    }

    // Quit has a key and is in the status icon's menu; the drawer holds pages only (ADR 0038)
    Shortcut {
        sequences: [StandardKey.Quit]
        onActivated: root.askQuit()
    }

    // The pages. A sidebar beside the page when the window has room for both, as in System Settings; a drawer
    // behind the toolbar's button when it does not.
    globalDrawer: Kirigami.GlobalDrawer {
        title: Words.appTitle
        titleIcon: identity.appId
        isMenu: false
        modal: !root.wideScreen
        handleVisible: modal

        actions: [
            Kirigami.Action {
                text: Words.appDevices
                icon.name: "drive-removable-media-usb"
                checkable: true
                checked: root.current === "devices"
                onTriggered: {
                    root.show("devices", devicesPage);
                    checked = Qt.binding(() => root.current === "devices");
                }
            },
            Kirigami.Action {
                text: Words.appRules
                icon.name: "view-list-details"
                checkable: true
                checked: root.current === "rules"
                onTriggered: {
                    root.show("rules", rulesPage);
                    checked = Qt.binding(() => root.current === "rules");
                }
            },
            Kirigami.Action {
                text: Words.appPresets
                icon.name: "document-multiple"
                checkable: true
                checked: root.current === "presets"
                onTriggered: {
                    root.show("presets", presetsPage);
                    checked = Qt.binding(() => root.current === "presets");
                }
            },
            Kirigami.Action {
                text: Words.appPorts
                icon.name: "network-wired"
                checkable: true
                checked: root.current === "ports"
                onTriggered: {
                    root.show("ports", portsPage);
                    checked = Qt.binding(() => root.current === "ports");
                }
            },
            Kirigami.Action {
                text: Words.appActivity
                icon.name: "view-history"
                checkable: true
                checked: root.current === "activity"
                onTriggered: {
                    root.show("activity", activityPage);
                    checked = Qt.binding(() => root.current === "activity");
                }
            }
        ]

        // what is not a page of the devices and their rules, at the foot of the drawer
        footer: ColumnLayout {
            spacing: 0

            Kirigami.Separator {
                Layout.fillWidth: true
            }

            QQC2.ItemDelegate {
                Layout.fillWidth: true
                highlighted: checked
                action: Kirigami.Action {
                    text: Words.appSettings
                    icon.name: "settings-configure"
                    shortcut: StandardKey.Preferences
                    checkable: true
                    checked: root.current === "settings"
                    onTriggered: {
                        root.show("settings", settingsPage);
                        checked = Qt.binding(() => root.current === "settings");
                    }
                }
            }

            QQC2.ItemDelegate {
                Layout.fillWidth: true
                highlighted: checked
                action: Kirigami.Action {
                    text: Words.appAbout
                    icon.name: "help-about"
                    checkable: true
                    checked: root.current === "about"
                    onTriggered: {
                        root.show("about", aboutPage);
                        checked = Qt.binding(() => root.current === "about");
                    }
                }
            }
        }
    }

    Component {
        id: devicesPage

        DevicesPage {
            connection: appConnection
        }
    }

    Component {
        id: portsPage

        PortsPage {
            connection: appConnection
            onDeviceAction: (handle, action) => appConnection.choose(handle, action)
            onShowPresets: root.show("presets", presetsPage)
        }
    }

    Component {
        id: activityPage

        ActivityPage {
            connection: appConnection
            log: appActivity
        }
    }

    Component {
        id: rulesPage

        RulesPage {
            connection: appConnection
            rules: appRules
        }
    }

    Component {
        id: presetsPage

        PresetsPage {
            connection: appConnection
            library: presetLibrary
            active: activePreset
            presetRules: appPresetRules
            pushPage: root.pushOwnedPage
        }
    }

    Component {
        id: explainedPage

        GuidePage {
            connection: appConnection
            content: root.explained
        }
    }

    Component {
        id: checkingPage

        Kirigami.Page {
            id: checking

            title: Words.appTitle
            actions: [
                ProtectionAction {
                    connection: appConnection
                    host: checking
                }
            ]
            header: StateBanners {
                connection: appConnection
                host: checking
            }

            Kirigami.LoadingPlaceholder {
                anchors.centerIn: parent
                text: Words.appChecking
            }
        }
    }

    Component {
        id: interruptedPage

        InterruptedChangePage {
            connection: appConnection
            setup: appSetup
            unreadable: appSetup.journalError
        }
    }

    Component {
        id: generatePage

        GeneratePolicyPage {
            connection: appConnection
            setup: appSetup
            onSkipped: appSetup.skip()
        }
    }

    Component {
        id: settingsPage

        SettingsPage {
            connection: appConnection
            settings: appSettings
        }
    }

    Component {
        id: aboutPage

        Kirigami.AboutPage {
            id: about

            actions: [
                ProtectionAction {
                    connection: appConnection
                    host: about
                }
            ]
            header: StateBanners {
                connection: appConnection
                host: about
            }
            aboutData: ({
                    displayName: identity.title,
                    componentName: identity.name,
                    desktopFileName: identity.appId,
                    version: identity.version,
                    shortDescription: Words.appDescription,
                    copyrightStatement: identity.copyright,
                    homepage: "",
                    bugAddress: "",
                    productName: "",
                    programLogo: identity.appId,
                    licenses: [
                        {
                            name: identity.license,
                            spdx: identity.license
                        }
                    ],
                    authors: [
                        {
                            name: identity.author,
                            emailAddress: identity.authorEmail,
                            task: Words.appAuthor
                        }
                    ],
                    credits: [],
                    translators: []
                })
        }
    }

    Component.onCompleted: {
        root.navigationReady = true;
        root.place();
    }
}
