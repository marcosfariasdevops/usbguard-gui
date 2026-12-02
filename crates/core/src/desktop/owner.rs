//! Whose signals are believed (ADR 0008): only those of the connection that owns the service's
//! name now.
//!
//! A match rule with `sender=<name>` makes the bus pick the owner's broadcasts, but any session
//! process can send a signal straight to this app's unique name, which the bus delivers whatever
//! the rule says, and `zbus` cannot compare a message's sender to a well-known name. So the
//! owner's unique name is followed here (`GetNameOwner`, then `NameOwnerChanged`) and every
//! signal is held against it. The bus writes the sender of each message it passes on, so a
//! process cannot claim another's.

use futures_util::StreamExt;
use futures_util::future;
use futures_util::stream::{self, BoxStream, PollNext, Stream};
use zbus::message::Type as MessageType;
use zbus::proxy::MethodFlags;
use zbus::{Connection, MatchRule, Message, MessageStream};

use crate::daemon::call_on;

const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";

/// What comes out of a service's guarded signals.
#[derive(Clone, Debug)]
pub enum Guarded {
    /// A signal the service's owner sent.
    Signal(Message),
    /// The service's name changed hands: whether it has an owner now.
    Owner(bool),
}

impl Guarded {
    /// The signal, when it is one.
    #[must_use]
    pub fn signal(self) -> Option<Message> {
        match self {
            Self::Signal(message) => Some(message),
            Self::Owner(_) => None,
        }
    }
}

/// Whether `owner`, a unique bus name, sent `message`. A message with no sender, or a service
/// with no owner, is nobody's.
#[must_use]
pub fn from_owner(message: &Message, owner: Option<&str>) -> bool {
    let header = message.header();
    match (header.sender(), owner) {
        (Some(sender), Some(owner)) => sender.as_str() == owner,
        _ => false,
    }
}

/// The new owner of `name` that a `NameOwnerChanged` from the bus itself tells of, empty (as the
/// bus writes it) when the name is left without one; `None` when the message is not that.
fn new_owner(message: &Message, name: &str) -> Option<String> {
    if !from_owner(message, Some(BUS)) {
        return None;
    }
    let header = message.header();
    if header.interface()?.as_str() != BUS || header.member()?.as_str() != "NameOwnerChanged" {
        return None;
    }
    let (changed, _old, new) = message
        .body()
        .deserialize::<(String, String, String)>()
        .ok()?;
    (changed == name).then_some(new)
}

/// The `signals` that the owner of `name` sent, `owner` at first and then whoever `changes` (the
/// bus's `NameOwnerChanged` signals) say, with each change of owner in between.
pub fn guard(
    name: &'static str,
    owner: Option<String>,
    changes: impl Stream<Item = Message> + Send + 'static,
    signals: impl Stream<Item = Message> + Send + 'static,
) -> BoxStream<'static, Guarded> {
    enum Heard {
        Change(Message),
        Signal(Message),
    }
    // why: the connection hands both streams their messages in the order they came, so taking a
    // change of owner first keeps a signal behind the change that came before it
    let first_changes = |(): &mut ()| PollNext::Left;
    stream::select_with_strategy(
        changes.map(Heard::Change),
        signals.map(Heard::Signal),
        first_changes,
    )
    .scan(owner, move |owner, heard| {
        let out = match heard {
            Heard::Change(message) => new_owner(&message, name).map(|new| {
                *owner = (!new.is_empty()).then_some(new);
                Guarded::Owner(owner.is_some())
            }),
            Heard::Signal(message) => {
                from_owner(&message, owner.as_deref()).then_some(Guarded::Signal(message))
            }
        };
        future::ready(Some(out))
    })
    .filter_map(future::ready)
    .boxed()
}

/// The rule for the signals of `interface` that `name` broadcasts, only `member` when it is given.
///
/// # Errors
/// A name the bus would not take.
pub fn rule(
    name: &'static str,
    interface: &'static str,
    member: Option<&'static str>,
) -> zbus::Result<MatchRule<'static>> {
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(name)
        .interface(interface);
    match member {
        Some(member) => rule.member(member),
        None => rule,
    }
    .build()
}

/// The signals `rule` matches that the owner of `name` sent, and each change of that owner.
///
/// # Errors
/// The bus's own errors.
pub async fn follow(
    conn: &Connection,
    name: &'static str,
    rule: MatchRule<'static>,
) -> zbus::Result<BoxStream<'static, Guarded>> {
    let owners = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(BUS)
        .path(BUS_PATH)
        .interface(BUS)
        .member("NameOwnerChanged")
        .arg(0, name)
        .build()?;
    // both are listened to before the owner is asked for, so no change after the answer is missed
    let signals = MessageStream::for_match_rule(rule, conn, None).await?;
    let changes = MessageStream::for_match_rule(owners, conn, None).await?;
    let owner: crate::daemon::Result<String> = call_on(
        conn,
        BUS,
        BUS_PATH,
        BUS,
        "GetNameOwner",
        MethodFlags::empty(),
        &(name,),
    )
    .await;
    Ok(guard(
        name,
        // a name nobody owns yet: its first owner comes as a change
        owner.ok(),
        changes.filter_map(|message| future::ready(message.ok())),
        signals.filter_map(|message| future::ready(message.ok())),
    ))
}
