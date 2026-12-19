//! Everything the window can call (`invoke` in src/lib/backend.ts), grouped by the page or feature that uses it.
//! `run()` in lib.rs registers them all.

pub mod app;
pub mod apps;
pub mod check;
pub mod dlss;
pub mod history;
pub mod recording;
pub mod tuning;
