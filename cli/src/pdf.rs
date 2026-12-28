use std::path::Path;

use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use uuid::Uuid;

use crate::models::Paper;
use crate::search::http_client;

pub async fn fetch_and_convert(
    pool: &PgPool,
    data_dir: &Path,
    paper_id: Uuid,
    force: bool,
) -> Result<Paper> {
    let paper: Paper = sqlx::query_as(
        r#"
        SELECT id, doi, arxiv_id, title, authors, abstract_text, published_year,
               pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
        FROM papers
        WHERE id = $1
        "#,
    )
    .bind(paper_id)
    .fetch_optional(pool)
    .await
    .context("failed to query paper")?
    .ok_or_else(|| anyhow!("paper not found: {paper_id}"))?;

    if !force {
        if let Some(existing_md) = paper.md_path.as_deref() {
            if fs::try_exists(existing_md).await.unwrap_or(false) {
                sqlx::query(
                    r#"
                    UPDATE question_papers
                    SET status = 'converted',
                        updated_at = now()
                    WHERE paper_id = $1
                      AND status IN ('discovered', 'selected')
                    "#,
                )
                .bind(paper_id)
                .execute(pool)
                .await
                .context("failed to update question_papers status to converted")?;

                return Ok(paper);
            }
        }
    }

    let pdf_url = paper
        .pdf_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .ok_or_else(|| anyhow!("paper {paper_id} has no pdf_url"))?;

    let client = http_client()?;
    let response = client
        .get(pdf_url)
        .send()
        .await
        .with_context(|| format!("failed to download PDF from {pdf_url}"))?
        .error_for_status()
        .with_context(|| format!("HTTP error downloading PDF from {pdf_url}"))?;

    let bytes = response
        .bytes()
        .await
        .context("failed to read PDF response bytes")?;

    let sha256_hex = sha256_hex(&bytes);

    let papers_dir = data_dir.join("papers");
    fs::create_dir_all(&papers_dir)
        .await
        .with_context(|| format!("failed to create directory {}", papers_dir.display()))?;

    let pdf_path = papers_dir.join(format!("{paper_id}.pdf"));
    let tmp_pdf_path = papers_dir.join(format!("{paper_id}.pdf.tmp"));

    {
        let mut file = fs::File::create(&tmp_pdf_path)
            .await
            .with_context(|| format!("failed to create temp PDF file {}", tmp_pdf_path.display()))?;
        file.write_all(&bytes)
            .await
            .with_context(|| format!("failed to write temp PDF file {}", tmp_pdf_path.display()))?;
        file.flush()
            .await
            .with_context(|| format!("failed to flush temp PDF file {}", tmp_pdf_path.display()))?;
    }

    fs::rename(&tmp_pdf_path, &pdf_path)
        .await
        .with_context(|| {
            format!(
                "failed to move temp PDF {} to {}",
                tmp_pdf_path.display(),
                pdf_path.display()
            )
        })?;

    let md_path = papers_dir.join(format!("{paper_id}.md"));
    let pdf_path_str = pdf_path.to_string_lossy().into_owned();
    let md_path_str = md_path.to_string_lossy().into_owned();

    let output = Command::new("uvx")
        .args([
            "docling",
            "convert",
            &pdf_path_str,
            "--to",
            "md",
            "--output-file",
            &md_path_str,
        ])
        .output()
        .await
        .context("failed to spawn `uvx docling convert`")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let details = if !stderr.is_empty() { stderr } else { stdout };
        return Err(anyhow!(
            "docling conversion failed (exit {:?}): {}",
            output.status.code(),
            details
        ));
    }

    let mut tx = pool.begin().await.context("failed to start transaction")?;

    let updated_paper: Paper = sqlx::query_as(
        r#"
        UPDATE papers
        SET pdf_path = $1,
            md_path = $2,
            content_sha256 = $3
        WHERE id = $4
        RETURNING id, doi, arxiv_id, title, authors, abstract_text, published_year,
                  pdf_url, pdf_path, md_path, content_sha256, zotero_key, created_at
        "#,
    )
    .bind(&pdf_path_str)
    .bind(&md_path_str)
    .bind(&sha256_hex)
    .bind(paper_id)
    .fetch_one(&mut *tx)
    .await
    .context("failed to update paper paths and hash")?;

    sqlx::query(
        r#"
        UPDATE question_papers
        SET status = 'converted',
            updated_at = now()
        WHERE paper_id = $1
          AND status IN ('discovered', 'selected', 'converted')
        "#,
    )
    .bind(paper_id)
    .execute(&mut *tx)
    .await
    .context("failed to update question_papers status to converted")?;

    tx.commit().await.context("failed to commit transaction")?;

    Ok(updated_paper)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::sha256_hex;

    #[test]
    fn computes_known_sha256() {
        assert_eq!(
            sha256_hex(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }
}
