//! macOS and other Unix: no core file.

use std::io;

use rustix::process::{Resource, Rlimit, setrlimit};

pub struct Unix;

impl super::CoreDumps for Unix {
    fn disable(&self) -> io::Result<()> {
        setrlimit(
            Resource::Core,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )
        .map_err(|e| io::Error::other(format!("setrlimit RLIMIT_CORE: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use rustix::process::{Resource, getrlimit};

    use crate::dump::core_dumps;

    #[test]
    fn disable_sets_the_core_limit_to_zero() {
        core_dumps().disable().unwrap();
        let limit = getrlimit(Resource::Core);
        assert_eq!((limit.current, limit.maximum), (Some(0), Some(0)));
    }
}
