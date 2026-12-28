use anyhow::Result;
use clap::{Args, ValueEnum};

use crate::commands::print_json;
use crate::search;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SearchSource {
    Openalex,
    Arxiv,
    All,
}

#[derive(Debug, Args)]
pub struct SearchArgs {
    #[arg(long)]
    pub query: String,
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
    #[arg(long, value_enum, default_value_t = SearchSource::All)]
    pub source: SearchSource,
}

pub async fn run(args: SearchArgs) -> Result<()> {
    let client = search::http_client()?;
    let results = match args.source {
        SearchSource::Openalex => search::search_openalex(&client, &args.query, args.limit).await?,
        SearchSource::Arxiv => search::search_arxiv(&client, &args.query, args.limit).await?,
        SearchSource::All => {
            let (oa_res, ax_res) = tokio::join!(
                search::search_openalex(&client, &args.query, args.limit),
                search::search_arxiv(&client, &args.query, args.limit)
            );
            match (oa_res, ax_res) {
                (Ok(mut oa), Ok(mut ax)) => {
                    oa.append(&mut ax);
                    oa
                }
                (Ok(oa), Err(err)) => {
                    eprintln!("warning: arxiv search failed: {err:#}");
                    oa
                }
                (Err(err), Ok(ax)) => {
                    eprintln!("warning: openalex search failed: {err:#}");
                    ax
                }
                (Err(oa_err), Err(ax_err)) => {
                    anyhow::bail!("all search sources failed: openalex: {oa_err:#}; arxiv: {ax_err:#}");
                }
            }
        }
    };

    print_json(&results)
}
