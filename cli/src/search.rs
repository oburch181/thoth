use std::collections::HashMap;

use anyhow::{Context, Result};
use reqwest::Client;
use serde::Deserialize;

use crate::models::SearchResult;

const USER_AGENT: &str = "thoth-cli/0.1";

pub fn http_client() -> Result<Client> {
    Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .context("failed to build HTTP client")
}

#[derive(Debug, Deserialize)]
struct OpenAlexResponse {
    #[serde(default)]
    results: Vec<OpenAlexWork>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexWork {
    title: Option<String>,
    display_name: Option<String>,
    publication_year: Option<i32>,
    doi: Option<String>,
    abstract_inverted_index: Option<HashMap<String, Vec<usize>>>,
    open_access: Option<OpenAlexOpenAccess>,
    primary_location: Option<OpenAlexLocation>,
    #[serde(default)]
    authorships: Vec<OpenAlexAuthorship>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexOpenAccess {
    oa_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexLocation {
    pdf_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexAuthorship {
    author: Option<OpenAlexAuthor>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexAuthor {
    display_name: Option<String>,
}

pub fn normalize_doi(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.strip_prefix("https://doi.org/")
                .or_else(|| s.strip_prefix("http://doi.org/"))
                .unwrap_or(s)
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty())
}

pub fn reconstruct_abstract(inverted_index: Option<&HashMap<String, Vec<usize>>>) -> Option<String> {
    let map = inverted_index?;
    if map.is_empty() {
        return None;
    }

    let mut positioned: Vec<(usize, &str)> = Vec::new();
    for (word, positions) in map {
        for &pos in positions {
            positioned.push((pos, word.as_str()));
        }
    }

    if positioned.is_empty() {
        return None;
    }

    positioned.sort_by_key(|(pos, _)| *pos);
    let text = positioned
        .into_iter()
        .map(|(_, word)| word)
        .collect::<Vec<_>>()
        .join(" ");

    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub async fn search_openalex(
    client: &Client,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>> {
    let resp = client
        .get("https://api.openalex.org/works")
        .query(&[("search", query), ("per-page", &limit.to_string())])
        .send()
        .await
        .context("OpenAlex request failed")?
        .error_for_status()
        .context("OpenAlex returned HTTP error")?;

    let payload: OpenAlexResponse = resp
        .json()
        .await
        .context("failed to decode OpenAlex JSON response")?;

    Ok(parse_openalex_works(payload.results))
}

fn parse_openalex_works(works: Vec<OpenAlexWork>) -> Vec<SearchResult> {
    works
        .into_iter()
        .map(|work| {
            let title = work
                .title
                .or(work.display_name)
                .map(|s| normalize_whitespace(&s))
                .unwrap_or_default();

            let authors = work
                .authorships
                .into_iter()
                .filter_map(|a| a.author.and_then(|au| au.display_name))
                .map(|name| normalize_whitespace(&name))
                .filter(|name| !name.is_empty())
                .collect();

            let pdf_url = work
                .primary_location
                .and_then(|loc| loc.pdf_url)
                .filter(|u| !u.trim().is_empty())
                .or_else(|| {
                    work.open_access
                        .and_then(|oa| oa.oa_url)
                        .filter(|u| !u.trim().is_empty())
                });

            SearchResult {
                title,
                authors,
                published_year: work.publication_year,
                doi: normalize_doi(work.doi.as_deref()),
                arxiv_id: None,
                abstract_text: reconstruct_abstract(work.abstract_inverted_index.as_ref()),
                pdf_url,
                source: "openalex".to_string(),
            }
        })
        .collect()
}

pub async fn search_arxiv(
    client: &Client,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>> {
    let search_query = format!("all:{query}");
    let resp = client
        .get("https://export.arxiv.org/api/query")
        .query(&[
            ("search_query", search_query.as_str()),
            ("max_results", &limit.to_string()),
        ])
        .send()
        .await
        .context("arXiv request failed")?
        .error_for_status()
        .context("arXiv returned HTTP error")?;

    let xml = resp
        .text()
        .await
        .context("failed to read arXiv XML response")?;

    parse_arxiv_xml(&xml)
}

pub fn extract_arxiv_id(raw_id: &str) -> Option<String> {
    let trimmed = raw_id.trim();
    if trimmed.is_empty() {
        return None;
    }

    let without_prefix = trimmed
        .strip_prefix("https://arxiv.org/abs/")
        .or_else(|| trimmed.strip_prefix("http://arxiv.org/abs/"))
        .or_else(|| trimmed.split("/abs/").nth(1))
        .unwrap_or(trimmed)
        .trim();

    if without_prefix.is_empty() {
        return None;
    }

    let stripped_version = match without_prefix.rsplit_once('v') {
        Some((base, ver))
            if !base.is_empty() && !ver.is_empty() && ver.bytes().all(|b| b.is_ascii_digit()) =>
        {
            base
        }
        _ => without_prefix,
    };

    Some(stripped_version.to_string())
}

fn normalize_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_arxiv_xml(xml: &str) -> Result<Vec<SearchResult>> {
    let doc = roxmltree::Document::parse(xml).context("failed to parse arXiv XML")?;
    let mut results = Vec::new();

    for entry in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "entry")
    {
        let raw_id = entry
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "id")
            .and_then(|n| n.text())
            .unwrap_or_default();
        let arxiv_id = extract_arxiv_id(raw_id);

        let title = entry
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "title")
            .and_then(|n| n.text())
            .map(normalize_whitespace)
            .unwrap_or_default();

        let abstract_text = entry
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "summary")
            .and_then(|n| n.text())
            .map(normalize_whitespace)
            .filter(|s| !s.is_empty());

        let published_year = entry
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "published")
            .and_then(|n| n.text())
            .map(str::trim)
            .and_then(|s| s.get(..4))
            .and_then(|y| y.parse::<i32>().ok());

        let authors = entry
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "author")
            .filter_map(|author| {
                author
                    .children()
                    .find(|n| n.is_element() && n.tag_name().name() == "name")
                    .and_then(|n| n.text())
                    .map(normalize_whitespace)
                    .filter(|s| !s.is_empty())
            })
            .collect();

        let pdf_url = entry
            .children()
            .find(|n| {
                n.is_element()
                    && n.tag_name().name() == "link"
                    && n.attribute("title") == Some("pdf")
            })
            .and_then(|n| n.attribute("href"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let doi = entry
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "doi")
            .and_then(|n| n.text())
            .and_then(|t| normalize_doi(Some(t)));

        results.push(SearchResult {
            title,
            authors,
            published_year,
            doi,
            arxiv_id,
            abstract_text,
            pdf_url,
            source: "arxiv".to_string(),
        });
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconstructs_abstract_in_word_order() {
        let mut map = HashMap::new();
        map.insert("Large".to_string(), vec![0]);
        map.insert("language".to_string(), vec![1]);
        map.insert("models".to_string(), vec![2, 5]);
        map.insert("reason".to_string(), vec![3]);
        map.insert("with".to_string(), vec![4]);
        assert_eq!(
            reconstruct_abstract(Some(&map)).as_deref(),
            Some("Large language models reason with models")
        );
        assert_eq!(reconstruct_abstract(None), None);
    }

    #[test]
    fn normalizes_dois() {
        assert_eq!(
            normalize_doi(Some("https://doi.org/10.1000/xyz")),
            Some("10.1000/xyz".to_string())
        );
        assert_eq!(
            normalize_doi(Some("10.1000/abc")),
            Some("10.1000/abc".to_string())
        );
        assert_eq!(normalize_doi(Some("   ")), None);
    }

    #[test]
    fn parses_openalex_payload() {
        let json = r#"{
          "results": [
            {
              "title": "Test Paper",
              "publication_year": 2024,
              "doi": "https://doi.org/10.1234/test",
              "abstract_inverted_index": {"Hello": [0], "world": [1]},
              "open_access": {"oa_url": "https://example.org/oa.pdf"},
              "primary_location": {"pdf_url": null},
              "authorships": [{"author": {"display_name": "Ada Lovelace"}}]
            }
          ]
        }"#;
        let parsed: OpenAlexResponse = serde_json::from_str(json).unwrap();
        let works = parse_openalex_works(parsed.results);
        assert_eq!(works.len(), 1);
        assert_eq!(works[0].title, "Test Paper");
        assert_eq!(works[0].authors, vec!["Ada Lovelace"]);
        assert_eq!(works[0].published_year, Some(2024));
        assert_eq!(works[0].doi.as_deref(), Some("10.1234/test"));
        assert_eq!(works[0].abstract_text.as_deref(), Some("Hello world"));
        assert_eq!(
            works[0].pdf_url.as_deref(),
            Some("https://example.org/oa.pdf")
        );
        assert_eq!(works[0].source, "openalex");
    }

    #[test]
    fn parses_arxiv_feed() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
          <entry>
            <id>http://arxiv.org/abs/2301.07041v1</id>
            <published>2023-01-17T18:00:00Z</published>
            <title>Attention Is
              All You Need</title>
            <summary>We propose a
              new architecture.</summary>
            <author><name>Alice Smith</name></author>
            <author><name>Bob Jones</name></author>
            <link title="pdf" href="http://arxiv.org/pdf/2301.07041v1" rel="related" type="application/pdf"/>
          </entry>
        </feed>"#;
        let results = parse_arxiv_xml(xml).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].arxiv_id.as_deref(), Some("2301.07041"));
        assert_eq!(results[0].title, "Attention Is All You Need");
        assert_eq!(
            results[0].abstract_text.as_deref(),
            Some("We propose a new architecture.")
        );
        assert_eq!(results[0].published_year, Some(2023));
        assert_eq!(results[0].authors, vec!["Alice Smith", "Bob Jones"]);
        assert_eq!(
            results[0].pdf_url.as_deref(),
            Some("http://arxiv.org/pdf/2301.07041v1")
        );
        assert_eq!(results[0].source, "arxiv");
    }
}
