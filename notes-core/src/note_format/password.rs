//! The password block and its key (8.2).

use zeroize::Zeroizing;

use crate::pq::{wiped_pw_key, PwCost};

/// `salt 16 || t 1 || m 1 || p 1`.
pub(super) const PASSWORD_BLOCK_LEN: usize = SALT_LEN + 3;
pub(super) const SALT_LEN: usize = 16;

/// What one try of a password costs. There are only values that a reader
/// accepts, so Argon2 never runs with others.
#[derive(Clone, Copy)]
pub(super) struct Costs {
    passes: u8,
    /// The memory is 2 to the power of this, in KiB.
    memory: u8,
}

impl Costs {
    pub(super) fn from_bytes(bytes: [u8; 3]) -> Option<Self> {
        match bytes {
            [passes @ 1..=16, memory @ 10..=18, 1] => Some(Costs { passes, memory }),
            _ => None,
        }
    }

    /// The costs a writer uses. `None` if a preset is ever raised above what
    /// readers accept.
    pub(super) fn of_preset(preset: PwCost) -> Option<Self> {
        let (passes, memory, lanes) = preset.params();
        Self::from_bytes([passes.try_into().ok()?, memory, lanes.try_into().ok()?])
    }
}

/// The block as it stands in a record. Nothing in it is secret.
pub(super) struct PasswordBlock {
    pub(super) salt: [u8; SALT_LEN],
    pub(super) costs: Costs,
}

impl PasswordBlock {
    /// `None` if the costs are not allowed.
    pub(super) fn from_bytes(bytes: &[u8; PASSWORD_BLOCK_LEN]) -> Option<Self> {
        let (salt, costs) = bytes.split_first_chunk()?;
        Some(PasswordBlock {
            salt: *salt,
            costs: Costs::from_bytes(costs.try_into().ok()?)?,
        })
    }

    pub(super) fn to_bytes(&self) -> [u8; PASSWORD_BLOCK_LEN] {
        let mut bytes = [0; PASSWORD_BLOCK_LEN];
        bytes[..SALT_LEN].copy_from_slice(&self.salt);
        bytes[SALT_LEN..].copy_from_slice(&[self.costs.passes, self.costs.memory, 1]);
        bytes
    }

    /// `pw_key`. `None` if there is not enough memory: with these costs
    /// nothing else fails.
    pub(super) fn key(&self, password: &str) -> Option<Zeroizing<[u8; 32]>> {
        #[cfg(test)]
        ARGON2_RUNS.set(ARGON2_RUNS.get() + 1);
        let Costs { passes, memory } = self.costs;
        wiped_pw_key(password, &self.salt, passes.into(), memory, 1).ok()
    }
}

#[cfg(test)]
thread_local! {
    /// How often this test asked for a password key.
    pub(super) static ARGON2_RUNS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}
