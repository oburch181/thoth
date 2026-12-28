use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use clap::Subcommand;
use tokio::fs;
use uuid::Uuid;

use crate::commands::print_json;
use crate::db;
use crate::models::{PaperAnalysis, PaperAnalysisInput};

#[derive(Debug, Subcommand)]
pub enum AnalysisCommand {
    /// Save paper analysis JSON for a research question and mark the paper analyzed
    Save {
        #[arg(long)]
        question_id: Uuid,
        #[arg(long)]
        paper_id: Uuid,
        #[arg(long)]
        file: PathBuf,
    },
}

pub async fn run(cmd: AnalysisCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        AnalysisCommand::Save {
            question_id,
            paper_id,
            file,
        } => {
            let contents = fs::read_to_string(&file)
                .await
                .with_context(|| format!("failed to read analysis file {}", file.display()))?;
            let input: PaperAnalysisInput = serde_json::from_str(&contents)
                .with_context(|| format!("failed to parse analysis JSON from {}", file.display()))?;

            let mut tx = pool.begin().await.context("failed to start transaction")?;

            let question_exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM research_questions WHERE id = $1)",
            )
            .bind(question_id)
            .fetch_one(&mut *tx)
            .await
            .context("failed to verify research question")?;
            if !question_exists {
                return Err(anyhow!("research question not found: {question_id}"));
            }

            let paper_exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM papers WHERE id = $1)")
                    .bind(paper_id)
                    .fetch_one(&mut *tx)
                    .await
                    .context("failed to verify paper")?;
            if !paper_exists {
                return Err(anyhow!("paper not found: {paper_id}"));
            }

            let analysis: PaperAnalysis = sqlx::query_as(
                r#"
                INSERT INTO paper_analyses (question_id, paper_id, summary, notes, citations)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (question_id, paper_id) DO UPDATE
                SET summary = EXCLUDED.summary,
                    notes = EXCLUDED.notes,
                    citations = EXCLUDED.citations
                RETURNING id, question_id, paper_id, summary, notes, citations, created_at
                "#,
            )
            .bind(question_id)
            .bind(paper_id)
            .bind(&input.summary)
            .bind(&input.notes)
            .bind(&input.citations)
            .fetch_one(&mut *tx)
            .await
            .context("failed to upsert paper analysis")?;

            sqlx::query(
                r#"
                INSERT INTO question_papers (question_id, paper_id, status)
                VALUES ($1, $2, 'analyzed')
                ON CONFLICT (question_id, paper_id) DO UPDATE
                SET status = 'analyzed',
                    updated_at = now()
                "#,
            )
            .bind(question_id)
            .bind(paper_id)
            .execute(&mut *tx)
            .await
            .context("failed to update question_papers status to analyzed")?;

            sqlx::query(
                r#"
                UPDATE research_questions
                SET status = 'analyzing'
                WHERE id = $1 AND status = 'open'
                "#,
            )
            .bind(question_id)
            .execute(&mut *tx)
            .await
            .context("failed to update question status to analyzing")?;

            tx.commit().await.context("failed to commit transaction")?;

            print_json(&analysis)
        }
    }
}
