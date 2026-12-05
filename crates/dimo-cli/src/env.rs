//! The [`Environment`] of the command line tool.
//!
//! IDs are sequential, so the same drawing and options give the same project file (rule 11).
//! Time is the system clock, or the fixed time of `SOURCE_DATE_EPOCH` (seconds since 1970, the
//! convention of reproducible builds) when it is set, so a scripted run can be repeated byte
//! for byte. The audit user is the operating system user, as in the desktop app (D-27).

use dimo_core::{Environment, FixedEnvironment, Timestamp};
use uuid::Uuid;

/// Sequential IDs, the system clock or `SOURCE_DATE_EPOCH`, the operating system user.
#[derive(Debug, Clone)]
pub struct CliEnvironment {
    ids: FixedEnvironment,
    fixed_time: Option<Timestamp>,
    user: String,
}

impl CliEnvironment {
    /// Reads `SOURCE_DATE_EPOCH` and the user name from the process environment.
    pub fn from_process() -> Self {
        let epoch = std::env::var("SOURCE_DATE_EPOCH").ok();
        Self::new(epoch.as_deref(), os_user_name())
    }

    /// `epoch` is the text of `SOURCE_DATE_EPOCH`; a value that is not a number of seconds is
    /// ignored.
    pub fn new(epoch: Option<&str>, user: String) -> Self {
        let fixed_time = epoch
            .and_then(|text| text.trim().parse::<u64>().ok())
            .and_then(|seconds| seconds.checked_mul(1000))
            .map(Timestamp::from_unix_millis);
        Self {
            ids: FixedEnvironment::new(),
            fixed_time,
            user,
        }
    }

    /// True if the time is fixed by `SOURCE_DATE_EPOCH`.
    pub fn is_reproducible(&self) -> bool {
        self.fixed_time.is_some()
    }
}

impl Environment for CliEnvironment {
    fn new_uuid(&mut self) -> Uuid {
        self.ids.new_uuid()
    }

    fn now(&mut self) -> Timestamp {
        self.fixed_time.clone().unwrap_or_else(|| {
            let millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
            Timestamp::from_unix_millis(millis)
        })
    }

    fn user_name(&self) -> String {
        self.user.clone()
    }
}

/// The login name from the environment: `USER` on macOS and Linux, `USERNAME` on Windows.
fn os_user_name() -> String {
    ["USER", "USERNAME", "LOGNAME"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|value| value.trim().to_owned())
        .find(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_sequential_and_time_can_be_fixed() {
        let mut env = CliEnvironment::new(Some("1791554601"), "anna".into());
        assert_ne!(env.new_uuid(), env.new_uuid());
        assert_eq!(env.now().as_str(), "2026-10-09T14:03:21.000Z");
        assert_eq!(env.now(), env.now());
        assert!(env.is_reproducible());
        assert_eq!(env.user_name(), "anna");
        let mut live = CliEnvironment::new(Some("soon"), "anna".into());
        assert!(!live.is_reproducible());
        assert!(live.now().as_str() > "2026-01-01");
    }
}
