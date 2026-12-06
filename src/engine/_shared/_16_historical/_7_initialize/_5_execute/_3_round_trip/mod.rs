use super::*;

const WHIRLPOOL: &str = "whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc";
const TOKEN: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
const SYSTEM: &str = "11111111111111111111111111111111";

mod _0_packet;
pub(super) use _0_packet::OrcaPlan;
pub use _0_packet::OrcaRoundTrip;
mod _1_accounts;
use _1_accounts::{assert_pool, token_amount};
mod _2_run;
pub(super) use _2_run::{run, send};

fn discriminator(name: &[u8]) -> [u8; 8] {
    use sha2::{Digest as _, Sha256};
    let mut prefix = [0; 8];
    prefix.copy_from_slice(&Sha256::digest(name)[..8]);
    prefix
}

fn buy_credit(before: u64, after: u64) -> Option<u64> {
    after.checked_sub(before).filter(|amount| *amount > 0)
}

#[cfg(test)]
mod tests;
