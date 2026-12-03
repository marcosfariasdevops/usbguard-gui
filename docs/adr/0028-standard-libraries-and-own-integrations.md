# 0028: Standard libraries against our own desktop and system integrations: the criteria and one table

Status: accepted, 2026-12-03. Amends [ADR 0008](0008-desktop-integration.md) for each row a later issue switches, and that issue says so in its own record or in this table. Builds on [ADR 0005](0005-flatpak-sandbox.md), [ADR 0007](0007-protect-helper.md) and [ADR 0024](0024-frontend-boundary-and-identity.md).

## Context
We wrote the desktop and system integrations ourselves: the status icon, notifications, the portal calls, the client of `usbguard-dbus`, the polkit check, the one call to the service manager. Some were chosen when the standard crate did not fit: [ADR 0008](0008-desktop-integration.md) turned `ksni` down for a second `zbus` major and tokio. That has partly changed, and the app gets a GTK 4 frontend (#217) and later a libcosmic one, so what makes a choice good changed too: `crates/core` must be usable by a Qt, a GTK 4 and a libcosmic frontend alike ([ADR 0024](0024-frontend-boundary-and-identity.md)), and a crate that fits one toolkit's loop or runtime does not.

This record fixes the criteria and the table once. The issues of the milestone "Standard libraries over own integrations" measure one row each (a spike against our tests, not an opinion) and amend the row when they close. It does not decide the crate layout, the desktop seam or where text lives; those are [ADR 0024](0024-frontend-boundary-and-identity.md) and [ADR 0026](0026-user-facing-text-in-core.md).

Where the facts stand today (crates.io, checked 2026-12-03):

| Crate | Version | zbus | Runtime | Licence |
|---|---|---|---|---|
| ksni | 0.3.8 | ^5 | tokio by default, `async-io` feature | Unlicense |
| ashpd | 0.14.3 | ^6.0.0 | tokio by default, `async-io` feature | MIT |
| notify-rust | 4.19.0 | ^6 (the default `z` feature) | zbus default runtime | MIT OR Apache-2.0 |
| zbus_polkit | 7.1.0 | ^6.5.0 | zbus default runtime | MIT |
| sd-notify | 0.5.0 | none | none (libc) | MIT OR Apache-2.0 |
| zbus_xml | 6.1.0 | ^6.0.0 | none | MIT |
| gettext-rs | 0.9.0 | none | none (the C library's gettext) | MIT |

The workspace is on zbus 6.6.0 and builds no tokio: Cargo.lock lists it only as an optional dependency of zbus. `ksni` is still on zbus 5, so it would still bring a second major version; the others are on zbus 6.

## Decision
### Criteria and scores
Each criterion is scored 0, 1 or 2 for the standard option and, beside it, for our own code, written `standard/own` in the table. Our own code is the baseline: it scores 2 on parity and on neutrality by definition, because its behaviour is what the tests pin and it already lives in `crates/core` with no toolkit and no runtime. A standard option therefore has to win on the other criteria.

| Criterion | 2 | 1 | 0 |
|---|---|---|---|
| **Maintenance cost**: lines we keep and protocol we have to follow | under about 100 lines of ours, or none | 100 to 400 lines | over 400 lines, or a specification we track by hand |
| **Toolkit neutrality**: usable from `crates/core` by a Qt, a GTK 4 and a libcosmic frontend | no toolkit crate, no main loop and no runtime of its own to drive: it runs on the thread core gives it | works with a feature choice of ours, or needs something of a frontend (a window identifier, a runtime) that core would have to invent | ties to one toolkit, or to a runtime or loop a frontend must run |
| **Flatpak and portal behaviour** against [ADR 0005](0005-flatpak-sandbox.md) | uses the portal where there is one and needs no permission the record does not already grant | works with one extra permission or only natively | fails in the sandbox |
| **Behaviour parity**: what our tests pin (the sender guard of [ADR 0008](0008-desktop-integration.md), plain text from a device, a missing service) | all of it, or the rest is a thin adapter | some of it needs code around the crate | lost |
| **Dependency weight and supply chain**: `deny.toml`, a second zbus major, tokio, the Helper's tree | adds nothing to the zbus 6 tree and no licence outside the allowed list | adds a crate, or enters the Helper's tree | a second zbus major, tokio, an advisory, or a licence to decide |

**Weights.** Toolkit neutrality weighs three times each other criterion: the total is `maintenance + 3 x neutrality + Flatpak + parity + weight`, at most 14 (neutrality is 6 of the 14 points, 43%). One step on neutrality (3 points) outweighs one step on any two other criteria together. Three rules go with the arithmetic:
- A standard option that scores 0 on neutrality is not adopted, whatever its total.
- A tie keeps our code: a switch has to be better, not different.
- The total informs; the issue decides, and says in its amendment where it goes against the table. A score is a first reading from each crate's manifest and our code; the issue that measures a row replaces it with what it found.

### The table
Lines are those of 2026-12-03 and include comments. A switch of a row that sits behind the desktop seam of #234 replaces the default implementation behind the seam (`crates/session/src/desktop/system.rs`) and changes nothing above it; a row that does not sit behind it says so.

Note on the split of #236: #236 is the daemon client; #283 is the typed calls to the Helper and the desktop and `owner.rs`. #219 is now the ADR on which screen-lock source works on every desktop, and #284 implements what it chooses. The rows those issues decide stay undecided until they close.

| Integration | What we do today | Standard option (checked 2026-12-03) | Maintenance | Neutrality | Flatpak | Parity | Weight | Total (standard/own) | Decision | Behind the seam of #234 |
|---|---|---|---|---|---|---|---|---|---|---|
| Status icon and menu (StatusNotifierItem, dbusmenu) | `crates/core/src/desktop/tray.rs`, 766 lines; tests in `crates/core/src/desktop/tests.rs` (1,143, shared with the rows below) and `tests/fake.rs` (256) | ksni 0.3.8: zbus ^5, tokio by default or `async-io`, Unlicense | 2/0 | 1/2 | 2/2 | 1/2 | 0/2 | 8/12 | Undecided until #215 closes | Yes: `StatusIcon` |
| Notifications | `crates/core/src/desktop/notify.rs`, 337 lines, the native name and the Notification portal | notify-rust 4.19.0: zbus ^6 on the default runtime, MIT OR Apache-2.0; native name only | 1/1 | 2/2 | 1/2 | 1/2 | 2/2 | 11/13 | Undecided until #218 closes | Yes: `Notifications` |
| Portal calls (Notification, Background, Inhibit monitor) | the portal halves of `notify.rs` and `screen.rs` (their lines are also counted in the notifications row and the screen-lock row, so the rows overlap), and `crates/core/src/desktop/autostart.rs` (115 lines), 3 portals; no tests of their own beyond the shared ones | ashpd 0.14.3: zbus ^6.0.0, tokio by default or `async-io`, MIT | 2/1 | 1/2 | 2/2 | 1/2 | 1/2 | 9/13 | Undecided until #216 closes | Yes: `Notifications`, `ScreenLock`, `Autostart` |
| Screen-lock source | `crates/core/src/desktop/screen.rs`, 197 lines: `org.freedesktop.ScreenSaver` natively, the Inhibit portal in the Flatpak | No crate for it: logind's `LockedHint` or the portal, over zbus 6.6.0 | not scored | not scored | not scored | not scored | not scored | not scored | Undecided until #219 closes (the ADR on the source); #284 implements it | Yes: `ScreenLock` |
| Daemon client | Before #236: `crates/core/src/daemon/dbus.rs` (858, 666 without its tests) and `mod.rs` (519), the methods and signals listed a second time as string tables; tests 971 in `tests.rs` and `tests/peer.rs`, and a fake of 947 | Typed proxies: zbus 6.6.0 `#[proxy]` generated by `zbus-xmlgen` from the daemon's interface XML (`crates/core/src/daemon/usbguard1.xml`), which the compatibility check also reads with zbus_xml 6.1.0 (zbus ^6.0.0, MIT) | 1/0 | 2/2 | 2/2 | 2/2 | 2/1 | 13/11 | Switch, done in #236: `dbus.rs` without tests 666 → 616 lines, plus `proxy.rs` (119, about 75 generated) and the XML (78); no table of members; zbus_xml 6, so the three advisory ignores are gone and the lock has 8 crates fewer; no measurable build time. Measured: maintenance 1, not 2, since most of the lines are the decoding into the model, which stays; parity 2: a private-bus test shows no call, proxy or signal stream starts `org.usbguard1`, and the fake checks that only writes carry `ALLOW_INTERACTIVE_AUTH` | No: the session's connection part |
| Helper and desktop calls, and `owner.rs` | `crates/core/src/desktop/owner.rs`, 153 lines, and the `call_on` helper every module uses | Typed proxies of zbus 6.6.0, and what its proxy offers for the owner of a name. From reading its source (`SignalStream::filter`), untested: zbus 6.6's signal stream for a well-known name already drops a signal whose sender is not the name's current owner | not scored | not scored | not scored | not scored | not scored | not scored | Undecided until #283 closes (split from #236); `call_on` stays for these calls until then | Partly: the sender guard serves the seam's parts |
| Polkit check | Before #237: the `Polkit` type in `crates/core/src/protect/mod.rs`, about 70 of its 1,344 lines, `CheckAuthorization` through `call_on`; no test of the call itself, the checks tested against fakes of the `Authority` trait in `tests.rs` and `policy_tests.rs` of that directory | zbus_polkit 7.1.0: zbus ^6.5.0 on the default runtime, MIT; 2,870 lines in `src`, its agent behind a default feature; enters the Helper's tree | 2/2 | 2/2 | 2/2 | 1/2 | 1/2 | 12/14 | Keep, done in #237. Measured: weight 1, it adds `zbus_polkit` and `static_assertions` to the Helper's tree (`cargo tree -p usbguard-gui-helper -e normal`: 51 → 53 crates; the lock 131 → 132; `cargo deny` passes); parity 1, its `Subject` takes a `system-bus-name` only from a message header, so the `Authority` trait would carry a header instead of the caller's name; the rest matches (typed flags and `is_challenge`, the connection we give it, it sets no `NO_AUTO_START`, as ours does not, and its three properties are cached lazily, so no extra round trip). The call moved from `call_on` to a typed `#[proxy]` of the one method, `crates/core/src/protect/polkit.rs`: 119 lines, about 80 of code and the rest its module comment, so our maintenance stays 2. The wire is unchanged and now pinned by `polkit_tests.rs` (8 tests against a fake authority on a socket pair: the subject, the flags, the details, no call for a caller without a name, an error is not a yes, and each check is one call with nothing else on the connection). The callers and the order of ADR 0019 (polkit before the daemon is read) are unchanged and still pinned by `tests.rs` and `policy_tests.rs`. ADR 0007 is unchanged | No: the Helper's own |
| `sd_notify` ("stopping") | `notify_stopping` in `crates/helper/src/main.rs`, 13 lines of 216 | sd-notify 0.5.0: libc only, MIT OR Apache-2.0; 588 lines; enters the Helper's tree | 2/2 | 2/2 | 2/2 | 1/2 | 1/2 | 12/14 | Keep, no code change, decided in #237. Measured: weight 1, it adds `sd-notify` to the Helper's tree (51 → 52 crates; the lock 131 → 132; `cargo deny` passes); parity 1, it connects to `NOTIFY_SOCKET` as a path, so an abstract socket (`@name`), which ours handles, is lost. It removes no risk: both open the socket with std's `UnixDatagram::unbound`, which sets `SOCK_CLOEXEC` | No: the Helper's own |
| Gettext reader for core's one catalog | `crates/core/src/text/mo.rs` (284), `plural.rs` (325) and `locale.rs` (154), behind core's `catalog` feature; tests in `crates/core/src/text/tests.rs` (495, shared with the text module) | gettext-rs 0.9.0 (gettext-sys, libc, locale_config, MIT) was the option considered; the decision was a reader of our own | not scored | not scored | not scored | not scored | not scored | not scored | Decided outside this record, by #238 (closed): a reader of our own, no crate; it filled in this row | No: the text module |

The screen-lock and `owner.rs` rows are not scored yet: they are scored when #219 and #283 measure them. Per criterion: Maintenance, Neutrality, Flatpak, Parity and Weight are scored `standard/own`. The daemon client was switched (13/11, #236). The other decision that leans from the totals, the status icon (keep, 8/12, because of the second zbus major), stays open until its issue measures it. The Helper's two calls were kept by #237: the polkit check (12/14) and `sd_notify` (12/14), against 14 for our own.

### Rows decided as kept
These have no standard option that is neutral, small and maintained, or are decided by an ADR already; they are not scored.
- **Settings and state** ([ADR 0009](0009-settings-and-state.md); `crates/core/src/store/mod.rs`, 444 lines, tests 348): versioned TOML through `serde` and `toml`, which core has anyway. A crate for XDG directories or for configuration files would bring a dependency to find two directories, and the rules that matter (an unreadable file is left untouched, atomic writes, a newer `version` is not overwritten) are ours in any case.
- **Single instance over `org.freedesktop.Application`** (`crates/core/src/desktop/instance.rs`, 203 lines): that interface is what launchers, portals and every toolkit use to raise a running app with an activation token. The crates for a single instance take a lock file or a socket of their own and cannot pass the token. Behind the seam.
- **Ports from sysfs** ([ADR 0013](0013-ports-from-sysfs.md); `crates/core/src/ports/`, 1,593 lines, tests 1,047): a udev binding needs `libudev`, and [ADR 0005](0005-flatpak-sandbox.md) found `/run/udev` invisible in the Flatpak while `/sys/bus/usb/devices` is readable. The naming of a socket by place is ours whatever reads the tree.
- **The rule parser** (`crates/core/src/rule/`, 1,865 lines, tests 477): no Rust crate parses USBGuard's rule language; the reference is the C++ library the daemon links.
- **The Helper as a bus-activated service** ([ADR 0007](0007-protect-helper.md); `crates/helper/src/main.rs`, 216 lines): a service that owns a name, answers a few methods and exits when idle is zbus's own `interface` macro and a thread; the sandboxing and the polkit actions are packaging. Its polkit check and its `sd_notify` are the two rows above.
- **Logging** (`crates/session/src/logging.rs`, 41 lines, and 12 lines in the Helper): the `log` facade with one line per record on standard error, which the journal collects. `env_logger` or `tracing-subscriber` would add a tree of crates for a format we do not want (no timestamp) and a level switch two flags already give.
- **The activation token** (in `instance.rs` and `autostart.rs`: the `activation-token` entry of the platform data that `org.freedesktop.Application` and the Background portal carry): a few lines over the D-Bus types we already hold; the token itself comes from the frontend's toolkit.
- **About data** (`core::about` in `crates/core/src/lib.rs`, about 15 lines): constants the packaging sets, handed to whichever About page the toolkit has. A crate would only read `Cargo.toml`, which has no author's address or licence text in the form the page wants.
- **Command-line flags** (`crates/session/src/start.rs`, 134 lines, two flags, `--verbose` and `--autostart`): `clap` brings a parser and its procedural macros for two words, and the frontends add their own arguments to the toolkit's.

### Rows the other issues decide
Each amends its row of the table when it closes: #215 (the status icon), #216 (the portal calls), #218 (notifications), #219 and #284 (the screen-lock source and its implementation), #236 (the daemon client), #283 (the typed calls to the Helper and the desktop, and `owner.rs`), #237 (the polkit check and `sd_notify`, measured in the Helper's own tree).

### The row decided outside this milestone
The gettext reader for core's one catalog was chosen by #238 with these criteria: a reader of `.mo` files in Rust of our own, in the text module of `crates/core` behind its `catalog` feature, which the Helper builds without ([ADR 0026](0026-user-facing-text-in-core.md) says what the reader must do and left the crate to #238). `gettext-rs` is not a dependency.

### `deny.toml` and the zbus 5 line
`deny.toml` ignored three advisories, RUSTSEC-2026-0370, -0371 and -0372, for `zbus_names`, `zvariant` and `zvariant_derive` of the zbus 5 line, which `zbus_xml` 5.2.1 pulled in beside zbus 6.6.0. #236 moved to `zbus_xml` 6.1.0, on zbus ^6.0.0, and dropped the three: the tree has no zbus 5 crate. Any zbus 5 dependency, `ksni` today, would bring that line and its advisories back to every tree it enters; that is part of its score on weight.

## Consequences
- Each switch or keep is argued against the same five criteria, and the issue that decides it changes one row, not this text.
- A switch that adds a second zbus major, tokio or a crate to the Helper's tree has to say so against the score it gives up, and a crate scoring 0 on neutrality is out.
- A row is decided on what the spike showed, so the scores here can move; the decision column is what the code does.
- Nothing in the code changes with this record.

## Alternatives
- Decide each integration in its own issue with no common criteria: the answers would not be comparable, and the one that adds a runtime to core would be argued as a local matter.
- Weigh every criterion the same: a crate tied to a toolkit's loop or to tokio would win on lines saved, which is the cost this record exists to count the other way.
- Switch everything that has a crate to the standard one at once: the status icon brings a second zbus major, and a crate in a root helper's tree for 13 lines is more supply chain than the lines it replaces.
