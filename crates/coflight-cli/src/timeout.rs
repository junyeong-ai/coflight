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

impl Failed {
    /// As a Korean sentence reads it before `실행을 시작하지 않았습니다`: `실패해(종료 코드 3)`.
    pub(crate) fn in_korean(self) -> String {
        match self {
            Self::Exited(status) => match status.code() {
                Some(code) => format!("실패해(종료 코드 {code})"),
                None => "시그널을 받고 끝나".to_owned(),
            },
            Self::TimedOut(timeout) => format!("제한 시간({:#})을 넘겨", timeout.duration()),
        }
    }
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
