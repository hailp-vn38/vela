//! MCP stdio server for a wiki vault.
//!
//! Install: `cargo install --path crates/wiki --features mcp`.
//! The vault is opened without a git remote, so this binary never syncs.
mod args;
mod handler;
mod limits;

#[cfg(test)]
mod tests;

use args::{Args, USAGE, parse_args};
use handler::StdioHandler;
use limits::Limits;
use rmcp::{ServiceExt, transport::stdio};
use std::process::ExitCode;
use wiki::{Policy, Wiki, WikiConfig};

async fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let vault_path = args
        .vault
        .ok_or("pass --vault <directory> or set WIKI_VAULT_PATH")?;
    let wiki = Wiki::builder(WikiConfig::new(vault_path)).open()?;
    if !wiki.is_writable() {
        eprintln!("wiki-mcp: vault is open read-only because another writer holds its lock");
    }
    let policy = Policy {
        allow_write: args.allow_write,
        max_result_chars: args.max_result_chars,
        ..Policy::mcp_default()
    };
    let handler = StdioHandler {
        tools: wiki.tools().with_policy(policy.clone()),
        policy,
        limits: Limits::new(args.max_concurrency, args.call_timeout),
    };
    handler.serve(stdio()).await?.waiting().await?;
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => {
            eprintln!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("wiki-mcp: {error}");
            return ExitCode::from(2);
        }
    };
    match run(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("wiki-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
