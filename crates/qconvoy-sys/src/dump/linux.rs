//! Linux: no core file, and not dumpable, which also stops a `core_pattern`
//! pipe handler such as systemd-coredump (unless `fs.suid_dumpable` is 2) and
//! a same-user `ptrace` attach.

use std::io;

use rustix::process::{DumpableBehavior, Resource, Rlimit, set_dumpable_behavior, setrlimit};

pub struct Linux;

impl super::CoreDumps for Linux {
    fn disable(&self) -> io::Result<()> {
        let limit = setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )
        .map_err(|e| io::Error::other(format!("setrlimit RLIMIT_CORE: {e}")));
        let dumpable = set_dumpable_behavior(DumpableBehavior::NotDumpable)
            .map_err(|e| io::Error::other(format!("prctl PR_SET_DUMPABLE: {e}")));
        limit.and(dumpable)
    }
}

#[cfg(test)]
mod tests {
    use rustix::process::{DumpableBehavior, Resource, dumpable_behavior, getrlimit};

    use crate::dump::core_dumps;

    #[test]
    fn disable_sets_the_core_limit_to_zero_and_clears_dumpable() {
        core_dumps().disable().unwrap();
        let limit = getrlimit(Resource::Core);
        assert_eq!((limit.current, limit.maximum), (Some(0), Some(0)));
        assert_eq!(dumpable_behavior().unwrap(), DumpableBehavior::NotDumpable);
        let limits = std::fs::read_to_string("/proc/self/limits").unwrap();
        let core = limits
            .lines()
            .find(|l| l.starts_with("Max core file size"))
            .unwrap();
        let fields: Vec<&str> = core.split_whitespace().collect();
        assert_eq!(fields[4..6], ["0", "0"], "{core}");
    }
}
