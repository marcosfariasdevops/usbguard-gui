# 0038: The protection state is a menu in the top bar; the sidebar holds pages only

Status: accepted, 2026-12-24. Amends [ADR 0030](0030-gnome-frontend-stack.md) (what the header bar and the primary menu hold).

## Context
The protection states stood in the sidebar, under the pages and drawn as they are, so Protected, Locked and Paused read as three more pages of the app (#411). Rows of the lists carried up to four buttons each, and what a row says ran to four lines. The two frontends placed the same things differently without a reason either desktop's guidelines give.

## Decision
- **The protection state is a button at the end of the top bar, on every page, in both frontends.** It shows the state's icon and name (with the minutes left while Paused), and its menu holds the three states as radio choices. On KDE it is the last action of the page's toolbar, on GNOME a menu button in the header bar, the icon alone in a narrow window. The connection's state takes its place while there is no connection. The words are the session's (`ProtectionView`).
- **The sidebar holds pages only.** On KDE Settings and About are at its foot, as pages. On GNOME they are Preferences and About in the primary menu, and dialogs. Quit is in neither: it has its key (Ctrl+Q) and, on KDE, the tray menu's item.
- **A row has at most two controls**: the action used most, as a button, and a menu for the others, or a button that opens the row and one that acts on it. A row is a title and one or two lines of details.
- **Lists are grouped by what the user looks for**: devices into Blocked and Allowed, the blocked first; activity by day. The group is core's (`devices::Group`), so both frontends sort alike.
- **A page's own actions are in its top bar**, those used less in a menu there.

## Consequences
- What the state means is read in the menu's hints on KDE and in the banner of every state but Protected in both; no page repeats it.
- A page that is added has to put the state's button and the banners in its top bar: `ProtectionAction` and `StateBanners` on KDE, the window's own header bar on GNOME.
- An action that leaves the row for its menu takes one more click. The devices' Allow and Block, the presets' Apply and the rules' Delete on KDE stay one click away.

## Alternatives considered
- The states as a segmented control on the Devices page: they hold for the whole app, and would be out of sight on the other pages.
- The states at the foot of the sidebar, apart from the pages: a narrow window hides the sidebar, and with it the state.
- A page of its own for the protection state: two more clicks for what the app is opened for most.
