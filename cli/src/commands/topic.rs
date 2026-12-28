use anyhow::{anyhow, Context, Result};
use clap::Subcommand;
use serde::Serialize;
use uuid::Uuid;

use crate::commands::print_json;
use crate::db;
use crate::models::Topic;

#[derive(Debug, Subcommand)]
pub enum TopicCommand {
    /// Create or update a research topic by slug
    Create {
        #[arg(long)]
        slug: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: Option<String>,
    },
    /// Rename a topic's slug, name, or description
    Rename {
        #[arg(long)]
        slug: String,
        #[arg(long)]
        new_slug: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// Delete a topic and its cascaded questions, analyses, and reports
    Delete {
        #[arg(long)]
        slug: String,
    },
    /// List all research topics
    List,
}

#[derive(Debug, Serialize)]
struct TopicDeleteOutput {
    id: Uuid,
    deleted_slug: String,
}

pub async fn run(cmd: TopicCommand) -> Result<()> {
    let pool = db::connect().await?;
    match cmd {
        TopicCommand::Create {
            slug,
            name,
            description,
        } => {
            let topic: Topic = sqlx::query_as(
                r#"
                INSERT INTO topics (slug, name, description)
                VALUES ($1, $2, $3)
                ON CONFLICT (slug) DO UPDATE
                SET name = EXCLUDED.name,
                    description = COALESCE(EXCLUDED.description, topics.description)
                RETURNING id, slug, name, description, created_at
                "#,
            )
            .bind(&slug)
            .bind(&name)
            .bind(&description)
            .fetch_one(&pool)
            .await
            .context("failed to create or update topic")?;

            print_json(&topic)
        }
        TopicCommand::Rename {
            slug,
            new_slug,
            name,
            description,
        } => {
            if new_slug.is_none() && name.is_none() && description.is_none() {
                return Err(anyhow!(
                    "provide at least one of --new-slug, --name, or --description"
                ));
            }

            let topic: Topic = sqlx::query_as(
                r#"
                UPDATE topics
                SET slug = COALESCE($2, slug),
                    name = COALESCE($3, name),
                    description = COALESCE($4, description)
                WHERE slug = $1
                RETURNING id, slug, name, description, created_at
                "#,
            )
            .bind(&slug)
            .bind(&new_slug)
            .bind(&name)
            .bind(&description)
            .fetch_optional(&pool)
            .await
            .context("failed to rename topic")?
            .ok_or_else(|| anyhow!("topic not found for slug: {slug}"))?;

            print_json(&topic)
        }
        TopicCommand::Delete { slug } => {
            let deleted_id: Option<Uuid> = sqlx::query_scalar(
                r#"
                DELETE FROM topics
                WHERE slug = $1
                RETURNING id
                "#,
            )
            .bind(&slug)
            .fetch_optional(&pool)
            .await
            .context("failed to delete topic")?;

            let id = deleted_id.ok_or_else(|| anyhow!("topic not found for slug: {slug}"))?;
            print_json(&TopicDeleteOutput {
                id,
                deleted_slug: slug,
            })
        }
        TopicCommand::List => {
            let topics: Vec<Topic> = sqlx::query_as(
                r#"
                SELECT id, slug, name, description, created_at
                FROM topics
                ORDER BY created_at ASC
                "#,
            )
            .fetch_all(&pool)
            .await
            .context("failed to list topics")?;

            print_json(&topics)
        }
    }
}
