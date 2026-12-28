use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use clap::Subcommand;
use serde::Serialize;
use sqlx::FromRow;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::commands::{data_dir, print_json};
use crate::db;

#[derive(Debug, Subcommand)]
pub enum ReportCommand {
    /// Save final synthesis Markdown report and mark the question synthesized
    Save {
        #[arg(long)]
        question_id: Uuid,
        #[arg(long)]
        file: PathBuf,
    },
    /// Show the saved Markdown report for a research question (defaults to latest version)
    Show {
        #[arg(long)]
        question_id: Uuid,
        #[arg(long)]
        version: Option<i32>,
    },
}

#[derive(Debug, Serialize)]
struct ReportSaveOutput {
    question_id: Uuid,
    version: i32,
    report_path: String,
}

#[derive(Debug, Serialize, FromRow)]
struct ReportShowOutput {
    question_id: Uuid,
    version: i32,
    report_path: String,
    content_md: String,
    updated_at: Option<DateTime<Utc>>,
}

pub async fn run(cmd: ReportCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        ReportCommand::Save { question_id, file } => {
            let topic_slug: Option<String> = sqlx::query_scalar(
                r#"
                SELECT t.slug
                FROM research_questions rq
                JOIN topics t ON t.id = rq.topic_id
                WHERE rq.id = $1
                "#,
            )
            .bind(question_id)
            .fetch_optional(&pool)
            .await
            .context("failed to query topic slug for research question")?;

            let topic_slug =
                topic_slug.ok_or_else(|| anyhow!("research question not found: {question_id}"))?;

            let content = fs::read(&file)
                .await
                .with_context(|| format!("failed to read report file {}", file.display()))?;

            let reports_dir = data_dir().join("reports");
            fs::create_dir_all(&reports_dir).await.with_context(|| {
                format!("failed to create reports directory {}", reports_dir.display())
            })?;

            let filename = format!("{topic_slug}-{question_id}.md");
            let report_path = reports_dir.join(&filename);
            let tmp_path = reports_dir.join(format!(".{filename}.tmp"));

            {
                let mut tmp_file = fs::File::create(&tmp_path).await.with_context(|| {
                    format!("failed to create temp report file {}", tmp_path.display())
                })?;
                tmp_file.write_all(&content).await.with_context(|| {
                    format!("failed to write temp report file {}", tmp_path.display())
                })?;
                tmp_file.flush().await.with_context(|| {
                    format!("failed to flush temp report file {}", tmp_path.display())
                })?;
            }

            fs::rename(&tmp_path, &report_path).await.with_context(|| {
                format!(
                    "failed to move temp report {} to {}",
                    tmp_path.display(),
                    report_path.display()
                )
            })?;

            let content_md = String::from_utf8(content.clone())
                .context("report file must be valid UTF-8")?;
            let report_path_str = report_path.to_string_lossy().into_owned();

            let mut tx = pool.begin().await.context("failed to start transaction")?;

            let next_version: i32 = sqlx::query_scalar(
                r#"
                SELECT COALESCE(MAX(version), 0) + 1
                FROM reports
                WHERE question_id = $1
                "#,
            )
            .bind(question_id)
            .fetch_one(&mut *tx)
            .await
            .context("failed to compute next report version")?;

            sqlx::query(
                r#"
                INSERT INTO reports (question_id, version, report_path, content_md, updated_at)
                VALUES ($1, $2, $3, $4, now())
                "#,
            )
            .bind(question_id)
            .bind(next_version)
            .bind(&report_path_str)
            .bind(&content_md)
            .execute(&mut *tx)
            .await
            .context("failed to insert versioned report into database")?;

            sqlx::query(
                r#"
                UPDATE research_questions
                SET status = 'synthesized'
                WHERE id = $1
                "#,
            )
            .bind(question_id)
            .execute(&mut *tx)
            .await
            .context("failed to mark research question as synthesized")?;

            tx.commit().await.context("failed to commit transaction")?;

            print_json(&ReportSaveOutput {
                question_id,
                version: next_version,
                report_path: report_path_str,
            })
        }
        ReportCommand::Show {
            question_id,
            version,
        } => {
            let row: Option<ReportShowOutput> = if let Some(ver) = version {
                sqlx::query_as(
                    r#"
                    SELECT question_id, version, report_path, content_md, updated_at
                    FROM reports
                    WHERE question_id = $1 AND version = $2
                    "#,
                )
                .bind(question_id)
                .bind(ver)
                .fetch_optional(&pool)
                .await
                .context("failed to query report version from database")?
            } else {
                sqlx::query_as(
                    r#"
                    SELECT question_id, version, report_path, content_md, updated_at
                    FROM reports
                    WHERE question_id = $1
                    ORDER BY version DESC
                    LIMIT 1
                    "#,
                )
                .bind(question_id)
                .fetch_optional(&pool)
                .await
                .context("failed to query latest report from database")?
            };

            if let Some(report) = row {
                return print_json(&report);
            }

            if version.is_some() {
                return Err(anyhow!(
                    "report version {} not found for question {}",
                    version.unwrap(),
                    question_id
                ));
            }

            let topic_slug: Option<String> = sqlx::query_scalar(
                r#"
                SELECT t.slug
                FROM research_questions rq
                JOIN topics t ON t.id = rq.topic_id
                WHERE rq.id = $1
                "#,
            )
            .bind(question_id)
            .fetch_optional(&pool)
            .await
            .context("failed to query topic slug for research question")?;

            let topic_slug =
                topic_slug.ok_or_else(|| anyhow!("research question not found: {question_id}"))?;

            let fallback_path = data_dir()
                .join("reports")
                .join(format!("{topic_slug}-{question_id}.md"));
            let content_md = fs::read_to_string(&fallback_path).await.with_context(|| {
                format!(
                    "no report found in database or at {}",
                    fallback_path.display()
                )
            })?;

            print_json(&ReportShowOutput {
                question_id,
                version: 1,
                report_path: fallback_path.to_string_lossy().into_owned(),
                content_md,
                updated_at: None,
            })
        }
    }
}
