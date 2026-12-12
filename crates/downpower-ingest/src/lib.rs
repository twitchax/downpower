//! Everything between a source and the database: the polite NRC fetcher, EIA's `NUC_STATUS` and EIA-923 zips, the
//! raw store that keeps every fetched page as the record (DESIGN.md Decisions 10, 11 and 15), the
//! page parsers, the unit spine, and the ledger they build. There is no database here, since the server owns that, so these tests stay fast.

pub mod attribution;
pub mod cannabis;
pub mod capacity;
pub mod chunks;
pub mod cooling;
pub mod eia;
pub mod eia923;
pub mod environment;
pub mod episodes;
pub mod events;
pub mod facilities;
pub mod fetch;
pub mod ffd;
pub mod ledger;
pub mod nrc;
pub mod raw;
pub mod scram_dataset;
pub mod scrams;
pub mod shortfall;
pub mod status;
pub mod tags;
pub mod trends;
pub mod triggers;
pub mod units;
pub mod xref;

/// The house result alias.
pub type Res<T> = anyhow::Result<T>;

/// A result with nothing in it.
pub type Void = Res<()>;
