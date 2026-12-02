# 0017: Follow the bridge's connection to the daemon, and read what it lists as the daemon does

Status: accepted, 2026-12-02; amends [ADR 0004](0004-usbguard-over-dbus.md): the bridge without its daemon is a fourth condition next to the three errors there, the one the app asks again about by itself, and a restart of the daemon is noticed without `NameOwnerChanged` too.

## Context
[ADR 0004](0004-usbguard-over-dbus.md) follows the daemon through the owner of `org.usbguard1`. That name belongs to `usbguard-dbus`, not to `usbguard-daemon`, and the two part ways (checked against `third_party/usbguard`, 1.1.4):

- the bridge takes the name, then connects to the daemon a second later (`src/DBus/gdbus-server.cpp`); until then, and whenever the daemon is away under it, every method answers `org.freedesktop.DBus.Error.NoServer` (`src/DBus/DBusBridge.cpp`). Nothing on the bus says when that ends;
- the daemon can stop or restart while the bridge keeps running and reconnects every second: the name keeps its owner, and the daemon is back on its configuration with new device ids.

The app also read the daemon's lists more strictly than the daemon writes them: one rule or one device description its parser refused (a name or serial with bytes that are not UTF-8, which a device chooses; `localtime(08:00-)`; `random(2)`) made the whole service "incompatible".

## Decision
- `NoServer` is its own error, `NotReady`, apart from a name with no owner (`NotRunning`).
- Connecting asks again by itself while the answer is `NotReady`: after 0.5 s, then twice as long each time up to 4 s, for 30 s in all, still giving way to an owner change or Retry. After that the state is not running, as before. A name with no owner is not running at once: asking again there could start the daemon ([ADR 0004](0004-usbguard-over-dbus.md)).
- While connected, a rule listing or a request that ends `NotReady` ends the session as a lost owner does: the request is answered, the state is not running, the device handles and the baseline are dropped ([ADR 0010](0010-paused-ends-on-its-own.md) judges the hold against the values found next) and the app connects again the same way. The periodic rule listing is the check; there is no other timer.
- The rule parser accepts what the daemon accepts and lists. A string whose bytes are not UTF-8 reads with U+FFFD and the rule keeps the bytes, so it goes back to the daemon unchanged.
- One rule or device description the parser still cannot read is shown as text and does not change the connection state. What decides something from every rule or device (applying a rule change, a generated policy, the helper, Allow always for that device) refuses instead, with an error that names it.

## Consequences
- After `systemctl restart usbguard` the window is connected again within about a second, with nobody pressing Retry; Paused is ended and blocked devices are notified with nobody at the window.
- A daemon that restarts under the bridge is noticed at the next request or rule refresh, not at once.
- A request waiting at its password prompt when a refresh finds the daemon gone is answered not running, although the call to the bridge cannot be withdrawn: if the daemon is back by the time the prompt is answered, the change is made after the app said it failed. The lists read on connecting again show it.
- A daemon that stays away for more than 30 s under a running bridge needs Retry: the bus never says it came back.
- A device this app cannot read can be allowed or blocked by its handle; the lock-out guard does not count it as an input device.

## Alternatives
- Poll `getParameter` on a timer as a liveness check: one more timer and a bus call every few seconds for a case the rule refresh already covers.
- Retry without a bound: "connecting" for ever under a bridge whose daemon is gone for good.
- Keep the parser stricter than the daemon: any device can then make the app unusable while it is plugged in.
