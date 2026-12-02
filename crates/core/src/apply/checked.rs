//! The helper's side of a change applied in one prompt (ADR 0015): what it checks before polkit
//! is asked, what it checks after, and the writes. It trusts nothing the caller computed: it is
//! given rule sets, reads the daemon itself and computes the plan with [`compute`].

use super::{
    ApplyError, Journal, Left, Options, Outcome, Plan, Resolution, compute, snapshot, unchanged,
    write_all,
};
use crate::daemon::{Daemon, DeviceTarget, Error};
use crate::rule::{Rule, parse_set};

/// A change as the helper is asked for it: the rules the caller saw live (and journaled), the
/// rules it wants, and what it knows that the daemon does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub expected: Vec<Rule>,
    pub target: Vec<Rule>,
    pub options: Options,
}

impl Request {
    /// The request from its wire form, one rule per line in each set.
    ///
    /// # Errors
    /// [`Error::Refused`] when a set is over the caps or a line is not exactly one rule.
    pub fn parse<S: AsRef<str>>(
        expected: &[S],
        target: &[S],
        options: Options,
    ) -> Result<Self, Error> {
        let parse = |which: &str, lines: &[S]| {
            parse_set(lines).map_err(|e| Error::Refused(format!("{which}: {e}")))
        };
        Ok(Self {
            expected: parse("the expected rules", expected)?,
            target: parse("the target rules", target)?,
            options,
        })
    }
}

/// The checks the helper runs before it asks polkit, so a refused call costs no prompt; the plan
/// when they pass. Reads only.
///
/// # Errors
/// [`ApplyError::Lockout`] when the guard sees a lock-out and the caller did not allow it;
/// [`ApplyError::Daemon`] with [`Left::Unchanged`]: [`Error::Refused`] while Paused is on
/// (`ImplicitPolicyTarget=allow`) or when the live rules are not the expected ones, or what the
/// reads fail with.
pub async fn check<D: Daemon>(daemon: &D, request: &Request) -> Result<Plan, ApplyError> {
    let snapshot = snapshot(daemon).await.map_err(unchanged)?;
    if snapshot.implicit == DeviceTarget::Allow {
        return Err(unchanged(Error::Refused(
            "USB protection is paused: turn it back on before changing the rules".to_owned(),
        )));
    }
    if !snapshot
        .live
        .iter()
        .map(|r| &r.rule)
        .eq(request.expected.iter())
    {
        return Err(unchanged(changed_meanwhile()));
    }
    let journal = Journal {
        old: request.expected.clone(),
        target: request.target.clone(),
    };
    let plan = compute(
        &snapshot,
        &journal,
        Resolution::FinishTarget,
        request.options,
    );
    if let Some(lockout) = plan.lockout_to_confirm()
        && !request.options.allow_lockout
    {
        return Err(ApplyError::Lockout(lockout.clone()));
    }
    Ok(plan)
}

fn changed_meanwhile() -> Error {
    Error::Refused("the rules or the devices changed since the change was prepared".to_owned())
}

/// The check the helper runs once polkit has answered: [`check`] again against the live daemon,
/// since the rules, Paused or the connected devices may have changed while the prompt was open,
/// and the new plan must write exactly what the prompt was shown for (`shown`: the same appends,
/// removes and device updates).
///
/// # Errors
/// As [`check`]; [`ApplyError::Daemon`] with [`Left::Unchanged`] and [`Error::Refused`] when the
/// plan differs.
pub async fn recheck<D: Daemon>(
    daemon: &D,
    request: &Request,
    shown: &Plan,
) -> Result<Plan, ApplyError> {
    let now = check(daemon, request).await?;
    if now.append == shown.append && now.remove == shown.remove && now.devices == shown.devices {
        Ok(now)
    } else {
        Err(unchanged(changed_meanwhile()))
    }
}

/// Writes `plan`: appends, removes, then the devices. The outcome counts one prompt, the one the
/// helper asked for.
///
/// # Errors
/// [`ApplyError::Daemon`]: [`Left::Unchanged`] when the first write was not taken
/// ([`Error::NotAuthorized`] or [`Error::Refused`]), else [`Left::Interrupted`].
pub async fn write<D: Daemon>(daemon: &D, plan: &Plan) -> Result<Outcome, ApplyError> {
    let mut outcome = Outcome::default();
    let result = write_all(daemon, plan, &mut outcome).await;
    outcome.prompts = 1;
    match result {
        Ok(()) => Ok(outcome),
        Err(cause) => {
            // why: as in run, these two mean the daemon did not take the write
            let refused = matches!(cause, Error::NotAuthorized | Error::Refused(_));
            let left = if refused && !outcome.changed() {
                Left::Unchanged
            } else {
                Left::Interrupted
            };
            Err(ApplyError::Daemon {
                cause,
                left,
                prompts: 1,
            })
        }
    }
}
