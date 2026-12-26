//! zm-api side of the zm-next worker integration.
//!
//! * [`detail`] — typed views over the EVENT `json_detail` JSON payloads.
//! * [`graph`] — validation for the stored processing plugin graph.
//! * [`ingest`] — maps decoded monitor EVENTs onto Events/Frames rows.
//! * [`models`] — the model files a stored graph may load.
//! * [`ondemand`] — snapshot / describe a monitor now via worker commands.
//! * [`pipeline`] — generates/composes a worker pipeline JSON from a monitor,
//!   its zones, and (when present) its stored processing graph.

pub mod control;
pub mod detail;
pub mod graph;
pub mod ingest;
pub mod models;
pub mod ondemand;
pub mod pipeline;
pub mod secrets;

pub use ingest::EventIngestor;
pub use pipeline::generate_pipeline;
