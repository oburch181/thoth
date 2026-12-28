use anyhow::{Context, Result};
use clap::Subcommand;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::commands::print_json;
use crate::db;

#[derive(Debug, Subcommand)]
pub enum LibraryCommand {
    /// Search existing reports, paper analyses, and papers in the database
    Search {
        #[arg(long)]
        query: String,
        #[arg(long)]
        topic: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: i64,
    },
}

#[derive(Debug, Serialize, FromRow)]
struct ReportHit {
    question_id: Uuid,
    topic_slug: String,
    topic_name: String,
    question: String,
    report_path: String,
    snippet: String,
}

#[derive(Debug, Serialize, FromRow)]
struct AnalysisHit {
    question_id: Uuid,
    paper_id: Uuid,
    topic_slug: String,
    question: String,
    paper_title: String,
    published_year: Option<i32>,
    summary: String,
}

#[derive(Debug, Serialize, FromRow)]
struct PaperHit {
    paper_id: Uuid,
    title: String,
    published_year: Option<i32>,
    doi: Option<String>,
    arxiv_id: Option<String>,
    abstract_text: Option<String>,
    md_path: Option<String>,
}

#[derive(Debug, Serialize)]
struct LibrarySearchOutput {
    query: String,
    reports: Vec<ReportHit>,
    analyses: Vec<AnalysisHit>,
    papers: Vec<PaperHit>,
}

pub async fn run(cmd: LibraryCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        LibraryCommand::Search {
            query,
            topic,
            limit,
        } => {
            let pattern = format!("%{}%", query.trim());
            let limit = limit.clamp(1, 50);

            let reports: Vec<ReportHit> = sqlx::query_as(
                r#"
                SELECT DISTINCT ON (r.question_id)
                       r.question_id,
                       t.slug AS topic_slug,
                       t.name AS topic_name,
                       rq.question,
                       r.report_path,
                       LEFT(r.content_md, 600) AS snippet
                FROM reports r
                JOIN research_questions rq ON rq.id = r.question_id
                JOIN topics t ON t.id = rq.topic_id
                WHERE ($2::text IS NULL OR t.slug = $2)
                  AND (r.content_md ILIKE $1 OR rq.question ILIKE $1 OR t.name ILIKE $1)
                ORDER BY r.question_id, r.version DESC
                LIMIT $3
                "#,
            )
            .bind(&pattern)
            .bind(&topic)
            .bind(limit)
            .fetch_all(&pool)
            .await
            .context("failed to search reports")?;

            let analyses: Vec<AnalysisHit> = sqlx::query_as(
                r#"
                SELECT pa.question_id,
                       pa.paper_id,
                       t.slug AS topic_slug,
                       rq.question,
                       p.title AS paper_title,
                       p.published_year,
                       pa.summary
                FROM paper_analyses pa
                JOIN papers p ON p.id = pa.paper_id
                JOIN research_questions rq ON rq.id = pa.question_id
                JOIN topics t ON t.id = rq.topic_id
                WHERE ($2::text IS NULL OR t.slug = $2)
                  AND (
                    pa.summary ILIKE $1
                    OR pa.notes::text ILIKE $1
                    OR pa.citations::text ILIKE $1
                    OR p.title ILIKE $1
                  )
                ORDER BY pa.created_at DESC
                LIMIT $3
                "#,
            )
            .bind(&pattern)
            .bind(&topic)
            .bind(limit)
            .fetch_all(&pool)
            .await
            .context("failed to search paper analyses")?;

            let papers: Vec<PaperHit> = sqlx::query_as(
                r#"
                SELECT DISTINCT p.id AS paper_id,
                       p.title,
                       p.published_year,
                       p.doi,
                       p.arxiv_id,
                       p.abstract_text,
                       p.md_path
                FROM papers p
                LEFT JOIN question_papers qp ON qp.paper_id = p.id
                LEFT JOIN research_questions rq ON rq.id = qp.question_id
                LEFT JOIN topics t ON t.id = rq.topic_id
                WHERE ($2::text IS NULL OR t.slug = $2)
                  AND (
                    p.title ILIKE $1
                    OR COALESCE(p.abstract_text, '') ILIKE $1
                  )
                ORDER BY p.published_year DESC NULLS LAST, p.title ASC
                LIMIT $3
                "#,
            )
            .bind(&pattern)
            .bind(&topic)
            .bind(limit)
            .fetch_all(&pool)
            .await
            .context("failed to search papers")?;

            print_json(&LibrarySearchOutput {
                query,
                reports,
                analyses,
                papers,
            })
        }
    }
}
