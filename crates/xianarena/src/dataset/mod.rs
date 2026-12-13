//! Standardized 10v10 combat decision trajectory dataset module.
//!
//! Provides versioned dual-perspective state schemas (Omniscient CTDE Critic + zero-leakage
//! Fog-of-War Policy view), joint 10-unit actions, complete authoritative legal action masks,
//! tactical attribution & value targets, and compact JSONL / framed Bincode shard codecs.

pub mod ingest;
pub mod mining;
pub mod recorder;
pub mod schema;
