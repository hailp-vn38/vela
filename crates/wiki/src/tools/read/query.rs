use crate::tools::paths::{str_arg, usize_arg};
use crate::tools::{ToolError, ToolResult};
use crate::{Scope, SearchMode, SearchQuery, Wiki};
use serde_json::{Value, json};

pub(in crate::tools) fn query(wiki: &Wiki, args: &Value) -> Result<ToolResult, ToolError> {
    let text = match args.get("query").and_then(Value::as_str) {
        Some(text) => text,
        None => args
            .get("searches")
            .and_then(Value::as_array)
            .and_then(|searches| searches.first())
            .ok_or_else(|| ToolError::InvalidArguments("missing query".into()))
            .and_then(|first| str_arg(first, "query"))?,
    };
    let mut search = SearchQuery::new(text);
    search.limit = usize_arg(args, "limit").unwrap_or(10);
    search.scope = scope_of(args.get("collections"));
    if let Some(Value::Object(filter)) = args.get("filter") {
        search.metadata = filter
            .iter()
            .map(|(key, value)| {
                let value = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                (key.clone(), value)
            })
            .collect();
    }
    let hits = wiki.search().run(&search, SearchMode::Hybrid)?;
    let content = serde_json::to_string_pretty(&hits).unwrap_or_default();
    Ok(ToolResult::new(
        "wiki_query",
        content,
        json!({"results": hits}),
    ))
}

fn scope_of(collections: Option<&Value>) -> Scope {
    let Some(Value::Array(items)) = collections else {
        return Scope::Wiki;
    };
    let wiki = items.iter().any(|item| item == "wiki");
    let sources = items.iter().any(|item| item == "sources" || item == "raw");
    match (wiki, sources) {
        (true, true) => Scope::All,
        (false, true) => Scope::Raw,
        _ => Scope::Wiki,
    }
}
