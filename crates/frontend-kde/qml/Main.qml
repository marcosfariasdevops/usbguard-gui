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

    // True once the session said to quit, so closing the window then ends the app.
    property bool quitting: false

    // What the Quit dialog says beside the question, in the session's words.
    property string quitText: ""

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

    function lockedText() {
        return AppText.locked(root.lockedNames);
    }

    // The session answers with the question (onConfirmQuit).
    function askQuit() {
        appDesktop.askQuit();
    }

    // A device the session shows on the Devices page: from a notification, the status icon's menu or
    // another page. "look" only shows it; "nothing" shows the change the session makes now, without
    // raising the window; "allowAlways" asks Allow always's question.
    function showDevice(handle, ask) {
        root.show("devices", devicesPage);
        const page = pageStack.currentItem as DevicesPage;
        const device = JSON.parse(appConnection.describe(handle));
        if (page === null || device.label === undefined || ask === "look") {
            root.raiseWindow();
            return;
        }
        page.begin(handle, device.label, device.port, device.scope);
        if (ask === "allowAlways") {
            root.raiseWindow();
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
    // apply. The pages of the drawer only make sense while connected with a policy; the About page
    // always does.
    readonly property string guide: appSetup.guide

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
    // window gets focus and every few minutes while connected.
    onActiveChanged: appConnection.windowActive(root.active)
    // the session tells a failed change in a notification of its own while the window is hidden
    onVisibleChanged: appDesktop.windowShown(root.visible)

    DesktopShell {
        id: appDesktop

        onShowWindow: root.raiseWindow()
        onHideWindow: root.hide()
        onRaiseRequested: root.raiseWindow()
        onShowDevice: (handle, ask) => root.showDevice(handle, ask)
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

    Connections {
        target: appConnection

        // the session shows the window first: the question may come from the tray with the window hidden
        function onProtectFinished(wanted, result, detail, names) {
            switch (result) {
            case "confirm":
                root.lockedNames = names;
                lockedDialog.open();
                break;
            case "denied":
                root.showPassiveNotification(Words.appNotChangedDenied);
                break;
            case "notRunning":
                root.showPassiveNotification(Words.appNotChangedNotRunning);
                break;
            case "busy":
                root.showPassiveNotification(Words.appNotChangedBusy);
                break;
            case "noHelper":
                root.showPassiveNotification(Words.appNotChangedNoHelper);
                break;
            case "error":
                root.showPassiveNotification(AppText.notChanged(detail));
                break;
            default:
                break;
            }
        }
    }

    PlainPromptDialog {
        id: lockedDialog

        title: Words.appLockedTitle
        dialogType: KirigamiDialogs.PromptDialog.Warning
        plainSubtitle: root.lockedText()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.appLockAnyway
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

        title: Words.appPauseTitle
        subtitle: appDesktop.pauseExplained()
        standardButtons: KirigamiDialogs.PromptDialog.Cancel
        customFooterActions: [
            Kirigami.Action {
                text: Words.appPauseButton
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

                text: Words.appPauseFive
            }

            QQC2.RadioButton {
                id: quarter

                checked: true
                text: Words.appPauseQuarter
            }

            QQC2.RadioButton {
                id: hour

                text: Words.appPauseHour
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
            pausedLeft: appConnection.pausedLeftText
        }
    }

    // A sidebar beside the page when the window has room for both, as in System Settings; a drawer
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
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: Words.appProtected
                icon.name: "security-high"
                checkable: true
                checked: appConnection.protection === "protected"
                // Protected means the baseline: in Custom, with a baseline that allows unknown devices, it changes nothing
                enabled: appConnection.state === "connected" && appConnection.baselineGuarded
                tooltip: appConnection.baselineGuarded ? "" : Words.appNoProtected
                onTriggered: {
                    appConnection.protect("protected", false, false);
                    checked = Qt.binding(() => appConnection.protection === "protected");
                }
            },
            Kirigami.Action {
                text: Words.appLocked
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
                text: Words.appPaused
                icon.name: "security-low"
                checkable: true
                checked: appConnection.protection === "paused"
                // the helper starts and ends Paused; it is offered only when the helper can keep the deadline (ADR 0025)
                enabled: appConnection.state === "connected" && appConnection.canPause && appConnection.protection !== "paused" && appConnection.protection !== "custom"
                onTriggered: {
                    pauseDialog.open();
                    checked = Qt.binding(() => appConnection.protection === "paused");
                }
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                text: Words.appSettings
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
                text: Words.appAbout
                icon.name: "help-about"
                checkable: true
                checked: root.current === "about"
                onTriggered: {
                    root.show("about", aboutPage);
                    checked = Qt.binding(() => root.current === "about");
                }
            },
            Kirigami.Action {
                text: Words.appQuit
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
            onDeviceAction: (handle, action) => appConnection.choose(handle, action)
            onShowPresets: root.show("presets", presetsPage)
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
            title: Words.appTitle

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
                    shortDescription: Words.appDescription,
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
                            task: Words.appAuthor
                        }
                    ],
                    credits: [],
                    translators: []
                })
        }
    }

    Component.onCompleted: root.place()
}
