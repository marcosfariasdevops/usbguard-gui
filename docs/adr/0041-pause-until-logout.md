# 0041: Paused can end at logout

Status: accepted. Extends [ADR 0025](0025-helper-keeps-paused-and-the-active-preset.md).

The pause dialog in KDE and GNOME offers Until logout alongside the timed choices. It changes only the live implicit target. Rules that match a device still apply exactly as with a timed pause. Reboot, returning to Protected and the existing screen lock behavior still end Paused.

The helper resolves the system bus caller's credentials to a local graphical logind session. For applications launched by the user service manager outside the session scope, it can use a unique active local graphical session owned by the caller. It rechecks the session after the separate polkit prompt and stores the logind object path and its creation time in the root-owned hold. When the session cannot be established or a system timer cannot be armed, the policy stays as it was.

A transient system timer checks the session every two seconds through the packaged logout check service. The helper treats a closing or missing session, an identity mismatch, or a failed logind query as the end of the pause. The check runs after closing the app and retries restoration if the daemon is unavailable. Timed and logout checks use different services and check the current hold under the helper's lock, so a queued logout check cannot end a new timed pause.
