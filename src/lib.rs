//! Shared application services for snout's command-line, terminal, and native desktop frontends.

pub mod api;
pub mod application;
pub mod cli;
pub mod config;
pub mod custom;
pub mod deployer;
pub mod feedback;
pub mod fileutil;
pub mod i18n;
pub mod report;
pub mod self_update;
pub mod skin;
pub mod types;
pub mod updater;

#[cfg(feature = "tui")]
mod ui;
