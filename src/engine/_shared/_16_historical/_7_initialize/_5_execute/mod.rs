use super::super::{SessionCommand, SessionHydration, SessionInput, VerifiedSession};
use super::*;
use crate::shared::runtime::{file_sha256, protocol_error, WorkerLimits, WorkerTransport};
use crate::{
    _1_resolve_runtime::load_catalog,
    _5_finalize::{job, write_json},
};
use std::{path::PathBuf, time::Instant};
use svm_replay_protocol::{WhatIf, WhatIfMode};
mod _0_scope;
#[cfg(test)]
use _0_scope::MAX_BATCH;
use _0_scope::{batch_scope, variant_scope};
mod _1_run;
pub use _1_run::{execute, execute_batch, execute_round_trip, execute_slot_start};
mod _2_variant;
use _2_variant::{run_variant, VariantMode};

#[cfg(test)]
mod tests;

mod _3_round_trip;

pub use _3_round_trip::OrcaRoundTrip;
