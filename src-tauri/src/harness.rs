//! Switches for the test harness: the native smoke, the load runs and the
//! integration tests point Branch Desk at stand-ins (fake `adb`/`simctl`, a
//! temp data dir, a throw-away Keychain service, smoke queues) through
//! `BRANCHDESK_*` / `FAKE_*` environment variables.
//!
//! Those variables are read only when the crate is built with the
//! `test-harness` cargo feature (off by default). A release build without it
//! sees none of them: `var_os`/`var` answer "not set", so the app finds
//! adb, Xcode, git, its data dir and its Keychain items the normal way.
//! `pnpm test`, `pnpm smoke` and `pnpm load` turn the feature on;
//! `scripts/release-check.mjs` checks a packaged `.app` was built without it.

use std::ffi::OsString;

/// Whether this build reads test-harness variables.
pub const ENABLED: bool = cfg!(feature = "test-harness");

/// Marker compiled into harness builds only; the release check looks for it.
#[cfg(feature = "test-harness")]
#[used]
#[unsafe(no_mangle)]
pub static BRANCHDESK_TEST_HARNESS_BUILD: [u8; 33] = *b"BRANCHDESK_TEST_HARNESS_BUILD=on\0";

/// `std::env::var_os` for a test-harness variable; always `None` without the feature.
pub fn var_os(name: &str) -> Option<OsString> {
    if ENABLED {
        std::env::var_os(name)
    } else {
        let _ = name;
        None
    }
}

/// `std::env::var` for a test-harness variable; always "not present" without the feature.
pub fn var(name: &str) -> Result<String, std::env::VarError> {
    if ENABLED {
        std::env::var(name)
    } else {
        let _ = name;
        Err(std::env::VarError::NotPresent)
    }
}

#[cfg(test)]
mod tests {
    // Run both ways: `cargo test --lib harness` (release behaviour) and
    // `cargo test --lib --features test-harness harness` (pnpm test).
    const NAME: &str = "BRANCHDESK_HARNESS_UNIT_PROBE";

    #[test]
    fn reads_harness_variables_only_with_the_feature() {
        // SAFETY: only this test touches this variable name.
        unsafe { std::env::set_var(NAME, "/tmp/stub-marker") };
        let got = super::var_os(NAME);
        let got_str = super::var(NAME).ok();
        unsafe { std::env::remove_var(NAME) };
        if cfg!(feature = "test-harness") {
            assert_eq!(
                got.as_deref(),
                Some(std::ffi::OsStr::new("/tmp/stub-marker"))
            );
            assert_eq!(got_str.as_deref(), Some("/tmp/stub-marker"));
        } else {
            assert_eq!(
                got, None,
                "a release build must not see test-harness variables"
            );
            assert_eq!(got_str, None);
        }
    }
}
