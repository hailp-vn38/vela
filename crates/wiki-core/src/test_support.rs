use std::time::{Duration, Instant};

use crate::{Vault, VaultError};

/// Waits briefly for the OS writer lock to become available after the previous owner exits.
/// A lock that remains held is still reported as a test failure at the caller's assertion.
pub(crate) fn wait_for_writer_lock(vault: &Vault) -> Result<bool, VaultError> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if vault.try_acquire_write()? {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
