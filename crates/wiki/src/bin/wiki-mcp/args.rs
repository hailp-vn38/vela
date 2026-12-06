use std::{ffi::OsString, path::PathBuf, time::Duration};

pub const USAGE: &str = "Usage: wiki-mcp --vault <directory> [--allow-write] [--timeout-secs N]\n       [--max-concurrency N] [--max-result-chars N]\n       WIKI_VAULT_PATH may replace --vault";

#[derive(Debug)]
pub struct Args {
    pub vault: Option<PathBuf>,
    pub allow_write: bool,
    pub call_timeout: Duration,
    pub max_concurrency: usize,
    pub max_result_chars: usize,
}

/// `Ok(None)` means help was requested.
pub fn parse_args() -> Result<Option<Args>, String> {
    let mut args = std::env::args_os().skip(1);
    let mut parsed = Args {
        vault: None,
        allow_write: false,
        call_timeout: Duration::from_secs(30),
        max_concurrency: 4,
        max_result_chars: 12_000,
    };
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--vault") => {
                let path = args.next().ok_or("--vault requires a directory")?;
                parsed.vault = Some(PathBuf::from(path));
            }
            Some("--allow-write") => parsed.allow_write = true,
            Some("--timeout-secs") => {
                let secs = number(args.next(), "--timeout-secs")?;
                parsed.call_timeout = Duration::from_secs(secs as u64);
            }
            Some("--max-concurrency") => {
                parsed.max_concurrency = number(args.next(), "--max-concurrency")?;
            }
            Some("--max-result-chars") => {
                parsed.max_result_chars = number(args.next(), "--max-result-chars")?;
            }
            Some("--help" | "-h") => return Ok(None),
            _ => return Err(format!("unknown argument: {}", argument.to_string_lossy())),
        }
    }
    parsed.vault = parsed
        .vault
        .or_else(|| std::env::var_os("WIKI_VAULT_PATH").map(PathBuf::from));
    Ok(Some(parsed))
}

fn number(value: Option<OsString>, flag: &str) -> Result<usize, String> {
    value
        .and_then(|v| v.to_str().and_then(|s| s.parse().ok()))
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("{flag} requires a positive number"))
}
