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

    function show(page, component) {
        if (root.current === page && pageStack.depth > 0) {
            return;
        }
        root.current = page;
        pageStack.clear();
        pageStack.push(component);
    }

    DaemonConnection {
        id: connection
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

    Component.onCompleted: pageStack.push(devicesPage)
}
