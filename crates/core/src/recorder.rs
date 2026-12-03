//! A peer for the proxies' tests: it serves nothing, answers every call with an error and keeps
//! what came, so a test sees each call's member, its signature, where it went and its flags.

use std::os::unix::net::UnixStream;

use futures_executor::block_on;
use futures_util::StreamExt;
use zbus::message::Flags;
use zbus::{Connection, MessageStream, connection};

/// A peer that serves nothing and the client end.
pub fn peer() -> (Connection, Connection) {
    let (server_end, client_end) = UnixStream::pair().unwrap();
    let server = connection::Builder::unix_stream(server_end)
        .server(zbus::Guid::generate())
        .p2p();
    let client = connection::Builder::unix_stream(client_end).p2p();
    block_on(async { futures_util::try_join!(server.build(), client.build()) }).unwrap()
}

/// The member, signature (as zbus writes it: a body of several arguments in parentheses) and
/// flags of the call `call` makes, which must go to `at` (destination, path and
/// interface); `server` answers it with an error, or not at all when the call wants no reply.
pub fn record<T>(
    server: &Connection,
    at: (&str, &str, &str),
    call: impl Future<Output = zbus::Result<T>>,
) -> (String, String, Flags) {
    let mut calls = MessageStream::from(server);
    let answer = async {
        let message = calls.next().await.unwrap().unwrap();
        let header = message.header();
        if !header.primary().flags().contains(Flags::NO_REPLY_EXPECTED) {
            server
                .reply_error(&header, "org.freedesktop.DBus.Error.Failed", &"recorded")
                .await
                .unwrap();
        }
        let name = |n: Option<String>| n.unwrap_or_default();
        let went = (
            name(header.destination().map(ToString::to_string)),
            name(header.path().map(ToString::to_string)),
            name(header.interface().map(ToString::to_string)),
        );
        assert_eq!((went.0.as_str(), went.1.as_str(), went.2.as_str()), at);
        (
            name(header.member().map(ToString::to_string)),
            header.signature().to_string(),
            header.primary().flags(),
        )
    };
    let (seen, answered) = block_on(async { futures_util::join!(answer, call) });
    let wants_reply = !seen.2.contains(Flags::NO_REPLY_EXPECTED);
    assert!(
        answered.is_err() || !wants_reply,
        "the peer answers every call that wants a reply with an error"
    );
    seen
}

/// What [`record`] saw, as `&str`s to compare with a table.
pub fn named(seen: &[(String, String, Flags)]) -> Vec<(&str, &str, Flags)> {
    seen.iter()
        .map(|(member, signature, flags)| (member.as_str(), signature.as_str(), *flags))
        .collect()
}
