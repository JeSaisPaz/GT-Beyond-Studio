//! The lock around the helper. It reads a stranger's file, so it gets no network, no files and
//! no new programs: it can only talk to the program that started it over its two pipes.
//!
//! Linux: Landlock takes the file system and TCP away (kernel 5.13 and later), a seccomp filter
//! allows only the few system calls a converter needs, resource limits bound memory and time.
//! Windows: AppContainer (no capabilities: no network, none of the user's files) and a job object.
//! What could not be set up is said in [`Confinement`], and from there in the report.

use std::io::{Read, Write};

/// What the helper is actually kept away from.
#[derive(Debug, Clone, Copy)]
pub struct Confinement {
    pub files: bool,
    pub network: bool,
}

/// How the helper process ended, when it gave no answer.
#[derive(Debug, PartialEq)]
pub(crate) enum Ended {
    OutOfTime,
    Other,
}

pub(crate) type Pipes = (Box<dyn Write + Send>, Box<dyn Read + Send>);

#[cfg(unix)]
pub use unix::lock;
#[cfg(unix)]
pub(crate) use unix::{ATTEMPTS, spawn};
#[cfg(windows)]
pub use windows::lock;
#[cfg(windows)]
pub(crate) use windows::{ATTEMPTS, spawn};

#[cfg(unix)]
mod unix {
    use std::process::{Child as Process, Command, Stdio};

    use super::{Confinement, Ended, Pipes};
    use crate::Limits;

    pub(crate) const ATTEMPTS: [bool; 1] = [true];

    pub(crate) struct Child(Process);

    pub(crate) fn spawn(_locked: bool, limits: Limits) -> std::io::Result<Child> {
        let program = std::env::current_exe()?;
        Command::new(program)
            .arg("import-helper")
            .arg(limits.memory.to_string())
            .arg(limits.time.as_secs().max(1).to_string())
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map(Child)
    }

    impl Child {
        pub(crate) fn pipes(&mut self) -> Pipes {
            let input = self.0.stdin.take().expect("piped");
            let output = self.0.stdout.take().expect("piped");
            (Box::new(input), Box::new(output))
        }

        pub(crate) fn kill(&mut self) {
            let _ = self.0.kill();
        }

        pub(crate) fn wait(&mut self) -> Ended {
            use std::os::unix::process::ExitStatusExt;
            let signal = self.0.wait().ok().and_then(|s| s.signal());
            if signal == Some(libc::SIGXCPU) {
                Ended::OutOfTime
            } else {
                Ended::Other
            }
        }
    }

    /// Lock this process in. Call it while it has one thread and before it reads anything foreign.
    pub fn lock(memory: u64, cpu_seconds: u64) -> Confinement {
        limit(libc::RLIMIT_AS, memory.saturating_add(mapped()));
        limit(libc::RLIMIT_CPU, cpu_seconds);
        limit(libc::RLIMIT_CORE, 0);
        limit(libc::RLIMIT_FSIZE, 0);
        #[cfg(target_os = "linux")]
        {
            linux::lock()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Confinement {
                files: false,
                network: false,
            }
        }
    }

    /// What the program itself has mapped: with the window's libraries that is a lot, and the
    /// limit is for the work on top of it.
    fn mapped() -> u64 {
        let pages = std::fs::read_to_string("/proc/self/statm").ok();
        let pages = pages
            .and_then(|s| s.split(' ').next()?.parse::<u64>().ok())
            .unwrap_or(0);
        // SAFETY: sysconf only reads a number.
        let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        pages.saturating_mul(u64::try_from(size).unwrap_or(4096))
    }

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    type Resource = libc::__rlimit_resource_t;
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    type Resource = libc::c_int;

    fn limit(what: Resource, value: u64) {
        let value = value as libc::rlim_t;
        let limit = libc::rlimit {
            rlim_cur: value,
            rlim_max: value,
        };
        // SAFETY: `limit` is a valid rlimit that lives across the call.
        unsafe { libc::setrlimit(what, &limit) };
    }

    #[cfg(target_os = "linux")]
    mod linux {
        use std::mem::size_of;

        use super::Confinement;

        /// `struct landlock_ruleset_attr`.
        #[repr(C)]
        struct Ruleset {
            handled_access_fs: u64,
            handled_access_net: u64,
            scoped: u64,
        }

        pub(super) fn lock() -> Confinement {
            // SAFETY: prctl with integer arguments only.
            unsafe {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                libc::prctl(libc::PR_SET_DUMPABLE, 0);
                libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
                // Nothing that the program had open reaches the helper, only its two pipes.
                libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32);
            }
            let files = landlock();
            let filtered = seccomp();
            Confinement {
                files: files || filtered,
                network: filtered,
            }
        }

        /// A rule set with every right handled and no rule: no file can be opened or made.
        fn landlock() -> bool {
            const VERSION: u32 = 1;
            // SAFETY: with the version flag the call reads no memory.
            let abi = unsafe {
                libc::syscall(
                    libc::SYS_landlock_create_ruleset,
                    std::ptr::null::<Ruleset>(),
                    0usize,
                    VERSION,
                )
            };
            if abi < 1 {
                return false;
            }
            let fs_bits = match abi {
                1 => 13,
                2 => 14,
                3 | 4 => 15,
                _ => 16,
            };
            let ruleset = Ruleset {
                handled_access_fs: (1 << fs_bits) - 1,
                // TCP bind and connect.
                handled_access_net: if abi >= 4 { 3 } else { 0 },
                // Abstract Unix sockets and signals to other processes.
                scoped: if abi >= 6 { 3 } else { 0 },
            };
            // SAFETY: `ruleset` lives across the call and the size is its own; newer fields that
            // an older kernel does not know are zero, which it accepts.
            unsafe {
                let fd = libc::syscall(
                    libc::SYS_landlock_create_ruleset,
                    &ruleset,
                    size_of::<Ruleset>(),
                    0u32,
                );
                if fd < 0 {
                    return false;
                }
                let done = libc::syscall(libc::SYS_landlock_restrict_self, fd, 0u32) == 0;
                libc::close(fd as i32);
                done
            }
        }

        /// Allow what reading from a pipe, allocating memory and ending need; all else fails
        /// with "not permitted".
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        fn seccomp() -> bool {
            #[cfg(target_arch = "x86_64")]
            const ARCH: u32 = 0xC000_003E;
            #[cfg(target_arch = "aarch64")]
            const ARCH: u32 = 0xC000_00B7;
            const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
            const EQUAL: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
            const RETURN: u16 = (libc::BPF_RET | libc::BPF_K) as u16;
            // Offsets in `struct seccomp_data`.
            const NUMBER: u32 = 0;
            const ARCHITECTURE: u32 = 4;
            const FIRST_ARGUMENT: u32 = 16;

            let op = |code, k, jt, jf| libc::sock_filter { code, jt, jf, k };
            let deny = op(RETURN, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32, 0, 0);
            let allow = op(RETURN, libc::SECCOMP_RET_ALLOW, 0, 0);
            let allowed = [
                libc::SYS_read,
                libc::SYS_write,
                libc::SYS_readv,
                libc::SYS_writev,
                libc::SYS_close,
                libc::SYS_fstat,
                libc::SYS_lseek,
                libc::SYS_mmap,
                libc::SYS_mprotect,
                libc::SYS_munmap,
                libc::SYS_mremap,
                libc::SYS_madvise,
                libc::SYS_brk,
                libc::SYS_futex,
                libc::SYS_sched_yield,
                libc::SYS_sched_getaffinity,
                libc::SYS_getrandom,
                libc::SYS_clock_gettime,
                libc::SYS_nanosleep,
                libc::SYS_clock_nanosleep,
                libc::SYS_restart_syscall,
                libc::SYS_rt_sigaction,
                libc::SYS_rt_sigprocmask,
                libc::SYS_rt_sigreturn,
                libc::SYS_sigaltstack,
                libc::SYS_getpid,
                libc::SYS_gettid,
                libc::SYS_exit,
                libc::SYS_exit_group,
                #[cfg(target_arch = "x86_64")]
                libc::SYS_poll,
            ];
            let mut filter = vec![
                op(LOAD, ARCHITECTURE, 0, 0),
                op(EQUAL, ARCH, 1, 0),
                op(RETURN, libc::SECCOMP_RET_KILL_PROCESS, 0, 0),
                op(LOAD, NUMBER, 0, 0),
            ];
            for number in allowed {
                filter.extend([op(EQUAL, number as u32, 0, 1), allow]);
            }
            // `abort` signals its own thread; no other process may be signalled.
            // SAFETY: getpid cannot fail.
            let own = unsafe { libc::getpid() } as u32;
            filter.extend([
                op(EQUAL, libc::SYS_tgkill as u32, 0, 3),
                op(LOAD, FIRST_ARGUMENT, 0, 0),
                op(EQUAL, own, 0, 1),
                allow,
                deny,
            ]);
            let program = libc::sock_fprog {
                len: filter.len() as u16,
                filter: filter.as_mut_ptr(),
            };
            // SAFETY: `program` points at `filter`, which lives across the call.
            let done = unsafe {
                libc::syscall(
                    libc::SYS_seccomp,
                    libc::SECCOMP_SET_MODE_FILTER,
                    libc::SECCOMP_FILTER_FLAG_TSYNC,
                    &program,
                )
            };
            done == 0
        }

        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        fn seccomp() -> bool {
            false
        }
    }
}

#[cfg(windows)]
mod windows;
