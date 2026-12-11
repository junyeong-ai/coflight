//! Running a command within a time limit. The command runs in a process group of its own, and once
//! it runs past its limit the whole group is killed, so no process it started outlives it. Its
//! input and output go through files rather than pipes, so a command that writes more than a pipe
//! holds never waits on a reader while its limit runs. A process that calls
//! [`end_commands_on_termination`] kills those groups too when it is told to end; one that calls
//! [`defer_termination`] first undoes what it started, and kills them when it is told a second time.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use signal_hook::consts::{SIGCHLD, SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// The signals that tell a process to end, which [`end_commands_on_termination`] answers.
const TERMINATING: [i32; 3] = [SIGTERM, SIGINT, SIGHUP];

/// The process groups of the commands running now, by the ids of their leaders. A leader is added
/// as it is spawned and removed as it is reaped, both under this lock, so the group of a command
/// that was reaped, whose id another process may take, is never killed.
static RUNNING: Mutex<BTreeSet<i32>> = Mutex::new(BTreeSet::new());

fn running() -> MutexGuard<'static, BTreeSet<i32>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How many times SIGCHLD has told this process that a child of it ended, so that [`run_within`]
/// wakes as its command exits rather than on a timer, which would hold each short command, such as
/// a git call, for the timer's whole interval. SIGCHLD is caught, not ignored, so a child is still
/// reaped by its own wait alone.
#[derive(Clone)]
struct Exits(Arc<(Mutex<u64>, Condvar)>);

impl Exits {
    /// Catches SIGCHLD once for the whole process, before the first command starts.
    fn caught() -> io::Result<&'static Self> {
        static CAUGHT: OnceLock<Result<Exits, String>> = OnceLock::new();
        CAUGHT
            .get_or_init(|| Self::catch().map_err(|error| error.to_string()))
            .as_ref()
            .map_err(|cause| io::Error::other(format!("SIGCHLD could not be caught: {cause}")))
    }

    fn catch() -> io::Result<Self> {
        let mut signals = Signals::new([SIGCHLD])?;
        let exits = Self(Arc::new((Mutex::new(0), Condvar::new())));
        let counted = exits.clone();
        thread::Builder::new()
            .name("exits".to_owned())
            .spawn(move || {
                for _ in signals.forever() {
                    let (count, changed) = &*counted.0;
                    *count.lock().unwrap_or_else(PoisonError::into_inner) += 1;
                    changed.notify_all();
                }
            })?;
        Ok(exits)
    }

    fn count(&self) -> u64 {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until a child ends after the count was `seen`, or `limit` passes, and returns the count.
    fn wait_past(&self, seen: u64, limit: Duration) -> u64 {
        let (count, changed) = &*self.0;
        let counted = count.lock().unwrap_or_else(PoisonError::into_inner);
        let (counted, _) = changed
            .wait_timeout_while(counted, limit, |count| *count == seen)
            .unwrap_or_else(PoisonError::into_inner);
        *counted
    }
}

/// Ends this process on SIGTERM, SIGINT or SIGHUP with the status `128 + signal`, after killing
/// the process group of every command [`run_within`] is running, so that nothing a caller stopped
/// it in the middle of goes on writing. Call it at the start of `main`. The signals are caught
/// rather than blocked, since a child inherits a blocked signal through the standard library's
/// spawn and exec, while a caught one is reset when the child's program starts. SIGKILL cannot be
/// answered; a caller with a deadline sends SIGTERM and waits for the process to end.
///
/// # Errors
///
/// Returns why the signals could not be caught or the thread that answers them started.
pub fn end_commands_on_termination() -> io::Result<()> {
    let mut signals = Signals::new(TERMINATING)?;
    thread::Builder::new()
        .name("termination".to_owned())
        .spawn(move || {
            if let Some(signal) = signals.forever().next() {
                end(signal);
            }
        })?;
    Ok(())
}

/// Leaves it to the caller to end this process on SIGTERM, SIGINT or SIGHUP: the caller asks
/// [`Termination::requested`] where it can stop, undoes what it started, such as the issues a check
/// made, and ends. A second of these signals ends it at once, as [`end_commands_on_termination`]
/// does. Call it at the start of `main`, instead of that.
///
/// # Errors
///
/// Returns why the signals could not be caught or the thread that answers them started.
pub fn defer_termination() -> io::Result<Termination> {
    let mut signals = Signals::new(TERMINATING)?;
    let requested = Arc::new(AtomicI32::new(0));
    let noted = Arc::clone(&requested);
    thread::Builder::new()
        .name("termination".to_owned())
        .spawn(move || {
            let mut received = signals.forever();
            if let Some(signal) = received.next() {
                noted.store(signal, Ordering::SeqCst);
            }
            if let Some(signal) = received.next() {
                end(signal);
            }
        })?;
    Ok(Termination { requested })
}

/// The signal that asked a process that called [`defer_termination`] to end, kept for it.
#[derive(Debug, Clone)]
pub struct Termination {
    /// The signal's number, or 0 while none has come: no signal is numbered 0.
    requested: Arc<AtomicI32>,
}

impl Termination {
    /// The signal that asked this process to end, once one has.
    #[must_use]
    pub fn requested(&self) -> Option<i32> {
        match self.requested.load(Ordering::SeqCst) {
            0 => None,
            signal => Some(signal),
        }
    }
}

/// Ends this process with the status `128 + signal`, after killing the process group of every
/// command [`run_within`] is running.
fn end(signal: i32) -> ! {
    let running = running();
    for leader in running.iter() {
        let _gone = killpg(Pid::from_raw(*leader), Signal::SIGKILL);
    }
    std::process::exit(128 + signal);
}

/// How a command bounded by a time limit ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finished {
    /// It exited, with this status.
    Exited(ExitStatus),
    /// It ran past its limit, and it and every process it started were killed.
    TimedOut,
}

/// How a command whose output was captured ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    /// It exited, with this status and output.
    Exited(Output),
    /// It ran past its limit, and it and every process it started were killed.
    TimedOut,
}

/// Runs `command` in a process group of its own and, when it runs past `limit`, kills the whole
/// group.
///
/// # Errors
///
/// Returns why the command could not be started or waited for.
pub fn run_within(command: &mut Command, limit: Duration) -> io::Result<Finished> {
    let exits = Exits::caught()?;
    // Counted before the command can end, so that its SIGCHLD is never one already seen.
    let mut seen = exits.count();
    let mut child = {
        let mut running = running();
        let child = command.process_group(0).spawn()?;
        running.insert(leader(&child));
        child
    };
    let deadline = Instant::now() + limit;
    loop {
        {
            let mut running = running();
            if let Some(status) = child.try_wait()? {
                running.remove(&leader(&child));
                return Ok(Finished::Exited(status));
            }
        }
        let now = Instant::now();
        if now >= deadline {
            kill_group(&child)?;
            let mut running = running();
            child.wait()?;
            running.remove(&leader(&child));
            return Ok(Finished::TimedOut);
        }
        seen = exits.wait_past(seen, deadline - now);
    }
}

/// Runs `command` as [`run_within`] does, with `input` as its stdin, or nothing, and its stdout
/// and stderr captured.
///
/// # Errors
///
/// Returns why the command could not be started or waited for, or its input or output could not
/// be passed through their files.
pub fn output_within(
    command: &mut Command,
    input: Option<&[u8]>,
    limit: Duration,
) -> io::Result<Captured> {
    let stdin = match input {
        Some(input) => {
            let mut file = tempfile::tempfile()?;
            file.write_all(input)?;
            file.rewind()?;
            Stdio::from(file)
        }
        None => Stdio::null(),
    };
    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    command
        .stdin(stdin)
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?);
    Ok(match run_within(command, limit)? {
        Finished::TimedOut => Captured::TimedOut,
        Finished::Exited(status) => Captured::Exited(Output {
            status,
            stdout: read_back(stdout)?,
            stderr: read_back(stderr)?,
        }),
    })
}

/// What a command wrote to `file`.
fn read_back(mut file: File) -> io::Result<Vec<u8>> {
    let mut written = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut written)?;
    Ok(written)
}

/// Kills the process group `child` leads. The child has not been waited for, so its id still
/// names that group and no other.
fn kill_group(child: &Child) -> io::Result<()> {
    match killpg(Pid::from_raw(leader(child)), Signal::SIGKILL) {
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        Err(errno) => Err(io::Error::from(errno)),
    }
}

/// The id of the process `child` is, which leads its own process group.
fn leader(child: &Child) -> i32 {
    i32::try_from(child.id()).expect("a process id fits in pid_t")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_past_its_limit_is_killed_with_what_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let finished = run_within(
            Command::new("sh")
                .args(["-c", "sleep 30 & echo $! > started; sleep 30"])
                .current_dir(dir.path()),
            Duration::from_millis(500),
        )
        .unwrap();
        assert_eq!(finished, Finished::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));

        let background: i32 = std::fs::read_to_string(dir.path().join("started"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let gone = (0..100).any(|_| {
            let exists = nix::sys::signal::kill(Pid::from_raw(background), None).is_ok();
            if exists {
                thread::sleep(Duration::from_millis(50));
            }
            !exists
        });
        assert!(
            gone,
            "process {background}, started in the background, still runs"
        );
    }

    #[test]
    fn a_command_within_its_limit_reports_its_exit() {
        let Finished::Exited(status) = run_within(
            Command::new("sh").args(["-c", "exit 3"]),
            Duration::from_secs(5),
        )
        .unwrap() else {
            panic!("the command timed out");
        };
        assert_eq!(status.code(), Some(3));
    }

    #[test]
    fn a_command_is_answered_as_it_exits() {
        let timed = |run: &mut dyn FnMut()| {
            let started = Instant::now();
            for _ in 0..20 {
                run();
            }
            started.elapsed()
        };
        let waited = timed(&mut || assert!(Command::new("true").status().unwrap().success()));
        let bounded = timed(&mut || {
            let finished = run_within(&mut Command::new("true"), Duration::from_secs(5)).unwrap();
            assert!(matches!(finished, Finished::Exited(status) if status.success()));
        });
        // Each run within a limit costs well under 25 ms more than waiting for it outright.
        assert!(
            bounded < waited + Duration::from_millis(20 * 25),
            "{bounded:?} against {waited:?}"
        );
    }

    #[test]
    fn a_command_reads_its_input_and_writes_more_than_a_pipe_holds() {
        let Captured::Exited(output) = output_within(
            Command::new("sh").args(["-c", "cat; head -c 200000 /dev/zero; echo oops >&2"]),
            Some(b"given\n"),
            Duration::from_secs(10),
        )
        .unwrap() else {
            panic!("the command timed out");
        };
        assert!(output.status.success());
        assert!(output.stdout.starts_with(b"given\n"));
        assert_eq!(output.stdout.len(), 6 + 200_000);
        assert_eq!(output.stderr, b"oops\n");
    }
}
