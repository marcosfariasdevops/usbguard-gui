//! The polkit check against a fake `org.freedesktop.PolicyKit1.Authority` on a socket pair, which
//! records every call as it came over the wire, and every message the connection received.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use futures_executor::block_on;
use futures_util::lock::Mutex;
use futures_util::{FutureExt, StreamExt};
use zbus::message::{Flags, Header, Type as MessageType};
use zbus::zvariant::Type;
use zbus::{Connection, MessageStream, OwnedVariant, connection, fdo, interface};

use super::super::{ACTION, APPLY_ACTION, Authority, Details};
use super::Polkit;

/// `AllowUserInteraction` as it goes on the wire: the one flag a check that may prompt sets.
const ALLOW_USER_INTERACTION: u32 = 1;

/// One `CheckAuthorization` as polkit received it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    kind: String,
    name: String,
    action: String,
    details: HashMap<String, String>,
    flags: u32,
    cancellation_id: String,
    no_auto_start: bool,
    interactive_auth: bool,
}

/// polkit's answer, one `(bba{ss})` struct as polkitd sends it.
#[derive(serde::Serialize, Type)]
struct Answer(bool, bool, HashMap<String, String>);

struct FakeAuthority {
    seen: Arc<Mutex<Vec<Seen>>>,
    /// `is_authorized` and `is_challenge`; `None` fails the call.
    answer: Option<(bool, bool)>,
}

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl FakeAuthority {
    async fn check_authorization(
        &self,
        #[zbus(header)] header: Header<'_>,
        subject: (String, HashMap<String, OwnedVariant>),
        action_id: String,
        details: HashMap<String, String>,
        flags: u32,
        cancellation_id: String,
    ) -> fdo::Result<Answer> {
        let (kind, subject_details) = subject;
        let name = subject_details
            .get("name")
            .and_then(|value| String::try_from(value.try_clone().ok()?).ok())
            .unwrap_or_default();
        let header_flags = header.primary().flags();
        self.seen.lock().await.push(Seen {
            kind,
            name,
            action: action_id,
            details,
            flags,
            cancellation_id,
            no_auto_start: header_flags.contains(Flags::NO_AUTO_START),
            interactive_auth: header_flags.contains(Flags::ALLOW_INTERACTIVE_AUTH),
        });
        let (allowed, challenge) = self
            .answer
            .ok_or_else(|| fdo::Error::Failed("polkit failed".to_owned()))?;
        Ok(Answer(allowed, challenge, HashMap::new()))
    }
}

/// A [`Polkit`] on a connection to a fake authority answering `answer`, what the fake records,
/// and every message the fake's end of the connection receives.
fn polkit(answer: Option<(bool, bool)>) -> (Polkit, Arc<Mutex<Vec<Seen>>>, MessageStream) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let fake = FakeAuthority {
        seen: Arc::clone(&seen),
        answer,
    };
    let (conn, received): (Connection, MessageStream) = block_on(async {
        let (server_end, client_end) = UnixStream::pair()?;
        let server = connection::Builder::unix_stream(server_end)
            .server(zbus::Guid::generate())
            .p2p()
            .serve_at("/org/freedesktop/PolicyKit1/Authority", fake);
        let client = connection::Builder::unix_stream(client_end).p2p();
        let (server, client) = futures_util::try_join!(server.build(), client.build())?;
        let received = MessageStream::from(&server);
        // why: the server connection serves for as long as it lives
        std::mem::forget(server);
        zbus::Result::Ok((client, received))
    })
    .expect("a connection to the fake authority");
    (Polkit::new(conn), seen, received)
}

/// The interface and member of every method call `received` holds so far.
fn calls(received: &mut MessageStream) -> Vec<(String, String)> {
    let mut calls = Vec::new();
    while let Some(Some(Ok(message))) = received.next().now_or_never() {
        let header = message.header();
        if header.message_type() == MessageType::MethodCall {
            calls.push((
                header.interface().map_or_default(ToString::to_string),
                header.member().map_or_default(ToString::to_string),
            ));
        }
    }
    calls
}

fn seen(record: &Arc<Mutex<Vec<Seen>>>) -> Vec<Seen> {
    block_on(record.lock()).clone()
}

fn expected(action: &str, details: &[(&str, &str)], flags: u32) -> Seen {
    Seen {
        kind: "system-bus-name".to_owned(),
        name: ":1.42".to_owned(),
        action: action.to_owned(),
        details: details
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        flags,
        cancellation_id: String::new(),
        no_auto_start: false,
        interactive_auth: false,
    }
}

#[test]
fn allows_asks_about_the_protect_action_for_the_callers_bus_name_without_a_prompt() {
    let (polkit, record, _) = polkit(Some((true, false)));
    assert!(block_on(polkit.allows(":1.42")).expect("an answer"));
    assert_eq!(seen(&record), vec![expected(ACTION, &[], 0)]);
}

#[test]
fn allows_is_no_for_a_caller_that_would_need_a_password() {
    let (polkit, _, _) = polkit(Some((false, true)));
    assert!(!block_on(polkit.allows(":1.42")).expect("an answer"));
}

#[test]
fn may_is_yes_for_a_caller_allowed_already_or_after_a_prompt_and_never_prompts() {
    for (answer, may) in [
        ((true, false), true),
        ((false, true), true),
        ((false, false), false),
    ] {
        let (polkit, record, _) = polkit(Some(answer));
        assert_eq!(
            block_on(polkit.may(":1.42", APPLY_ACTION)).expect("an answer"),
            may,
            "{answer:?}"
        );
        assert_eq!(seen(&record), vec![expected(APPLY_ACTION, &[], 0)]);
    }
}

#[test]
fn authorizes_sends_the_details_and_lets_polkit_prompt_only_when_interactive() {
    let details = Details {
        action: APPLY_ACTION,
        pairs: vec![("added", "2".to_owned()), ("removed", "1".to_owned())],
    };
    for (interactive, flags) in [(true, ALLOW_USER_INTERACTION), (false, 0)] {
        let (polkit, record, _) = polkit(Some((true, false)));
        assert!(block_on(polkit.authorizes(":1.42", &details, interactive)).expect("an answer"));
        assert_eq!(
            seen(&record),
            vec![expected(
                APPLY_ACTION,
                &[("added", "2"), ("removed", "1")],
                flags
            )]
        );
    }
}

#[test]
fn authorizes_is_no_for_a_dismissed_prompt() {
    let details = Details {
        action: APPLY_ACTION,
        pairs: Vec::new(),
    };
    let (polkit, _, _) = polkit(Some((false, true)));
    assert!(!block_on(polkit.authorizes(":1.42", &details, true)).expect("an answer"));
}

#[test]
fn a_caller_with_no_bus_name_is_refused_without_asking_polkit() {
    let details = Details {
        action: APPLY_ACTION,
        pairs: Vec::new(),
    };
    let (polkit, record, _) = polkit(Some((true, true)));
    assert!(!block_on(polkit.allows("")).expect("an answer"));
    assert!(!block_on(polkit.may("", APPLY_ACTION)).expect("an answer"));
    assert!(!block_on(polkit.authorizes("", &details, true)).expect("an answer"));
    assert_eq!(seen(&record), Vec::new());
}

#[test]
fn a_failing_polkit_is_an_error_not_a_yes() {
    let details = Details {
        action: APPLY_ACTION,
        pairs: Vec::new(),
    };
    let (polkit, _, _) = polkit(None);
    assert!(block_on(polkit.allows(":1.42")).is_err());
    assert!(block_on(polkit.may(":1.42", APPLY_ACTION)).is_err());
    assert!(block_on(polkit.authorizes(":1.42", &details, true)).is_err());
}

#[test]
fn each_check_is_one_call_and_building_the_proxy_sends_nothing() {
    let details = Details {
        action: APPLY_ACTION,
        pairs: Vec::new(),
    };
    let (polkit, _, mut received) = polkit(Some((true, false)));
    let one = vec![(
        "org.freedesktop.PolicyKit1.Authority".to_owned(),
        "CheckAuthorization".to_owned(),
    )];
    assert!(block_on(polkit.allows(":1.42")).expect("an answer"));
    assert_eq!(calls(&mut received), one);
    assert!(block_on(polkit.may(":1.42", APPLY_ACTION)).expect("an answer"));
    assert_eq!(calls(&mut received), one);
    assert!(block_on(polkit.authorizes(":1.42", &details, true)).expect("an answer"));
    assert_eq!(calls(&mut received), one);
}
