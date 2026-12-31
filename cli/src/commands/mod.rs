pub mod analysis;
pub mod change;
pub mod db;
pub mod library;
pub mod paper;
pub mod question;
pub mod report;
pub mod search;
pub mod topic;

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Serialize;

pub fn print_json<T: Serialize>(value: &T) -> Result<()> {
    let json = serde_json::to_string_pretty(value).context("failed to serialize JSON output")?;
    println!("{json}");
    Ok(())
}

pub fn data_dir() -> PathBuf {
    dotenvy::dotenv().ok();
    let dir = std::env::var("THOTH_DATA_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "./data".to_string());
    PathBuf::from(dir)
}
