//! Exercise the ordinary library, substituting a trap before any store can open.
#![cfg(all(test, windows))]
use ibis_os::secrets::{self, SecretError};
use keyring::credential::{Credential, CredentialBuilderApi};
use std::process::Command;

struct Trap;
impl CredentialBuilderApi for Trap {
    #[allow(clippy::panic, reason = "the trap must fail if the system password store is opened")]
    fn build(&self, _: Option<&str>, _: &str, _: &str) -> keyring::Result<Box<Credential>> {
        panic!("test profile opened the system password store")
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[test]
fn isolated() {
    if std::env::var_os("IBIS_TRAP_CHILD").is_none() {
        for mode in ["1", "shots"] {
            assert!(
                Command::new(std::env::current_exe().unwrap())
                    .env("IBIS_TRAP_CHILD", "1")
                    .env("IBIS_TEST_PROFILE", mode)
                    .env("IBIS_TEST_ROOT", "relative")
                    .env("IBIS_CONFIG_DIR", "relative/config")
                    .status()
                    .unwrap()
                    .success()
            );
        }
        return;
    }
    keyring::set_default_credential_builder(Box::new(Trap));
    let account = secrets::ibis("invented");
    assert_eq!(secrets::read(account), Ok(None));
    assert_eq!(secrets::write(account, "invented"), Err(SecretError::Unavailable));
    assert_eq!(secrets::delete(account), Err(SecretError::Unavailable));
    assert!(ibis_os::paths::config_dir().is_none());
}
