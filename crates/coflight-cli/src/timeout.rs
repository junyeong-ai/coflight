//! Running a command of the repository contract within its timeout, and how it failed if it did.

use std::fmt;
use std::io;
use std::process::{Command, ExitStatus};
use std::time::Duration;

use coflight_contract::Timeout;
use coflight_process::{Finished, run_within};

/// How a command run within its timeout failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failed {
    Exited(ExitStatus),
    TimedOut(Timeout),
}

/// As the agent reads it: `failed (exit status: 101)`.
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited(status) => write!(f, "failed ({status})"),
            Self::TimedOut(timeout) => write!(
                f,
                "ran past its timeout of {:#} and was stopped",
                timeout.duration()
            ),
        }
    }
}

/// Runs `command` until it ends or `timeout` passes, when it is stopped with everything it started.
pub(crate) fn run_bounded(
    command: &mut Command,
    timeout: Timeout,
) -> io::Result<Result<(), Failed>> {
    let limit = Duration::try_from(timeout.duration()).expect("a timeout is a positive duration");
    Ok(match run_within(command, limit)? {
        Finished::Exited(status) if status.success() => Ok(()),
        Finished::Exited(status) => Err(Failed::Exited(status)),
        Finished::TimedOut => Err(Failed::TimedOut(timeout)),
    })
}
