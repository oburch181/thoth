use anyhow::Result;
use clap::Subcommand;

use crate::commands::print_json;
use crate::db;

#[derive(Debug, Subcommand)]
pub enum DbCommand {
    /// Run pending SQLx database migrations
    Migrate,
}

pub async fn run(cmd: DbCommand) -> Result<()> {
    match cmd {
        DbCommand::Migrate => {
            let pool = db::connect().await?;
            db::migrate(&pool).await?;
            print_json(&serde_json::json!({
                "status": "ok",
                "message": "migrations applied"
            }))
        }
    }
}
