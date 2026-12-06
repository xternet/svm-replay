//! Native acceptance of TxLab historical evidence.
use super::*;

pub(super) const GENESIS: &str = "5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d";
pub(super) const PROVENANCE: &str = "txlab-history-rpc-provenance/v1";
const SCHEMA: &str = "txlab-history/v1";
const NETWORK: &str = "mainnet-beta";

mod _0_query;
mod _1_response;
pub(super) use _0_query::{holder_params, query};
pub(super) use _1_response::{decode, holder_slot};

#[cfg(test)]
mod tests;
