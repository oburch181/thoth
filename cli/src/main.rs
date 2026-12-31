mod commands;
mod db;
mod models;
mod pdf;
mod search;

use anyhow::Result;
use clap::{Parser, Subcommand};

use commands::analysis::AnalysisCommand;
use commands::change::ChangeCommand;
use commands::db::DbCommand;
use commands::library::LibraryCommand;
use commands::paper::PaperCommand;
use commands::question::QuestionCommand;
use commands::report::ReportCommand;
use commands::search::SearchArgs;
use commands::topic::TopicCommand;

#[derive(Debug, Parser)]
#[command(name = "thoth", about = "Local-first academic research pipeline CLI")]
struct Cli {
    #[command(subcommand)]
    command: TopLevelCommand,
}

#[derive(Debug, Subcommand)]
enum TopLevelCommand {
    /// Database management commands
    Db {
        #[command(subcommand)]
        command: DbCommand,
    },
    /// Manage research topics
    Topic {
        #[command(subcommand)]
        command: TopicCommand,
    },
    /// Manage research questions
    Question {
        #[command(subcommand)]
        command: QuestionCommand,
    },
    /// Search academic literature sources
    Search(SearchArgs),
    /// Manage papers and PDF conversion
    Paper {
        #[command(subcommand)]
        command: PaperCommand,
    },
    /// Manage structured paper analyses
    Analysis {
        #[command(subcommand)]
        command: AnalysisCommand,
    },
    /// Manage final synthesis reports
    Report {
        #[command(subcommand)]
        command: ReportCommand,
    },
    /// Search existing research stored in PostgreSQL
    Library {
        #[command(subcommand)]
        command: LibraryCommand,
    },
    /// Log and inspect research change entries
    Change {
        #[command(subcommand)]
        command: ChangeCommand,
    },
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        TopLevelCommand::Db { command } => commands::db::run(command).await,
        TopLevelCommand::Topic { command } => commands::topic::run(command).await,
        TopLevelCommand::Question { command } => commands::question::run(command).await,
        TopLevelCommand::Search(args) => commands::search::run(args).await,
        TopLevelCommand::Paper { command } => commands::paper::run(command).await,
        TopLevelCommand::Analysis { command } => commands::analysis::run(command).await,
        TopLevelCommand::Report { command } => commands::report::run(command).await,
        TopLevelCommand::Library { command } => commands::library::run(command).await,
        TopLevelCommand::Change { command } => commands::change::run(command).await,
    }
}
