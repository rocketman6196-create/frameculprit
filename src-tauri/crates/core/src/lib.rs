//! Platform-independent FrameCulprit logic.
//!
//! Everything in here is pure: the Windows collectors in the app crate gather raw numbers, and this crate
//! turns them into the [`model::Snapshot`] the UI renders. Keeping it free of OS calls means every rule can be
//! unit-tested with recorded data.

pub mod activity;
pub mod alerts;
pub mod apps;
pub mod bottleneck;
pub mod clips;
pub mod cpu;
pub mod csv;
pub mod diagnostics;
pub mod dlss;
pub mod drives;
pub mod footprint;
pub mod framegen;
pub mod frames;
pub mod games;
pub mod hotkey;
pub mod insights;
pub mod limiter;
pub mod links;
pub mod model;
pub mod net;
pub mod overlay;
pub mod presentmon;
pub mod profile;
pub mod protocol;
pub mod ram;
pub mod recordings;
pub mod session;
pub mod settings;
pub mod setup;
pub mod snapshot;
pub mod startup;
pub mod store;
pub mod stutter_match;
pub mod thermal;
pub mod timeline;
pub mod tuning;
pub mod update;
pub mod widget;
