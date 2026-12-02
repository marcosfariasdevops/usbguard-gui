import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kirigami.dialogs as KirigamiDialogs
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context (KLocalization::setupLocalizedContext); the KI18n.* form needs ki18n 6.21
// and Debian 13 ships 6.13, so qmllint cannot see them
// qmllint disable unqualified

Kirigami.ApplicationWindow {
    id: root

    // The page the drawer shows as current: "devices", "rules", "presets", "ports", "settings" or "about".
    property string current: "devices"

    title: i18nc("@title:window", "USBGuard GUI")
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

    // The time as of the last tick, in seconds since the epoch; it moves once a second while Paused.
    property double clock: Date.now() / 1000

    // Seconds until Paused ends on its own, 0 when it is not running or has run out.
    readonly property int pausedSeconds: appConnection.protection === "paused" && appConnection.pausedUntil > 0 ? Math.max(0, Math.ceil(appConnection.pausedUntil - root.clock)) : 0

    // How long Paused has left, in words; empty unless it is Paused with a deadline. It changes once a minute.
    readonly property string pausedLeft: {
        if (appConnection.protection !== "paused" || appConnection.pausedUntil <= 0) {
            return "";
        }
        if (root.pausedSeconds <= 0) {
            return i18nc("@info", "Paused is ending now.");
        }
        const minutes = Math.ceil(root.pausedSeconds / 60);
        return i18ncp("@info %1 is a number of minutes", "Paused ends on its own in %1 minute.", "Paused ends on its own in %1 minutes.", minutes);
    }

    // True while the app waits for Paused to end before it quits.
    property bool quitAfterEnding: false

    // Why Paused could not be ended as the app quits, when it could not.
    property string quitFailure: ""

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
        return i18nc("@info %1 is a list of device names, one per line", "Locked blocks every USB device as it is plugged in. The keyboards and mice connected now keep working, but these stop working when they are unplugged, go through a KVM switch, or reconnect after suspend, and no other keyboard or mouse is known to work:\n%1", root.lockedNames);
    }

    function quitText() {
        if (appConnection.protection === "paused") {
            return i18nc("@info", "Paused ends when you quit: devices that no rule matches are blocked again. You will get no notifications about blocked devices until you start the app again.");
        }
        return i18nc("@info", "The USBGuard service keeps protecting this computer, but you will get no notifications about blocked devices until you start the app again.");
    }

    function askQuit() {
        root.raiseWindow();
        quitDialog.open();
    }

    // Quit, after ending Paused first when it is on: the app is what ends it, and without the app
    // it lasts until the app is next started (ADR 0010).
    function quitNow() {
        if (appConnection.protection === "paused") {
            root.quitAfterEnding = true;
            appConnection.endPaused();
        } else {
            root.quitting = true;
            Qt.quit();
        }
    }

    // A device action asked for from a notification or the tray, on the Devices page.
    function deviceAction(handle, action) {
        root.show("devices", devicesPage);
        const page = pageStack.currentItem as DevicesPage;
        const device = JSON.parse(appConnection.describe(handle));
        if (page === null || device.label === undefined || action === "") {
            root.raiseWindow();
            return;
        }
        if (appConnection.busy) {
            // one change at a time: this one is not started, nor does it touch the page of the running one
            root.showPassiveNotification(i18nc("@info", "Another change is waiting for the password. Try again when it is done."));
            return;
        }
        page.begin(handle, device.label, device.port, device.scope);
        if (action === "allow") {
            appConnection.allow(handle);
        } else if (action === "block") {
            appConnection.block(handle, false);
        } else {
            root.raiseWindow();
            if (action === "always") {
                page.askAlways(handle);
            }
        }
    }

    onClosing: close => {
        // with a tray the app keeps running and notifying; Quit is in the tray menu
        if (appDesktop.trayAvailable && !root.quitting) {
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
        switch (appConnection.state) {
        case "notInstalled":
        case "notRunning":
        case "incompatible":
        case "readsDenied":
            return appConnection.state;
        case "connected":
            if (!root.journalKnown) {
                return "checking";
            }
            if (appSetup.pending.length > 0 || root.journalError.length > 0) {
                return "interrupted";
            }
            return appConnection.policyEmpty && !root.setupSkipped ? "generate" : "";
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
        // an unfinished change shows over the presets too: applying one may have left it
        const guided = root.guide in pages && (root.guide === "interrupted" || (root.current !== "about" && root.current !== "settings" && root.current !== "presets" && root.current !== "activity"));
        pageStack.push(guided ? pages[root.guide] : root.shown);
    }

    onGuideChanged: root.place()

    DaemonConnection {
        id: appConnection
    }

    PolicySetup {
        id: appSetup
    }

    Connections {
        target: appConnection

        function onStateChanged() {
            root.journalKnown = false;
            root.journalError = "";
            if (appConnection.state !== "connected") {
                root.setupSkipped = false;
            } else {
                appSetup.checkPending();
            }
        }
    }

    Connections {
        target: appSetup

        function onPendingChecked(result, detail) {
            root.journalError = result === "journal" ? detail : "";
            root.journalKnown = true;
        }
    }

    RulesModel {
        id: appRules
    }

    PresetLibrary {
        id: presetLibrary

        onFinished: {
            activePreset.reload();
            appPresetRules.reload();
        }
        onSavedRead: {
            activePreset.reload();
            appPresetRules.reload();
        }
    }

    PresetRules {
        id: appPresetRules

        onEdited: (action, key, detail, names, position) => {
            if (key === "") {
                presetLibrary.reload();
                activePreset.reload();
            }
        }
    }

    ActivePreset {
        id: activePreset

        onPresetsChanged: {
            presetLibrary.reload();
            appPresetRules.reload();
        }
        onApplyDone: (id, key, detail, names, unfinished) => {
            if (unfinished) {
                appSetup.checkPending();
            }
            // the daemon says nothing when its rules change
            appRules.refresh();
        }
    }

    // USBGuard says nothing when its rules change: they are listed on connecting, when the window gets
    // focus and every few minutes while connected, to see whether the active preset still matches.
    // Listing only reads, and stops while not connected.
    Timer {
        interval: 3 * 60 * 1000
        repeat: true
        running: appConnection.state === "connected"
        onTriggered: appRules.refresh()
    }

    onActiveChanged: {
        if (root.active && appConnection.state === "connected") {
            appRules.refresh();
        }
    }

    DesktopShell {
        id: appDesktop

        onRaiseRequested: root.raiseWindow()
    }

    ActivityLog {
        id: appActivity
    }

    AppSettings {
        id: appSettings

        onLockOnScreenLockChanged: root.screenChanged()
    }

    // Tells the connection whether the screen is locked and whether Locked follows it (#16).
    function screenChanged() {
        appConnection.screen(appDesktop.screenLocked, appSettings.lockOnScreenLock);
    }

    Connections {
        target: appDesktop

        function onScreenLockedChanged() {
            root.screenChanged();
        }
    }

    // Started with the session to sit in the tray, but no tray turned up: show the window after all.
    Timer {
        interval: 5000
        running: appDesktop.autostarted && appSettings.startMinimized
        onTriggered: {
            if (!appDesktop.trayAvailable) {
                root.raiseWindow();
            }
        }
    }

    // While Paused, in the grace period after it, and while a switch for the screen lock waits to be
    // asked again, once a second: the countdown, and the deadlines checked against the clock, so they
    // still hold after the computer slept.
    Timer {
        interval: 1000
        repeat: true
        running: appConnection.state === "connected" && (appConnection.pausedUntil > 0 || appConnection.blockLetInAt > 0 || appConnection.screenRetryAt > 0)
        onTriggered: {
            root.clock = Date.now() / 1000;
            appConnection.tick();
        }
    }

    Connections {
        target: Qt.application

        // the last chance for a Paused that is still on, as when the session ends
        function onAboutToQuit() {
            appConnection.endPausedOnExit();
        }
    }

    Tray {
        id: appTray

        connection: appConnection
        desktop: appDesktop
        pausedLeft: root.pausedLeft
        onPauseFor: minutes => appConnection.pause(minutes)
        onOpen: root.toggleWindow()
        onQuit: root.askQuit()
        onShowDevice: handle => root.deviceAction(handle, "")
    }

    Notifications {
        connection: appConnection
        desktop: appDesktop
        windowShown: root.visible
        onAct: (handle, action) => root.deviceAction(handle, action)
    }

    Connections {
        target: appConnection

        // Block from a notification runs with the window hidden: a question about locking the user out
        // needs the window.
        function onActionFinished(handle, result, detail, names, policyChanged) {
            if (result === "confirmCertain" || result === "confirmPossible") {
                root.raiseWindow();
            }
        }

        function onProtectFinished(wanted, result, detail, names) {
            if (root.quitAfterEnding && wanted === "protected") {
                // busy: the app asks again on its own, and quits once that one is done
                if (result === "busy") {
                    return;
                }
                root.quitAfterEnding = false;
                if (result === "done") {
                    root.quitting = true;
                    Qt.quit();
                } else {
                    root.quitFailure = result === "noHelper" ? appTray.helperMissing() : detail;
                    root.raiseWindow();
                    quitFailedDialog.open();
                }
                return;
            }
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
            case "busy":
                root.showPassiveNotification(i18nc("@info", "Not changed: another change is still running."));
                break;
            case "noHelper":
                root.showPassiveNotification(i18nc("@info %1 is why, in words", "Not changed: %1.", appTray.helperMissing()));
                break;
            case "noState":
                root.showPassiveNotification(i18nc("@info", "Not paused: the app cannot keep a record of when Paused ends. Settings says why."));
                break;
            case "error":
                root.showPassiveNotification(i18nc("@info %1 is the system's error message", "Not changed: %1", detail));
                break;
            default:
                break;
            }
        }
    }

    PlainPromptDialog {
        id: lockedDialog

        title: i18nc("@title:window", "Lock Out the Only Keyboard or Mouse?")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: root.lockedText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Lock Anyway")
                icon.name: "object-locked"
                onTriggered: {
                    lockedDialog.close();
                    appConnection.protect("locked", true, false);
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: quitDialog

        title: i18nc("@title:window", "Quit USBGuard GUI?")
        subtitle: root.quitText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Quit")
                icon.name: "application-exit"
                onTriggered: {
                    quitDialog.close();
                    root.quitNow();
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: quitFailedDialog

        title: i18nc("@title:window", "Paused Could Not Be Ended")
        dialogType: KirigamiDialogs.PromptDialog.Warning
        subtitle: i18nc("@info %1 is the reason", "Paused could not be ended: %1. If you quit now, devices that no rule matches stay allowed until you start the app again, which then ends Paused.", root.quitFailure)
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Quit Anyway")
                icon.name: "application-exit"
                onTriggered: {
                    quitFailedDialog.close();
                    root.quitting = true;
                    Qt.quit();
                }
            }
        ]
    }

    KirigamiDialogs.PromptDialog {
        id: pauseDialog

        title: i18nc("@title:window", "Pause USBGuard")
        subtitle: i18nc("@info", "While Paused, a USB device that no rule matches is allowed when it is plugged in. Block rules still apply. Paused ends on its own, when the screen locks, and when you quit the app.")
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: i18nc("@action:button", "Pause")
                icon.name: "security-low"
                onTriggered: {
                    pauseDialog.close();
                    appConnection.pause(five.checked ? 5 : hour.checked ? 60 : 15);
                }
            }
        ]

        ColumnLayout {
            QQC2.RadioButton {
                id: five

                text: i18nc("@option:radio", "For 5 minutes")
            }

            QQC2.RadioButton {
                id: quarter

                checked: true
                text: i18nc("@option:radio", "For 15 minutes")
            }

            QQC2.RadioButton {
                id: hour

                text: i18nc("@option:radio", "For 1 hour")
            }
        }

        // 15 minutes is the default every time
        onClosed: quarter.checked = true
    }

    AppIdentity {
        id: identity
    }

    header: ColumnLayout {
        spacing: 0

        ConnectionBanner {
            Layout.fillWidth: true
            connection: appConnection
        }

        ProtectionBanner {
            Layout.fillWidth: true
            connection: appConnection
            pausedLeft: root.pausedLeft
        }
    }

    // A sidebar beside the page when the window has room for both, as in System Settings; a drawer
    // behind the toolbar's button when it does not.
    globalDrawer: Kirigami.GlobalDrawer {
        title: i18nc("@title", "USBGuard GUI")
        titleIcon: identity.appId
        isMenu: false
        modal: !root.wideScreen
        handleVisible: modal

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
                text: i18nc("@action:inmenu", "Ports")
                icon.name: "network-wired"
                checkable: true
                checked: root.current === "ports"
                onTriggered: {
                    root.show("ports", portsPage);
                    checked = Qt.binding(() => root.current === "ports");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Activity")
                icon.name: "view-history"
                checkable: true
                checked: root.current === "activity"
                onTriggered: {
                    root.show("activity", activityPage);
                    checked = Qt.binding(() => root.current === "activity");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu protection state", "Protected")
                icon.name: "security-high"
                checkable: true
                checked: appConnection.protection === "protected"
                // Protected means the baseline: in Custom, with a baseline that allows unknown devices, it changes nothing
                enabled: appConnection.state === "connected" && appConnection.baselineGuarded
                tooltip: appConnection.baselineGuarded ? "" : i18nc("@info:tooltip", "USBGuard is set up to allow unknown devices, so there is no Protected state to turn back to")
                onTriggered: {
                    appConnection.protect("protected", false, false);
                    checked = Qt.binding(() => appConnection.protection === "protected");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu protection state", "Locked")
                icon.name: "object-locked"
                checkable: true
                checked: appConnection.protection === "locked"
                enabled: appConnection.state === "connected"
                onTriggered: {
                    appConnection.protect("locked", false, false);
                    checked = Qt.binding(() => appConnection.protection === "locked");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu protection state", "Paused…")
                icon.name: "security-low"
                checkable: true
                checked: appConnection.protection === "paused"
                // Paused ends on its own through the helper; without it, it is not offered (ADR 0007)
                // and only while the state file can keep its deadline (ADR 0010)
                enabled: appConnection.state === "connected" && appConnection.helper && appConnection.stateProblem.length === 0 && appConnection.protection !== "paused" && appConnection.protection !== "custom"
                onTriggered: {
                    pauseDialog.open();
                    checked = Qt.binding(() => appConnection.protection === "paused");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "Settings")
                icon.name: "settings-configure"
                shortcut: StandardKey.Preferences
                checkable: true
                checked: root.current === "settings"
                onTriggered: {
                    root.show("settings", settingsPage);
                    checked = Qt.binding(() => root.current === "settings");
                }
            },
            Kirigami.Action {
                text: i18nc("@action:inmenu", "About USBGuard GUI")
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
            connection: appConnection
        }
    }

    Component {
        id: portsPage

        PortsPage {
            connection: appConnection
            rules: appRules
            active: activePreset
            onDeviceAction: (handle, action) => root.deviceAction(handle, action)
            onShowPresets: root.show("presets", presetsPage)
            onPresetEdited: {
                presetLibrary.reload();
                activePreset.reload();
            }
        }
    }

    Component {
        id: activityPage

        ActivityPage {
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
        }
    }

    Component {
        id: notInstalledPage

        NotInstalledPage {
            connection: appConnection
            setup: appSetup
        }
    }

    Component {
        id: notRunningPage

        NotRunningPage {
            connection: appConnection
            setup: appSetup
        }
    }

    Component {
        id: incompatiblePage

        IncompatiblePage {
            connection: appConnection
            setup: appSetup
        }
    }

    Component {
        id: readsDeniedPage

        ReadsDeniedPage {
            connection: appConnection
            setup: appSetup
        }
    }

    Component {
        id: checkingPage

        Kirigami.Page {
            title: i18nc("@title", "USBGuard GUI")

            Kirigami.LoadingPlaceholder {
                anchors.centerIn: parent
                text: i18nc("@info", "Checking USBGuard…")
            }
        }
    }

    Component {
        id: interruptedPage

        InterruptedChangePage {
            connection: appConnection
            setup: appSetup
            unreadable: root.journalError
            onChangeSettled: restored => activePreset.settled(!restored)
        }
    }

    Component {
        id: generatePage

        GeneratePolicyPage {
            connection: appConnection
            setup: appSetup
            onSkipped: root.setupSkipped = true
        }
    }

    Component {
        id: settingsPage

        SettingsPage {
            settings: appSettings
            connection: appConnection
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
                    copyrightStatement: identity.copyright,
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
                    authors: [
                        {
                            name: identity.author,
                            emailAddress: identity.authorEmail,
                            task: i18nc("@info:credit", "Author")
                        }
                    ],
                    credits: [],
                    translators: []
                })
        }
    }

    Component.onCompleted: {
        root.screenChanged();
        root.place();
        if (!(appDesktop.autostarted && appSettings.startMinimized)) {
            root.raiseWindow();
        }
    }
}
