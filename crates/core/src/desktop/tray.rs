//! The tray item: `org.kde.StatusNotifierItem` and its menu, `com.canonical.dbusmenu`.
//!
//! The item registers with `org.kde.StatusNotifierWatcher` by its unique bus name, so the Flatpak
//! needs only `--talk-name` for the watcher and owns no name (ADR 0005). A popup anchored to the
//! icon is not possible on Wayland, so everything goes in the menu, and a click is [`Event::Activated`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use futures_util::StreamExt;
use futures_util::future;
use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use zbus::object_server::SignalEmitter;
use zbus::proxy::MethodFlags;
use zbus::wire::StructureBuilder;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Type, Variant, fdo, interface};

use super::Event;
use super::owner::{self, Guarded};
use crate::daemon::call_on;

pub const ITEM_PATH: &str = "/StatusNotifierItem";
pub const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// How the icon looks: a themed icon name (its shape tells the state, not its colour), the title,
/// and the tooltip's text. `attention` asks the panel to show it even when it hides quiet items.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Look {
    pub icon: String,
    pub title: String,
    pub tooltip: String,
    #[serde(default)]
    pub attention: bool,
}

fn yes() -> bool {
    true
}

/// One entry of the menu, as the QML describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItem {
    /// What [`Event::Triggered`] reports; empty for an item that does nothing.
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub label: String,
    /// A themed icon name.
    #[serde(default)]
    pub icon: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// `Some` for an item with a radio mark, set or not.
    #[serde(default)]
    pub checked: Option<bool>,
    #[serde(default)]
    pub separator: bool,
    /// A submenu.
    #[serde(default)]
    pub children: Vec<MenuItem>,
}

/// A menu item with the number dbusmenu knows it by. The root is 0.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Node {
    id: i32,
    item: MenuItem,
    children: Vec<Node>,
}

/// Where the ids of the items without a key start: separators and submenu headers, which
/// trigger nothing, are numbered by their position from here on in every menu.
const UNKEYED: i32 = 1 << 30;

/// The id of each key shown since the app started. A panel sends the id of the row it drew, from
/// the layout it fetched, which may be older than the menu shown now: an id that stood for one
/// key never stands for another, so a click on a stale menu reaches the item that was clicked or
/// nothing.
#[derive(Default)]
struct Ids {
    /// By the key and which of the items with that key in one menu it is (0 for the first).
    // why: only the keys of the menu shown now are kept ([`Ids::keep`]): a key names a device by
    // its handle, and every device plugged in while the app runs would add one for good
    given: HashMap<(String, usize), i32>,
    /// The last id given. It only grows, so an id is never given twice.
    last: i32,
}

impl Ids {
    /// The id of the `nth` of the items that share `key` in one menu (0 for the first; each has
    /// an id of its own): the one it has had since it was first shown, or the next unused one.
    /// `None` when the range of the keyed ids is used up.
    fn of(&mut self, key: &str, nth: usize) -> Option<i32> {
        let entry = (key.to_owned(), nth);
        if let Some(id) = self.given.get(&entry) {
            return Some(*id);
        }
        let id = self.last.checked_add(1).filter(|id| *id < UNKEYED)?;
        self.last = id;
        self.given.insert(entry, id);
        Some(id)
    }

    /// Forgets the keys a menu no longer has, `seen` being how many items with each key it has.
    /// Their ids stay used up: a key that comes back gets a new one.
    fn keep(&mut self, seen: &HashMap<String, usize>) {
        self.given
            .retain(|(key, nth), _| seen.get(key).is_some_and(|count| nth < count));
    }
}

/// The numbering of one menu.
struct Numbering<'a> {
    ids: &'a mut Ids,
    /// How many items with each key the menu has so far.
    seen: HashMap<String, usize>,
    /// The id of the next item without a key.
    unkeyed: i32,
}

impl Numbering<'_> {
    fn number(&mut self, items: &[MenuItem]) -> Vec<Node> {
        items.iter().map(|item| self.node(item)).collect()
    }

    fn node(&mut self, item: &MenuItem) -> Node {
        let keyed = if item.key.is_empty() {
            None
        } else {
            let nth = self.seen.entry(item.key.clone()).or_default();
            let id = self.ids.of(&item.key, *nth);
            *nth += 1;
            id
        };
        let id = keyed.unwrap_or_else(|| {
            let id = self.unkeyed;
            self.unkeyed = self.unkeyed.saturating_add(1);
            id
        });
        Node {
            id,
            item: MenuItem {
                // an item that got no id of its own triggers nothing: its id is its position
                key: keyed.map_or_else(String::new, |_| item.key.clone()),
                children: Vec::new(),
                ..item.clone()
            },
            children: self.number(&item.children),
        }
    }
}

impl Node {
    fn root(items: &[MenuItem], ids: &mut Ids) -> Self {
        let mut numbering = Numbering {
            ids,
            seen: HashMap::new(),
            unkeyed: UNKEYED,
        };
        let children = numbering.number(items);
        let seen = numbering.seen;
        ids.keep(&seen);
        Self {
            id: 0,
            item: MenuItem::default(),
            children,
        }
    }

    fn find(&self, id: i32) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(id))
    }

    /// The item's dbusmenu properties, only those `names` lists when it lists any.
    fn properties(&self, names: &[String]) -> HashMap<String, Variant<'static>> {
        let mut map = self.all_properties();
        if !names.is_empty() {
            map.retain(|name, _| names.contains(name));
        }
        map
    }

    fn all_properties(&self) -> HashMap<String, Variant<'static>> {
        let mut map = HashMap::new();
        if self.id == 0 {
            map.insert(
                "children-display".to_owned(),
                Variant::from("submenu".to_owned()),
            );
            return map;
        }
        let item = &self.item;
        if item.separator {
            map.insert("type".to_owned(), Variant::from("separator".to_owned()));
            return map;
        }
        map.insert(
            "label".to_owned(),
            Variant::from(item.label.replace('_', "__")),
        );
        map.insert("enabled".to_owned(), Variant::from(item.enabled));
        if !item.icon.is_empty() {
            map.insert("icon-name".to_owned(), Variant::from(item.icon.clone()));
        }
        if let Some(checked) = item.checked {
            map.insert("toggle-type".to_owned(), Variant::from("radio".to_owned()));
            map.insert("toggle-state".to_owned(), Variant::from(i32::from(checked)));
        }
        if !self.children.is_empty() {
            map.insert(
                "children-display".to_owned(),
                Variant::from("submenu".to_owned()),
            );
        }
        map
    }

    /// The node and `depth` levels below it (-1: all), as dbusmenu's `(ia{sv}av)`.
    fn layout(&self, depth: i32, names: &[String]) -> Layout {
        let children = if depth == 0 {
            Vec::new()
        } else {
            self.children
                .iter()
                .filter_map(|child| child.layout(depth - 1, names).into_variant())
                .collect()
        };
        Layout {
            id: self.id,
            properties: self.properties(names),
            children,
        }
    }
}

/// dbusmenu's layout of one item: its id, its properties, its children (each a variant holding
/// the same structure).
#[derive(Clone, Debug, Serialize, Type)]
pub struct Layout {
    id: i32,
    properties: HashMap<String, Variant<'static>>,
    children: Vec<Variant<'static>>,
}

impl Layout {
    fn into_variant(self) -> Option<Variant<'static>> {
        StructureBuilder::new()
            .add_field(self.id)
            .add_field(self.properties)
            .add_field(self.children)
            .build()
            .ok()
            .map(Variant::from)
    }
}

/// What the two interfaces show, shared with the thread that changes it.
#[derive(Default)]
struct Shown {
    look: Look,
    root: Node,
    revision: u32,
    ids: Ids,
}

type Shared = Arc<Mutex<Shown>>;
type Report = Arc<dyn Fn(Event) + Send + Sync>;

fn lock(shared: &Shared) -> MutexGuard<'_, Shown> {
    // why: nothing panics while holding the lock, so it is never poisoned; if it were, the data is still plain
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Item {
    /// The app id the item is known by.
    app_id: String,
    shown: Shared,
    report: Report,
}

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

// why: zbus's interface macro serves every property from &self, also those that are constant
#[expect(
    clippy::unused_self,
    reason = "zbus's interface macro fixes these signatures"
)]
#[interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> String {
        "SystemServices".to_owned()
    }

    #[zbus(property)]
    fn id(&self) -> String {
        self.app_id.clone()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        lock(&self.shown).look.title.clone()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        Self::status_of(&lock(&self.shown).look)
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        lock(&self.shown).look.icon.clone()
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        Vec::new()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Pixmaps {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        lock(&self.shown).look.icon.clone()
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Pixmaps {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> String {
        String::new()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        let shown = lock(&self.shown);
        (
            shown.look.icon.clone(),
            Vec::new(),
            shown.look.title.clone(),
            shown.look.tooltip.clone(),
        )
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).unwrap_or_default()
    }

    fn activate(&self, x: i32, y: i32) {
        log::debug!("tray icon clicked at {x},{y}");
        (self.report)(Event::Activated);
    }

    fn secondary_activate(&self, x: i32, y: i32) {
        log::debug!("tray icon middle-clicked at {x},{y}");
        (self.report)(Event::Activated);
    }

    /// The panel shows the menu itself, from the `Menu` property.
    fn context_menu(&self, x: i32, y: i32) {
        log::debug!("tray menu asked for at {x},{y}");
    }

    /// Scrolling over the icon means nothing here.
    fn scroll(&self, delta: i32, orientation: &str) {
        log::debug!("scrolled {delta} {orientation} over the tray icon");
    }

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}

struct Menu {
    shown: Shared,
    report: Report,
}

impl Menu {
    fn chosen(&self, id: i32, event_id: &str) {
        if event_id != "clicked" {
            return;
        }
        let key = lock(&self.shown)
            .root
            .find(id)
            .map_or_default(|node| node.item.key.clone());
        if !key.is_empty() {
            (self.report)(Event::Triggered(key));
        }
    }
}

// why: as for Item above, and the macro reads each argument off the wire into an owned value, so a method takes a
// Vec or a Variant by value even when it only looks at it
#[expect(
    clippy::unused_self,
    clippy::needless_pass_by_value,
    reason = "zbus's interface macro fixes these signatures"
)]
#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> String {
        "ltr".to_owned()
    }

    #[zbus(property)]
    fn status(&self) -> String {
        "normal".to_owned()
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        let shown = lock(&self.shown);
        let node = shown
            .root
            .find(parent_id)
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("no menu item {parent_id}")))?;
        Ok((
            shown.revision,
            node.layout(recursion_depth, &property_names),
        ))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, Variant<'static>>)> {
        let shown = lock(&self.shown);
        let mut found = Vec::new();
        let mut visit = vec![&shown.root];
        while let Some(node) = visit.pop() {
            if ids.is_empty() || ids.contains(&node.id) {
                found.push((node.id, node.properties(&property_names)));
            }
            visit.extend(node.children.iter());
        }
        found.sort_by_key(|(id, _)| *id);
        found
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<Variant<'static>> {
        let shown = lock(&self.shown);
        shown
            .root
            .find(id)
            .and_then(|node| node.properties(&[]).remove(name))
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("no property {name} on {id}")))
    }

    fn event(&self, id: i32, event_id: &str, data: Variant<'_>, timestamp: u32) {
        log::debug!("tray menu event {event_id} on {id} at {timestamp}: {data:?}");
        self.chosen(id, event_id);
    }

    fn event_group(&self, events: Vec<(i32, String, Variant<'_>, u32)>) -> Vec<i32> {
        let mut unknown = Vec::new();
        for (id, event_id, _, _) in events {
            if lock(&self.shown).root.find(id).is_none() {
                unknown.push(id);
            } else {
                self.chosen(id, &event_id);
            }
        }
        unknown
    }

    /// The menu is always up to date, so nothing needs refreshing before it shows.
    fn about_to_show(&self, id: i32) -> bool {
        log::debug!("tray menu {id} about to show");
        false
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        log::debug!("tray menus {ids:?} about to show");
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn items_properties_updated(
        emitter: &SignalEmitter<'_>,
        updated: Vec<(i32, HashMap<String, Variant<'_>>)>,
        removed: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;
}

/// The item and its menu, served on a connection.
pub struct Tray {
    conn: Connection,
    shown: Shared,
    report: Report,
    /// The bus name the watcher finds the item by.
    name: Option<String>,
    /// Whether the watcher running now took the item.
    registered: bool,
}

/// What the watcher told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    /// `org.kde.StatusNotifierWatcher` changed hands, and whether it has an owner now: a panel
    /// restart.
    Owner(bool),
    /// A host, the part of a panel that draws the icons, came or went.
    Hosts,
}

impl Tray {
    /// Serves the item of the app `app_id` and its menu on `conn`; `report` hears clicks and
    /// chosen items.
    ///
    /// # Errors
    /// The bus's own errors.
    pub async fn serve(
        conn: &Connection,
        app_id: &str,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> zbus::Result<Self> {
        let name = conn.unique_name().map(ToString::to_string);
        Self::serve_as(conn, name, app_id, report).await
    }

    /// [`Tray::serve`] for an item the watcher is to find by `name`.
    ///
    /// # Errors
    /// The bus's own errors.
    pub(super) async fn serve_as(
        conn: &Connection,
        name: Option<String>,
        app_id: &str,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> zbus::Result<Self> {
        let (shown, report, item, menu) = Self::interfaces(app_id, report);
        let server = conn.object_server();
        server.at(ITEM_PATH, item).await?;
        server.at(MENU_PATH, menu).await?;
        Ok(Self {
            conn: conn.clone(),
            shown,
            report,
            name,
            registered: false,
        })
    }

    /// Builds `builder` with the item and its menu served from the start. A peer-to-peer peer
    /// calls as soon as the connection is up, before the object server that [`Tray::serve`]
    /// starts listens, and zbus drops a call that comes first: it is never answered.
    #[cfg(test)]
    pub(crate) async fn build(
        builder: zbus::connection::Builder<'_>,
        app_id: &str,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> zbus::Result<Self> {
        let (shown, report, item, menu) = Self::interfaces(app_id, report);
        let conn = builder
            .serve_at(ITEM_PATH, item)
            .serve_at(MENU_PATH, menu)
            .build()
            .await?;
        Ok(Self {
            conn,
            shown,
            report,
            name: None,
            registered: false,
        })
    }

    fn interfaces(
        app_id: &str,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> (Shared, Report, Item, Menu) {
        let shown: Shared = Arc::default();
        let report: Report = Arc::new(report);
        let item = Item {
            app_id: app_id.to_owned(),
            shown: Arc::clone(&shown),
            report: Arc::clone(&report),
        };
        let menu = Menu {
            shown: Arc::clone(&shown),
            report: Arc::clone(&report),
        };
        (shown, report, item, menu)
    }

    /// Asks the watcher to take the item; `false` when there is no watcher.
    async fn register(&self) -> bool {
        let Some(name) = &self.name else {
            return false;
        };
        let registered: crate::daemon::Result<()> = call_on(
            &self.conn,
            WATCHER,
            WATCHER_PATH,
            WATCHER,
            "RegisterStatusNotifierItem",
            MethodFlags::NO_AUTO_START,
            &(name.as_str(),),
        )
        .await;
        registered.is_ok()
    }

    /// Whether a host draws the watcher's items. A watcher can run with none (outside its own
    /// desktop, or in a panel without a system tray); one that cannot say counts as having none.
    async fn hosted(&self) -> bool {
        let hosted: crate::daemon::Result<OwnedVariant> = call_on(
            &self.conn,
            WATCHER,
            WATCHER_PATH,
            "org.freedesktop.DBus.Properties",
            "Get",
            MethodFlags::NO_AUTO_START,
            &(WATCHER, "IsStatusNotifierHostRegistered"),
        )
        .await;
        hosted.is_ok_and(|value| bool::try_from(value).unwrap_or(false))
    }

    /// Takes in what the watcher told and reports [`Event::TrayAvailable`]: whether the icon is
    /// shown, which takes a watcher that took the item and a host that draws it. A watcher that
    /// came is asked to take the item, and so is one that did not take it before when its hosts
    /// change; `Watch::Owner(true)` is also how the item is put up first.
    pub async fn watched(&mut self, change: Watch) {
        self.registered = match change {
            Watch::Owner(owned) => owned && self.register().await,
            Watch::Hosts => self.registered || self.register().await,
        };
        let shown = self.registered && self.hosted().await;
        (self.report)(Event::TrayAvailable(shown));
    }

    /// Shows `look` and `menu`, and tells the panel what changed.
    pub async fn update(&self, look: Look, menu: Vec<MenuItem>) {
        let (look_changed, menu_changed, revision) = {
            let mut shown = lock(&self.shown);
            let root = Node::root(&menu, &mut shown.ids);
            let look_changed = shown.look != look;
            let menu_changed = shown.root != root;
            shown.look = look;
            if menu_changed {
                shown.root = root;
                shown.revision += 1;
            }
            (look_changed, menu_changed, shown.revision)
        };
        if look_changed && let Ok(emitter) = SignalEmitter::new(&self.conn, ITEM_PATH) {
            let status = Item::status_of(&lock(&self.shown).look);
            // why: a panel that misses a signal reads the properties again on its own; nothing to recover
            Item::new_icon(&emitter).await.ok();
            Item::new_title(&emitter).await.ok();
            Item::new_tool_tip(&emitter).await.ok();
            Item::new_status(&emitter, &status).await.ok();
        }
        if menu_changed && let Ok(emitter) = SignalEmitter::new(&self.conn, MENU_PATH) {
            // why: as above
            Menu::layout_updated(&emitter, revision, 0).await.ok();
        }
    }
}

impl Item {
    fn status_of(look: &Look) -> String {
        if look.attention {
            "NeedsAttention"
        } else {
            "Active"
        }
        .to_owned()
    }
}

/// What a guarded message of the watcher says.
fn watch_of(guarded: Guarded) -> Option<Watch> {
    match guarded {
        Guarded::Owner(owned) => Some(Watch::Owner(owned)),
        Guarded::Signal(message) => {
            let header = message.header();
            matches!(
                header.member()?.as_str(),
                "StatusNotifierHostRegistered" | "StatusNotifierHostUnregistered"
            )
            .then_some(Watch::Hosts)
        }
    }
}

/// Each time a `StatusNotifierWatcher` comes or goes, and each time the one running says a host
/// did (only the watcher's own word counts).
///
/// # Errors
/// The bus's own errors.
pub async fn watcher(conn: &Connection) -> zbus::Result<BoxStream<'static, Watch>> {
    let rule = owner::rule(WATCHER, WATCHER, None)?;
    Ok(owner::follow(conn, WATCHER, rule)
        .await?
        .filter_map(|guarded| future::ready(watch_of(guarded)))
        .boxed())
}
