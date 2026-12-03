//! The helper's side of the preset store (ADR 0020): the methods `ListPresets`, `ReadPreset`,
//! `SavePreset`, `RenamePreset`, `DeletePreset` and `ApplyPreset`, over the [`Authority`] seam
//! and a [`PresetStore`], so the tests run them against a store in a temporary directory.
//!
//! Each one first refuses what depends only on what the caller sent (an id a name never makes, an
//! unusable name, rules that are over the caps or do not parse), then asks polkit about the caller
//! without a prompt before it reads the store or the daemon, so a caller polkit would never allow
//! learns nothing (ADR 0019). A change then reads the store, asks with a prompt whose details the
//! helper computes from the stored copy, reads the store again and refuses when the copy changed
//! while the prompt was open, and only then writes.

use std::collections::HashMap;

use super::{
    APPLY_PRESET_ACTION, Ask, Authority, DELETE_PRESET_ACTION, Details, READ_PRESETS_ACTION,
    RENAME_PRESET_ACTION, Reach, SAVE_NEW_PRESET_ACTION, SAVE_PRESET_ACTION, apply_for_allowed,
    could_apply, shown, unchanged,
};
use zbus::Connection;
use zbus::proxy::MethodFlags;

use super::{BUS_NAME, INTERFACE, OBJECT_PATH, installed};
use crate::apply::{self, ApplyError, Outcome};
use crate::daemon::{Error, Result, call_on};
use crate::presets::{
    Damaged, NameProblem, Preset, PresetStore, Saved, StoreError, parse_rules, plan_rename,
    plan_save, stored, valid_id,
};
use crate::rule::{Document, Rule, Target};
use crate::store::Problem;

/// One line of `ListPresets`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// Empty for a damaged file.
    pub name: String,
    /// How many rules are enabled.
    pub rules: usize,
    /// Empty, or why the file is damaged (its key, a colon and the reason).
    pub problem: String,
}

/// A refusal on the bus: `Failed` with a message that starts with the error's key.
impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        Self::Refused(error.to_string())
    }
}

/// Refuses what depends only on the call: an id a name never makes (empty allowed when `new`).
pub(super) fn checked_id(id: &str, new: bool) -> Result<()> {
    if (new && id.is_empty()) || valid_id(id) {
        Ok(())
    } else {
        Err(Error::from(StoreError::InvalidId))
    }
}

/// Refuses a name that no preset can have, whatever the store holds.
fn checked_name(name: &str) -> Result<()> {
    match crate::presets::name_problem_among(name, std::iter::empty()) {
        Some(problem @ (NameProblem::Empty | NameProblem::Invalid)) => {
            Err(Error::from(StoreError::Name(problem)))
        }
        _ => Ok(()),
    }
}

async fn read_allowed<A: Authority>(authority: &A, sender: &str) -> Result<()> {
    if authority
        .authorizes(sender, &Details::none(READ_PRESETS_ACTION), false)
        .await?
    {
        Ok(())
    } else {
        Err(Error::NotAuthorized)
    }
}

async fn may<A: Authority>(authority: &A, sender: &str, action: &'static str) -> Result<()> {
    if authority.may(sender, action).await? {
        Ok(())
    } else {
        Err(Error::NotAuthorized)
    }
}

async fn authorized<A: Authority>(
    authority: &A,
    (sender, interactive): (&str, bool),
    details: &Details,
) -> Result<()> {
    if authority.authorizes(sender, details, interactive).await? {
        Ok(())
    } else {
        Err(Error::NotAuthorized)
    }
}

/// `ListPresets`: every file of the store, for a caller polkit allows [`READ_PRESETS_ACTION`]
/// without a prompt.
///
/// # Errors
/// [`Error::NotAuthorized`]; [`Error::Refused`] with the store's error.
pub async fn list_presets<A: Authority>(
    store: &PresetStore,
    authority: &A,
    sender: &str,
) -> Result<Vec<Listed>> {
    read_allowed(authority, sender).await?;
    let entries = store.list().map_err(Error::from)?;
    Ok(entries
        .into_iter()
        .map(|entry| match entry.preset {
            Ok(preset) => Listed {
                name: preset.name().to_owned(),
                rules: preset.rule_count(),
                problem: String::new(),
                id: entry.id,
            },
            Err(problem) => Listed {
                id: entry.id,
                name: String::new(),
                rules: 0,
                problem: format!("{}: {}", problem.key(), problem.detail()),
            },
        })
        .collect())
}

/// `ReadPreset`: the name and the rule text of a stored preset, a disabled rule as a `# off: `
/// comment.
///
/// # Errors
/// [`Error::NotAuthorized`]; [`Error::Refused`] for an invalid id, a missing or damaged file.
pub async fn read_preset<A: Authority>(
    store: &PresetStore,
    authority: &A,
    sender: &str,
    id: &str,
) -> Result<(String, String)> {
    checked_id(id, false)?;
    read_allowed(authority, sender).await?;
    let entries = [store.get(id).map_err(Error::from)?];
    let preset = stored(&entries, id).map_err(Error::from)?;
    Ok((preset.name().to_owned(), preset.text()))
}

/// How the enabled rules change from `before` to `after`, each rule compared as the daemon keeps
/// it ([`Rule::key`]), the k-th copy with the k-th copy: added, how many of those allow, removed.
fn counted<'a>(
    before: impl Iterator<Item = &'a Rule>,
    after: impl Iterator<Item = &'a Rule>,
) -> (usize, usize, usize) {
    let mut left: HashMap<String, usize> = HashMap::new();
    for rule in before {
        *left.entry(rule.key()).or_default() += 1;
    }
    let (mut added, mut allowing) = (0, 0);
    for rule in after {
        match left.get_mut(&rule.key()) {
            Some(n) if *n > 0 => *n -= 1,
            _ => {
                added += 1;
                if rule.target() == Target::Allow {
                    allowing += 1;
                }
            }
        }
    }
    (added, allowing, left.values().sum())
}

/// The action of a save: a preset the store does not hold has its own prompt (ADR 0022).
const fn save_action(id: &str) -> &'static str {
    if id.is_empty() {
        SAVE_NEW_PRESET_ACTION
    } else {
        SAVE_PRESET_ACTION
    }
}

/// The prompt of a save: the name as it will be stored, and the counts against the stored copy
/// (every rule added for a new preset, which has its own action): added, how many of them allow,
/// removed, and moved (the rules kept outside the longest run that keeps its order, as the app's
/// review counts them).
fn save_details(name: &str, before: Option<&Preset>, after: &Document) -> Details {
    let (added, allowing, removed) =
        counted(before.into_iter().flat_map(Preset::rules), after.rules());
    // the first match wins, so a rule in another place changes what the preset does (ADR 0022)
    let before_keys: Vec<String> = before
        .into_iter()
        .flat_map(Preset::rules)
        .map(Rule::key)
        .collect();
    let after_keys: Vec<String> = after.rules().map(Rule::key).collect();
    let moved = crate::active::diff(&before_keys, &after_keys).moved.len();
    Details {
        action: if before.is_some() {
            SAVE_PRESET_ACTION
        } else {
            SAVE_NEW_PRESET_ACTION
        },
        pairs: vec![
            ("name", shown(name)),
            ("added", added.to_string()),
            ("allowing", allowing.to_string()),
            ("removed", removed.to_string()),
            ("moved", moved.to_string()),
        ],
    }
}

/// `SavePreset`: writes one preset behind a password prompt and returns its id. An empty `id`
/// makes a new preset, its id made from the name; an existing one keeps its id and its stored
/// name. `rules` is the preset's rule text with disabled rules in the `# off: ` form (ADR 0021),
/// checked against the caps before it is parsed, and stored as the printer writes it.
///
/// # Errors
/// [`Error::Refused`] with the store's error (also [`StoreError::Changed`] when the stored copy
/// changed while the prompt was open); [`Error::NotAuthorized`].
pub async fn save_preset<A: Authority>(
    store: &PresetStore,
    authority: &A,
    caller: (&str, bool),
    id: &str,
    name: &str,
    rules: &str,
) -> Result<String> {
    checked_id(id, true)?;
    checked_name(name)?;
    let document = parse_rules(rules).map_err(Error::from)?;
    may(authority, caller.0, save_action(id)).await?;
    let saving = plan_save(&store.list().map_err(Error::from)?, id, name).map_err(Error::from)?;
    let details = save_details(&saving.name, saving.before.as_ref(), &document);
    authorized(authority, caller, &details).await?;
    let again = plan_save(&store.list().map_err(Error::from)?, id, name).map_err(Error::from)?;
    if again.before != saving.before {
        return Err(Error::from(StoreError::Changed));
    }
    store
        .write(&again.id, &again.name, &document)
        .map_err(Error::from)?;
    Ok(again.id)
}

/// `RenamePreset`: gives a stored preset another name behind a password prompt that names both;
/// its id and rules stay. Its own name again changes nothing and asks nothing.
///
/// # Errors
/// [`Error::Refused`] with the store's error; [`Error::NotAuthorized`].
pub async fn rename_preset<A: Authority>(
    store: &PresetStore,
    authority: &A,
    caller: (&str, bool),
    id: &str,
    name: &str,
) -> Result<()> {
    checked_id(id, false)?;
    checked_name(name)?;
    let name = name.trim();
    may(authority, caller.0, RENAME_PRESET_ACTION).await?;
    let entries = store.list().map_err(Error::from)?;
    let before = plan_rename(&entries, id, name)
        .map_err(Error::from)?
        .clone();
    if before.name() == name {
        return Ok(());
    }
    let details = Details {
        action: RENAME_PRESET_ACTION,
        pairs: vec![("was", shown(before.name())), ("name", shown(name))],
    };
    authorized(authority, caller, &details).await?;
    let entries = store.list().map_err(Error::from)?;
    let again = plan_rename(&entries, id, name).map_err(Error::from)?;
    if *again != before {
        return Err(Error::from(StoreError::Changed));
    }
    store.write(id, name, again.document()).map_err(Error::from)
}

/// `DeletePreset`: removes a stored preset, damaged or not, behind a password prompt that names it
/// (a damaged one by its id).
///
/// # Errors
/// [`Error::Refused`] with the store's error; [`Error::NotAuthorized`].
pub async fn delete_preset<A: Authority>(
    store: &PresetStore,
    authority: &A,
    caller: (&str, bool),
    id: &str,
) -> Result<()> {
    checked_id(id, false)?;
    may(authority, caller.0, DELETE_PRESET_ACTION).await?;
    let entry = store.get(id).map_err(Error::from)?;
    let name = entry.preset.as_ref().map_or(id, Preset::name).to_owned();
    let details = Details {
        action: DELETE_PRESET_ACTION,
        pairs: vec![("name", shown(&name))],
    };
    authorized(authority, caller, &details).await?;
    if store.get(id).map_err(Error::from)? != entry {
        return Err(Error::from(StoreError::Changed));
    }
    store.remove(id).map_err(Error::from)
}

/// The stored preset `id` when `target` is exactly its enabled rules, as the caller read and
/// journaled them.
fn stored_target(store: &PresetStore, id: &str, target: &[Rule]) -> Result<Preset> {
    let entries = [store.get(id).map_err(Error::from)?];
    let preset = stored(&entries, id).map_err(Error::from)?;
    if preset.unparsed_count() > 0 {
        return Err(Error::from(StoreError::Rules(format!(
            "{} lines are not understood",
            preset.unparsed_count()
        ))));
    }
    let same = preset.rule_count() == target.len()
        && preset
            .rules()
            .zip(target)
            .all(|(a, b)| a.to_string() == b.to_string());
    if !same {
        return Err(Error::from(StoreError::Changed));
    }
    Ok(preset.clone())
}

/// `ApplyPreset`: `ApplyRules` with the target read from the store, behind one prompt that names
/// the preset as stored ([`APPLY_PRESET_ACTION`]). `request.target` must be the stored preset's
/// enabled rules; the store is read again after the prompt, and every other check is
/// `ApplyRules`'s.
///
/// # Errors
/// As [`super::apply_rules`]; [`Error::Refused`] (unchanged) when the preset is missing,
/// damaged or not the target.
pub async fn apply_preset<R: Reach, A: Authority>(
    reach: &R,
    store: &PresetStore,
    authority: &A,
    (sender, interactive): (&str, bool),
    id: &str,
    request: &apply::Request,
) -> std::result::Result<Outcome, ApplyError> {
    checked_id(id, false).map_err(unchanged)?;
    could_apply(authority, sender, APPLY_PRESET_ACTION).await?;
    let preset = stored_target(store, id, &request.target).map_err(unchanged)?;
    let daemon = reach.daemon().await.map_err(unchanged)?;
    let ask = Ask {
        action: APPLY_PRESET_ACTION,
        name: Some(preset.name()),
        sender,
        interactive,
    };
    apply_for_allowed(&daemon, authority, &ask, request, || {
        match stored_target(store, id, &request.target) {
            Ok(again) if again == preset => Ok(()),
            Ok(_) => Err(Error::from(StoreError::Changed)),
            Err(error) => Err(error),
        }
    })
    .await
}

/// A problem as `ListPresets` gives it (its key, a colon and the reason) as the app shows it.
fn problem_of(text: &str) -> Problem {
    let (key, detail) = text.split_once(':').unwrap_or((text, ""));
    let detail = detail.trim();
    match (key.trim(), detail.parse()) {
        ("newer", Ok(version)) => Problem::Newer(version),
        _ => Problem::Unreadable(detail.to_owned()),
    }
}

/// The saved presets, read through the helper on `conn` (ADR 0020): `ListPresets`, then
/// `ReadPreset` for each one that is not damaged. `None` when there is no store: the helper is not
/// installed or has not these methods (a Flatpak-only install, an older host package).
///
/// # Errors
/// [`Error::NotAuthorized`] for a session polkit does not let read them; the bus's and the
/// helper's other errors.
pub async fn saved_presets(conn: &Connection) -> Result<Option<Saved>> {
    if !installed(conn).await? {
        return Ok(None);
    }
    read_saved(conn).await
}

/// Adds what `ReadPreset` gave for `id` to `saved`: the preset, or why it is damaged now. One
/// deleted since the listing is left out, as the next listing leaves it out.
///
/// # Errors
/// The bus's and the helper's errors other than a refusal.
pub(super) fn take_read(
    saved: &mut Saved,
    id: String,
    read: Result<(String, String)>,
) -> Result<()> {
    match read {
        Ok((name, text)) => saved.presets.push(Preset::from_text(&id, &name, &text)),
        Err(Error::Refused(why)) if StoreError::key_of(&why) == StoreError::NotFound.key() => {}
        // damaged since the list: as the list would say it the next time
        Err(Error::Refused(why)) => saved.damaged.push(Damaged {
            path: PresetStore::system().dir().join(format!("{id}.toml")),
            id,
            problem: problem_of(&why),
            saved: true,
        }),
        Err(error) => return Err(error),
    }
    Ok(())
}

/// [`saved_presets`] from a helper known to be there.
pub(super) async fn read_saved(conn: &Connection) -> Result<Option<Saved>> {
    let call = |method: &'static str| (BUS_NAME, OBJECT_PATH, INTERFACE, method);
    let (bus, path, interface, method) = call("ListPresets");
    let listed: Vec<(String, String, u32, String)> = match call_on(
        conn,
        bus,
        path,
        interface,
        method,
        MethodFlags::empty(),
        &(),
    )
    .await
    {
        Ok(listed) => listed,
        Err(Error::Incompatible(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut saved = Saved::default();
    for (id, _, _, problem) in listed {
        let at = PresetStore::system().dir().join(format!("{id}.toml"));
        if !problem.is_empty() {
            saved.damaged.push(Damaged {
                id,
                path: at,
                problem: problem_of(&problem),
                saved: true,
            });
            continue;
        }
        let (bus, path, interface, method) = call("ReadPreset");
        let read: Result<(String, String)> = call_on(
            conn,
            bus,
            path,
            interface,
            method,
            MethodFlags::empty(),
            &(&id,),
        )
        .await;
        take_read(&mut saved, id, read)?;
    }
    saved
        .presets
        .sort_by_cached_key(|p| (p.name().to_lowercase(), p.id().to_owned()));
    Ok(Some(saved))
}

/// Saves a preset through the helper on `conn` (one password prompt) and returns the id the store
/// gave it: `id` empty for a new preset. `rules` is the rule text with disabled rules in the
/// `# off: ` form ([`Preset::text`]). The call has no timeout: the prompt waits for the user.
///
/// # Errors
/// [`Error::NotAuthorized`] for a dismissed or refused prompt; [`Error::Refused`] with a message
/// whose key is the store's ([`StoreError::key_of`]).
pub async fn save_preset_through(
    conn: &Connection,
    id: &str,
    name: &str,
    rules: &str,
) -> Result<String> {
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "SavePreset",
        MethodFlags::ALLOW_INTERACTIVE_AUTH,
        &(id, name, rules),
    )
    .await
}

/// Renames a saved preset through the helper on `conn` (one password prompt).
///
/// # Errors
/// As [`save_preset_through`].
pub async fn rename_preset_through(conn: &Connection, id: &str, name: &str) -> Result<()> {
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "RenamePreset",
        MethodFlags::ALLOW_INTERACTIVE_AUTH,
        &(id, name),
    )
    .await
}

/// Deletes a saved preset through the helper on `conn` (one password prompt).
///
/// # Errors
/// As [`save_preset_through`].
pub async fn delete_preset_through(conn: &Connection, id: &str) -> Result<()> {
    call_on(
        conn,
        BUS_NAME,
        OBJECT_PATH,
        INTERFACE,
        "DeletePreset",
        MethodFlags::ALLOW_INTERACTIVE_AUTH,
        &(id,),
    )
    .await
}
