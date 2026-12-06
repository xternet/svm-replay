use super::*;
mod _0_implementation;
pub(super) use _0_implementation::{initialization_from_block, raw_block};
pub use _0_implementation::{
    prepare, prepare_after_slot_with_registry, prepare_initialization_with_registry,
    prepare_with_registry,
};

#[cfg(test)]
mod tests;
