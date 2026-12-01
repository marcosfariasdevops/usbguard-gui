import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context (KLocalization::setupLocalizedContext); the KI18n.* form needs ki18n 6.21
// and Debian 13 ships 6.13, so qmllint cannot see them
// qmllint disable unqualified

Kirigami.ApplicationWindow {
    id: root

    // The page the drawer shows as current: "devices", "rules", "presets", "settings" or "about".
    property string current: "devices"

    title: i18nc("@title:window", "USBGuard")
    // shown in Component.onCompleted, unless the session started the app to sit in the tray
    visible: false
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    // The page of the drawer that is current, as a component.
    property Component shown: devicesPage

    // Whether the user chose to carry on without making a policy.
    property bool setupSkipped: false

    // True once the user confirmed Quit, so closing the window then ends the app.
    property bool quitting: false

    // The input devices Locked would stop when they are next plugged in, one per line.
    property string lockedNames: ""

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

    // The window from the tray icon: hide it when it is in front, else bring it there.
    function toggleWindow() {
        if (root.visible && root.active) {
            root.hide();
        } else {
            root.raiseWindow();
        }
    }

    function lockedText() {
        return i18nc("@info the lines that follow are device names", "Locked blocks every USB device as it is plugged in. The keyboards and mice connected now keep working, but these stop working when they are unplugged, go through a KVM switch, or reconnect after suspend, and no other keyboard or mouse is known to work:") + "\n" + root.lockedNames;
    }

    function askQuit() {
        root.raiseWindow();
        quitDialog.open();
    }

    // A device action asked for from a notification or the tray, on the Devices page.
    function deviceAction(handle, action) {
        root.show("devices", devicesPage);
        const page = pageStack.currentItem as DevicesPage;
        const device = JSON.parse(connection.describe(handle));
        if (page === null || device.label === undefined) {
            root.raiseWindow();
            return;
        }
        page.begin(handle, device.label, device.port, device.scope);
        if (action === "allow") {
            connection.allow(handle);
        } else if (action === "block") {
            connection.block(handle, false);
        } else {
            root.raiseWindow();
            if (action === "always") {
                page.askAlways();
            }
        }
    }

    onClosing: close => {
        // with a tray the app keeps running and notifying; Quit is in the tray menu
        if (desktop.trayAvailable && !root.quitting) {
            close.accepted = false;
            root.hide();
        }
    }

    // False from connecting until the look for an unfinished change has answered, and the system's text
    // when the record of one cannot be read.
    property bool journalKnown: false
    property string journalError: ""

    // The first-run page the state calls for, or "" when the pages of the drawer apply. The pages of
    // the drawer only make sense while connected with a policy; the About page always does.
    readonly property string guide: {
        switch (connection.state) {
        case "notInstalled":
        case "notRunning":
        case "incompatible":
        case "readsDenied":
            return connection.state;
        case "connected":
            if (!root.journalKnown) {
                return "checking";
            }
            if (setup.pending.length > 0 || root.journalError.length > 0) {
                return "interrupted";
            }
            return connection.policyEmpty && !root.setupSkipped ? "generate" : "";
        default:
            return "";
        }
    }

    function show(page, component) {
        if (root.current === page && pageStack.depth > 0) {
            return;
        }
        root.current = page;
        root.shown = component;
        root.place();
    }

    // Puts the page for the state, or else the current page of the drawer, on the stack.
    function place() {
        pageStack.clear();
        const pages = {
            "notInstalled": notInstalledPage,
            "notRunning": notRunningPage,
            "incompatible": incompatiblePage,
            "readsDenied": readsDeniedPage,
            "checking": checkingPage,
            "interrupted": interruptedPage,
            "generate": generatePage
        };
        pageStack.push(root.current !== "about" && root.current !== "settings" && root.current !== "presets" && root.guide in pages ? pages[root.guide] : root.shown);
    }

    onGuideChanged: root.place()

    DaemonConnection {
        id: connection
    }

    PolicySetup {
        id: setup
    }

    Connections {
        target: connection

        function onStateChanged() {
            root.journalKnown = false;
            root.journalError = "";
            if (connection.state !== "connected") {
                root.setupSkipped = false;
            } else {
                setup.checkPending();
            }
        }
    }

    Connections {
        target: setup

        function onPendingChecked(result, detail) {
            root.journalError = result === "journal" ? detail : "";
            root.journalKnown = true;
        }
    }

    RulesModel {
        id: rules
    }

    PresetLibrary {
        id: presetLibrary
    }

    DesktopShell {
        id: desktop

        onRaiseRequested: root.raiseWindow()
    }

    AppSettings {
        id: settings
    }

    // Started with the session to sit in the tray, but no tray turned up: show the window after all.
    Timer {
        interval: 5000
        running: desktop.autostarted && settings.startMinimized
        onTriggered: {
            if (!desktop.trayAvailable) {
                root.raiseWindow();
            }
        }
    }

    Tray {
        connection: connection
        desktop: desktop
        onOpen: root.toggleWindow()
        onQuit: root.askQuit()
        onShowDevice: handle => root.deviceAction(handle, "")
    }

    Notifications {
        connection: connection
        desktop: desktop
        windowShown: root.visible
        onAct: (handle, action) => root.deviceAction(handle, action)
    }

    Connections {
        target: connection

        function onProtectFinished(wanted, result, detail, names) {
            switch (result) {
            case "confirm":
                root.lockedNames = names;
                root.raiseWindow();
                lockedDialog.open();
                break;
            case "denied":
                root.showPassiveNotification(i18nc("@info", "Not changed: the password prompt was refused or cancelled."));
                break;
            case "notRunning":
                root.showPassiveNotification(i18nc("@info", "Not changed: the USBGuard service is not running."));
                break;
            case "error":
                root.showPassiveNotification(i18nc("@info %1 is the system's error message", "Not changed: %1", detail));
                break;
            default:
                break;
            }
        }
    }

    KirigamiDialogs.PromptDialog {
        id: lockedDialog

        title: i18nc("@title:window", "Lock out the only keyboard or mouse?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        subtitle: root.lockedText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Lock Anyway")
                icon.name: "object-locked"
                onTriggered: {
                    lockedDialog.close();
                    connection.protect("locked", true, false);
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: quitDialog

        title: i18nc("@title:window", "Quit USBGuard?")
        subtitle: i18nc("@info", "USBGuard keeps protecting this computer, but you will get no notifications about blocked devices until you start the app again.")
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Quit")
                icon.name: "application-exit"
                onTriggered: {
                    root.quitting = true;
                    Qt.quit();
                }
            }
        ]
    }

    AppIdentity {
        id: identity
    }

    header: ColumnLayout {
        spacing: 0

        ConnectionBanner {
            Layout.fillWidth: true
            connection: connection
        }

        ProtectionBanner {
            Layout.fillWidth: true
            connection: connection
        }
    }

    globalDrawer: Kirigami.GlobalDrawer {
        title: i18nc("@title", "USBGuard")
        titleIcon: identity.appId
        isMenu: false

        actions: [
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Devices")
                icon.name: "drive-removable-media-usb"
                checkable: true
                checked: root.current === "devices"
                onTriggered: {
                    root.show("devices", devicesPage);
                    checked = Qt.binding(() => root.current === "devices");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Rules")
                icon.name: "view-list-details"
                checkable: true
                checked: root.current === "rules"
                onTriggered: {
                    root.show("rules", rulesPage);
                    checked = Qt.binding(() => root.current === "rules");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Presets")
                icon.name: "document-multiple"
                checkable: true
                checked: root.current === "presets"
                onTriggered: {
                    root.show("presets", presetsPage);
                    checked = Qt.binding(() => root.current === "presets");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu protection state", "Protected")
                icon.name: "security-high"
                checkable: true
                checked: connection.protection === "protected"
                enabled: connection.state === "connected"
                onTriggered: {
                    connection.protect("protected", false, false);
                    checked = Qt.binding(() => connection.protection === "protected");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu protection state", "Locked")
                icon.name: "object-locked"
                checkable: true
                checked: connection.protection === "locked"
                enabled: connection.state === "connected"
                onTriggered: {
                    connection.protect("locked", false, false);
                    checked = Qt.binding(() => connection.protection === "locked");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Settings")
                icon.name: "settings-configure"
                checkable: true
                checked: root.current === "settings"
                onTriggered: {
                    root.show("settings", settingsPage);
                    checked = Qt.binding(() => root.current === "settings");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "About USBGuard")
                icon.name: "help-about"
                checkable: true
                checked: root.current === "about"
                onTriggered: {
                    root.show("about", aboutPage);
                    checked = Qt.binding(() => root.current === "about");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Quit")
                icon.name: "application-exit"
                shortcut: StandardKey.Quit
                onTriggered: root.askQuit()
            }
        ]
    }

    Component {
        id: devicesPage

        DevicesPage {
            connection: connection
        }
    }

    Component {
        id: rulesPage

        RulesPage {
            connection: connection
            rules: rules
        }
    }

    Component {
        id: presetsPage

        PresetsPage {
            connection: connection
            library: presetLibrary
        }
    }

    Component {
        id: notInstalledPage

        NotInstalledPage {
            connection: connection
            setup: setup
        }
    }

    Component {
        id: notRunningPage

        NotRunningPage {
            connection: connection
            setup: setup
        }
    }

    Component {
        id: incompatiblePage

        IncompatiblePage {
            connection: connection
            setup: setup
        }
    }

    Component {
        id: readsDeniedPage

        ReadsDeniedPage {
            connection: connection
            setup: setup
        }
    }

    Component {
        id: checkingPage

        Kirigami.Page {
            title: i18nc("@title", "USBGuard")

            Kirigami.LoadingPlaceholder {
                anchors.centerIn: parent
                text: i18nc("@info", "Checking USBGuard…")
            }
        }
    }

    Component {
        id: interruptedPage

        InterruptedChangePage {
            connection: connection
            setup: setup
            unreadable: root.journalError
        }
    }

    Component {
        id: generatePage

        GeneratePolicyPage {
            connection: connection
            setup: setup
            onSkipped: root.setupSkipped = true
        }
    }

    Component {
        id: settingsPage

        SettingsPage {
            settings: settings
        }
    }

    Component {
        id: aboutPage

        Kirigami.AboutPage {
            aboutData: ({
                    displayName: identity.title,
                    componentName: identity.name,
                    desktopFileName: identity.appId,
                    version: identity.version,
                    shortDescription: i18nc("@info", "Review, allow and block USB devices"),
                    copyrightStatement: "",
                    homepage: "",
                    bugAddress: "",
                    productName: "",
                    programLogo: identity.appId,
                    licenses: [
                        {
                            name: "GPL-3.0-or-later",
                            spdx: "GPL-3.0-or-later"
                        }
                    ],
                    authors: [],
                    credits: [],
                    translators: []
                })
        }
    }

    Component.onCompleted: {
        root.place();
        if (!(desktop.autostarted && settings.startMinimized)) {
            root.raiseWindow();
        }
    }
}
