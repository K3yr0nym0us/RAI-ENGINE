//! Ties a spawned process tree to the editor's lifetime, so it dies however
//! the editor ends (normal exit, `process::exit`, panic, crash or kill).
//!
//! - Windows: a Job Object with `KILL_ON_JOB_CLOSE`. The editor owns the only
//!   handle, which the kernel closes when the process goes away.
//! - Linux: the child leads its own process group and a watchdog shell, blocked
//!   on a pipe only the editor writes to, kills that group on EOF.
//!   `PR_SET_PDEATHSIG` is not usable here: it follows the spawning *thread*
//!   (our start thread is short-lived) and does not reach descendants.

use std::{
    io,
    process::{Child, Command},
};

#[cfg(windows)]
pub(super) use windows_impl::{ProcessTreeGuard, spawn_tied};

#[cfg(not(windows))]
pub(super) use unix_impl::{ProcessTreeGuard, spawn_tied};

#[cfg(windows)]
mod windows_impl {
    use std::os::windows::{
        io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
        process::CommandExt as _,
    };

    use windows::Win32::{
        Foundation::HANDLE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
        },
    };

    use super::{Child, Command, io};

    /// Dropping it terminates every process still in the job.
    pub(crate) struct ProcessTreeGuard {
        _job: OwnedHandle,
    }

    /// Spawns `command` without a console window, inside a kill-on-close job.
    /// The child starts suspended so it cannot create a descendant before it
    /// belongs to the job. Overwrites the command's creation flags.
    pub(crate) fn spawn_tied(command: &mut Command) -> io::Result<(Child, ProcessTreeGuard)> {
        let job = create_job()?;
        command.creation_flags(
            rai_engine_core::platform::no_window_creation_flags() | CREATE_SUSPENDED.0,
        );
        let mut child = command.spawn()?;
        // SAFETY: both handles are open and owned for the duration of the call.
        let assigned = unsafe {
            AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))
        }
        .map_err(io::Error::from)
        .and_then(|()| resume(child.id()));
        if let Err(error) = assigned {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok((child, ProcessTreeGuard { _job: job }))
    }

    fn create_job() -> io::Result<OwnedHandle> {
        // SAFETY: no security attributes (the handle is not inheritable, so no
        // child can keep the job alive) and no name.
        let handle = unsafe { CreateJobObjectW(None, None) }?;
        // SAFETY: `handle` is a new, valid handle that nothing else owns.
        let job = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the pointer and length describe `limits`, the structure that
        // this information class expects, alive for the whole call.
        unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        }?;
        Ok(job)
    }

    /// Resumes the threads of a process spawned suspended (`std` does not
    /// expose the main thread handle on stable).
    fn resume(pid: u32) -> io::Result<()> {
        // SAFETY: plain snapshot request without pointer arguments.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }?;
        // SAFETY: a successful snapshot is a new handle that nothing else owns.
        let _owner = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut resumed = false;
        // SAFETY: `snapshot` is open and `entry` has `dwSize` initialised.
        let mut next = unsafe { Thread32First(snapshot, &mut entry) };
        while next.is_ok() {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: no pointer arguments; failure is returned.
                let thread =
                    unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID) }?;
                // SAFETY: a successful open is a new handle that nothing else owns.
                let _thread_owner = unsafe { OwnedHandle::from_raw_handle(thread.0) };
                // SAFETY: `thread` is open with suspend/resume access.
                if unsafe { ResumeThread(thread) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }
                resumed = true;
            }
            // SAFETY: same invariants as `Thread32First`.
            next = unsafe { Thread32Next(snapshot, &mut entry) };
        }
        if resumed {
            Ok(())
        } else {
            Err(io::Error::other("no thread to resume in the child process"))
        }
    }
}

#[cfg(not(windows))]
mod unix_impl {
    use std::{os::unix::process::CommandExt as _, process::Stdio};

    use super::{Child, Command, io};

    /// Dropping it kills every process still in the child's group.
    pub(crate) struct ProcessTreeGuard {
        watchdog: Child,
    }

    impl Drop for ProcessTreeGuard {
        fn drop(&mut self) {
            drop(self.watchdog.stdin.take());
            let _ = self.watchdog.wait();
        }
    }

    /// Spawns `command` as the leader of a new process group watched by a
    /// shell that outlives the editor just long enough to kill that group.
    pub(crate) fn spawn_tied(command: &mut Command) -> io::Result<(Child, ProcessTreeGuard)> {
        let mut child = command.process_group(0).spawn()?;
        // Its own group too: a terminal Ctrl+C must not take the watchdog.
        let watchdog = Command::new("/bin/sh")
            .args([
                "-c",
                "cat >/dev/null; kill -s KILL -- \"-$1\" 2>/dev/null",
                "rai-watchdog",
                &child.id().to_string(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        match watchdog {
            Ok(watchdog) => Ok((child, ProcessTreeGuard { watchdog })),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};

    use super::spawn_tied;

    /// A parent shell plus a long-running grandchild.
    fn dummy_tree() -> Command {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", "ping -n 60 127.0.0.1"]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "sleep 60; true"]);
            command
        };
        command.stdin(Stdio::null()).stdout(Stdio::null());
        command
    }

    fn wait_for<T>(mut probe: impl FnMut(&System) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut system = System::new();
        while Instant::now() < deadline {
            system.refresh_processes(ProcessesToUpdate::All, true);
            if let Some(value) = probe(&system) {
                return Some(value);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    fn gone(system: &System, pid: Pid) -> Option<()> {
        system
            .process(pid)
            .is_none_or(|process| process.status() == ProcessStatus::Zombie)
            .then_some(())
    }

    #[test]
    fn dropping_the_guard_kills_the_child_and_its_descendants() {
        let (mut child, guard) = spawn_tied(&mut dummy_tree()).expect("spawn");
        let parent = Pid::from_u32(child.id());
        let grandchild = wait_for(|system| {
            system
                .processes()
                .iter()
                .find(|(_, process)| {
                    process.parent() == Some(parent)
                        && ["ping.exe", "sleep"]
                            .iter()
                            .any(|name| process.name().eq_ignore_ascii_case(name))
                })
                .map(|(pid, _)| *pid)
        });
        drop(guard);
        let exited = wait_for(|_| child.try_wait().ok().flatten());
        let _ = child.kill();
        assert!(exited.is_some(), "child survived the guard");
        let grandchild = grandchild.expect("grandchild never started");
        assert!(
            wait_for(|system| gone(system, grandchild)).is_some(),
            "grandchild survived the guard"
        );
    }
}
