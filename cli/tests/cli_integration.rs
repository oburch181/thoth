use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

fn thoth_bin() -> &'static str {
    env!("CARGO_BIN_EXE_thoth")
}

fn database_url() -> Option<String> {
    std::env::var("DATABASE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_thoth(args: &[&str], db_url: &str, data_dir: &PathBuf) -> Output {
    Command::new(thoth_bin())
        .args(args)
        .env("DATABASE_URL", db_url)
        .env("THOTH_DATA_DIR", data_dir)
        .output()
        .expect("failed to execute thoth binary")
}

fn run_thoth_json(args: &[&str], db_url: &str, data_dir: &PathBuf) -> Value {
    let output = run_thoth(args, db_url, data_dir);
    assert!(
        output.status.success(),
        "thoth {:?} failed (status {:?})\nstdout: {}\nstderr: {}",
        args,
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout must be utf-8");
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("invalid JSON stdout for {:?}: {e}\nstdout:\n{stdout}", args)
    })
}

#[test]
fn cli_and_db_vertical_slice_and_idempotency() {
    let Some(db_url) = database_url() else {
        eprintln!("skipping cli_and_db_vertical_slice_and_idempotency: DATABASE_URL is not set");
        return;
    };

    let tmp = TempDir::new("thoth-integ");
    let data_dir = tmp.path.join("data");
    fs::create_dir_all(&data_dir).unwrap();

    // 1. db migrate is idempotent
    let m1 = run_thoth_json(&["db", "migrate"], &db_url, &data_dir);
    assert_eq!(m1["status"], "ok");
    let m2 = run_thoth_json(&["db", "migrate"], &db_url, &data_dir);
    assert_eq!(m2["status"], "ok");

    // 2. topic create is idempotent on slug & updates metadata
    let slug = format!(
        "test-topic-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let t1 = run_thoth_json(
        &["topic", "create", "--slug", &slug, "--name", "Initial Name"],
        &db_url,
        &data_dir,
    );
    let t2 = run_thoth_json(
        &[
            "topic",
            "create",
            "--slug",
            &slug,
            "--name",
            "Updated Name",
            "--description",
            "Test desc",
        ],
        &db_url,
        &data_dir,
    );
    assert_eq!(t1["id"], t2["id"]);
    assert_eq!(t2["name"], "Updated Name");
    assert_eq!(t2["description"], "Test desc");

    let topics = run_thoth_json(&["topic", "list"], &db_url, &data_dir);
    let list = topics.as_array().expect("topic list should be JSON array");
    assert!(list.iter().any(|t| t["slug"] == slug));

    // 3. question create & initial status
    let q = run_thoth_json(
        &[
            "question",
            "create",
            "--topic",
            &slug,
            "--question",
            "How do retrieval systems handle multi-hop queries?",
            "--target-papers",
            "4",
        ],
        &db_url,
        &data_dir,
    );
    let qid = q["id"].as_str().expect("question id").to_string();
    assert_eq!(q["status"], "open");
    assert_eq!(q["target_paper_count"], 4);

    let status0 = run_thoth_json(&["question", "status", "--id", &qid], &db_url, &data_dir);
    assert_eq!(status0["counts"]["total"], 0);
    assert_eq!(status0["papers"].as_array().unwrap().len(), 0);

    let qlist = run_thoth_json(&["question", "list", "--topic", &slug], &db_url, &data_dir);
    assert!(qlist.as_array().unwrap().iter().any(|item| item["id"] == qid));
    assert!(qlist
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["is_overview"] == true));

    // 4. paper add + duplicate DOI upsert converges to same paper_id
    let doi = format!("10.9999/thoth.{slug}");
    let payload1 = serde_json::json!({
        "title": "Multi-Hop Retrieval Test Paper",
        "authors": ["Alice Example", "Bob Example"],
        "published_year": 2025,
        "doi": doi,
        "abstract_text": "An abstract about multi-hop retrieval.",
        "pdf_url": "https://example.org/paper.pdf"
    })
    .to_string();

    let p1 = run_thoth_json(
        &["paper", "add", "--question-id", &qid, "--json", &payload1],
        &db_url,
        &data_dir,
    );
    let pid = p1["paper"]["id"].as_str().expect("paper id").to_string();
    assert_eq!(p1["link"]["status"], "discovered");

    let p2 = run_thoth_json(
        &["paper", "add", "--question-id", &qid, "--json", &payload1],
        &db_url,
        &data_dir,
    );
    assert_eq!(p2["paper"]["id"], pid);

    // 4b. paper without DOI/arXiv deduplicates by title
    let title_only = serde_json::json!({
        "title": "  Title Only Grey Literature Paper  ",
        "published_year": 2024
    })
    .to_string();
    let tpaper1 = run_thoth_json(
        &["paper", "add", "--question-id", &qid, "--json", &title_only],
        &db_url,
        &data_dir,
    );
    let tpaper2 = run_thoth_json(
        &["paper", "add", "--question-id", &qid, "--json", &title_only],
        &db_url,
        &data_dir,
    );
    assert_eq!(tpaper1["paper"]["id"], tpaper2["paper"]["id"]);

    // 4c. paper add --topic links directly to topic without a question_id
    let topic_only = serde_json::json!({
        "title": "Topic Level Discovery Paper",
        "published_year": 2025
    })
    .to_string();
    let tponly = run_thoth_json(
        &["paper", "add", "--topic", &slug, "--json", &topic_only],
        &db_url,
        &data_dir,
    );
    assert!(tponly["link"].is_null());
    let tpapers = run_thoth_json(&["topic", "papers", "--slug", &slug], &db_url, &data_dir);
    assert!(tpapers
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["title"] == "Topic Level Discovery Paper"));

    // 4d. change log & change list
    let ch = run_thoth_json(
        &[
            "change",
            "log",
            "--topic",
            &slug,
            "--question-id",
            &qid,
            "--summary",
            "Added 1 topic-level paper",
        ],
        &db_url,
        &data_dir,
    );
    assert_eq!(ch["summary"], "Added 1 topic-level paper");
    let ch_list = run_thoth_json(&["change", "list", "--topic", &slug], &db_url, &data_dir);
    assert!(!ch_list.as_array().unwrap().is_empty());

    // 5. paper select
    let sel = run_thoth_json(
        &[
            "paper",
            "select",
            "--question-id",
            &qid,
            "--paper-id",
            &pid,
            "--note",
            "Core benchmark paper",
        ],
        &db_url,
        &data_dir,
    );
    assert_eq!(sel["status"], "selected");
    assert_eq!(sel["relevance_note"], "Core benchmark paper");

    // 6. analysis save (upsert)
    let analysis_path = tmp.path.join("analysis.json");
    fs::write(
        &analysis_path,
        serde_json::to_string(&serde_json::json!({
            "summary": "Multi-hop retrieval benefits from iterative query decomposition.",
            "notes": {"method": "iterative"},
            "citations": [{"claim": "Improves recall@10", "section": "Results"}]
        }))
        .unwrap(),
    )
    .unwrap();

    let analysis = run_thoth_json(
        &[
            "analysis",
            "save",
            "--question-id",
            &qid,
            "--paper-id",
            &pid,
            "--file",
            analysis_path.to_str().unwrap(),
        ],
        &db_url,
        &data_dir,
    );
    assert_eq!(analysis["paper_id"], pid);
    assert_eq!(analysis["question_id"], qid);

    // 7. question status reflects analyzed count = 1, analyzing status, and per-paper status
    let status1 = run_thoth_json(&["question", "status", "--id", &qid], &db_url, &data_dir);
    assert_eq!(status1["question"]["status"], "analyzing");
    assert_eq!(status1["counts"]["analyzed"], 1);
    assert_eq!(status1["counts"]["total"], 2);
    let papers_status = status1["papers"].as_array().expect("papers array");
    assert_eq!(papers_status.len(), 2);
    assert!(papers_status
        .iter()
        .any(|p| p["paper_id"] == pid && p["status"] == "analyzed"));

    // 7b. paper show returns paper metadata
    let pshow = run_thoth_json(&["paper", "show", "--id", &pid], &db_url, &data_dir);
    assert_eq!(pshow["paper"]["id"], pid);
    assert!(pshow["md_content"].is_null());

    // 8. question context includes topic, question, and analysis
    let ctx = run_thoth_json(&["question", "context", "--id", &qid], &db_url, &data_dir);
    assert_eq!(ctx["topic"]["slug"], slug);
    assert_eq!(ctx["question"]["id"], qid);
    let analyses = ctx["analyses"].as_array().expect("analyses array");
    assert_eq!(analyses.len(), 1);
    assert_eq!(analyses[0]["paper"]["id"], pid);

    // 9. report save writes file to THOTH_DATA_DIR/reports and marks synthesized
    let report_src = tmp.path.join("draft.md");
    fs::write(
        &report_src,
        format!("# Report\n\nClaim supported by [paper:{pid}].\n"),
    )
    .unwrap();
    let saved = run_thoth_json(
        &[
            "report",
            "save",
            "--question-id",
            &qid,
            "--file",
            report_src.to_str().unwrap(),
        ],
        &db_url,
        &data_dir,
    );
    let report_path = PathBuf::from(saved["report_path"].as_str().unwrap());
    assert!(report_path.exists(), "saved report file must exist");

    let status2 = run_thoth_json(&["question", "status", "--id", &qid], &db_url, &data_dir);
    assert_eq!(status2["question"]["status"], "synthesized");

    // 10. report save increments version & report show returns latest by default
    let report_v2 = tmp.path.join("draft_v2.md");
    fs::write(
        &report_v2,
        format!("# Report v2\n\nStandalone synthesis citing [paper:{pid}].\n"),
    )
    .unwrap();
    let saved2 = run_thoth_json(
        &[
            "report",
            "save",
            "--question-id",
            &qid,
            "--file",
            report_v2.to_str().unwrap(),
        ],
        &db_url,
        &data_dir,
    );
    assert_eq!(saved["version"], 1);
    assert_eq!(saved2["version"], 2);

    let rshow = run_thoth_json(&["report", "show", "--question-id", &qid], &db_url, &data_dir);
    assert_eq!(rshow["question_id"], qid);
    assert_eq!(rshow["version"], 2);
    assert!(rshow["content_md"].as_str().unwrap().contains("Report v2"));

    let rshow_v1 = run_thoth_json(
        &["report", "show", "--question-id", &qid, "--version", "1"],
        &db_url,
        &data_dir,
    );
    assert_eq!(rshow_v1["version"], 1);
    assert!(rshow_v1["content_md"].as_str().unwrap().contains("# Report\n"));

    let lib = run_thoth_json(
        &["library", "search", "--query", "multi-hop", "--topic", &slug],
        &db_url,
        &data_dir,
    );
    assert!(!lib["reports"].as_array().unwrap().is_empty());
    assert!(!lib["analyses"].as_array().unwrap().is_empty());
    assert!(!lib["papers"].as_array().unwrap().is_empty());

    // 11. topic rename moves report file & topic delete cleans up report file
    let renamed_slug = format!("{slug}-renamed");
    let renamed = run_thoth_json(
        &[
            "topic",
            "rename",
            "--slug",
            &slug,
            "--new-slug",
            &renamed_slug,
            "--name",
            "Renamed Topic",
        ],
        &db_url,
        &data_dir,
    );
    assert_eq!(renamed["slug"], renamed_slug);
    assert_eq!(renamed["name"], "Renamed Topic");
    let renamed_report = data_dir
        .join("reports")
        .join(format!("{renamed_slug}-{qid}.md"));
    assert!(renamed_report.exists(), "renamed report file must exist");
    assert!(!report_path.exists(), "old report file must be moved");

    let deleted = run_thoth_json(&["topic", "delete", "--slug", &renamed_slug], &db_url, &data_dir);
    assert_eq!(deleted["deleted_slug"], renamed_slug);
    assert!(!renamed_report.exists(), "deleted topic must remove report file");
}

#[test]
fn cli_error_paths_exit_nonzero_with_stderr_and_empty_stdout() {
    let Some(db_url) = database_url() else {
        eprintln!("skipping cli_error_paths_exit_nonzero: DATABASE_URL is not set");
        return;
    };

    let tmp = TempDir::new("thoth-err");
    let data_dir = tmp.path.join("data");
    fs::create_dir_all(&data_dir).unwrap();

    let _ = run_thoth_json(&["db", "migrate"], &db_url, &data_dir);

    let bad_uuid = run_thoth(&["question", "status", "--id", "not-a-uuid"], &db_url, &data_dir);
    assert!(!bad_uuid.status.success());
    assert!(bad_uuid.stdout.is_empty());
    assert!(!bad_uuid.stderr.is_empty());

    let missing_q = run_thoth(
        &[
            "question",
            "status",
            "--id",
            "00000000-0000-0000-0000-000000000000",
        ],
        &db_url,
        &data_dir,
    );
    assert!(!missing_q.status.success());
    assert!(missing_q.stdout.is_empty());
    assert!(!missing_q.stderr.is_empty());
}
