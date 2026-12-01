import QtQuick
import org.kde.kirigami as Kirigami
import dev.marcosfarias.usbguardgui

// why: i18n* come from the engine's root context (KLocalization::setupLocalizedContext); the KI18n.* form needs ki18n 6.21
// and Debian 13 ships 6.13, so qmllint cannot see them
// qmllint disable unqualified

Kirigami.ApplicationWindow {
    id: root

    // The page the drawer shows as current: "devices", "rules" or "about".
    property string current: "devices"

    title: i18nc("@title:window", "USBGuard")
    width: Kirigami.Units.gridUnit * 50
    height: Kirigami.Units.gridUnit * 34

    // The page of the drawer that is current, as a component.
    property Component shown: devicesPage

    // Whether the user chose to carry on without making a policy.
    property bool setupSkipped: false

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
        pageStack.push(root.current !== "about" && root.guide in pages ? pages[root.guide] : root.shown);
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

    AppIdentity {
        id: identity
    }

    header: ConnectionBanner {
        connection: connection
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
                separator: true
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
                onTriggered: Qt.quit()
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

    Component.onCompleted: root.place()
}
