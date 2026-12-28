//! `wiki_review_submit`: how `wiki_reviewer` hands in its verdict. The server decides whether the
//! source passed, and accepts a finding only when its quote is really in the file it names.

use orchestrator::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use serde::Deserialize;
use serde_json::{Value, json};
use wiki::Wiki;

use super::REVIEWER_AGENT;
use crate::database::wiki_reviews::{Finding, FindingKind, PASSED, WikiReviews};
use crate::services::task_flow::autoflow::plan::on_wiki;
use crate::services::task_flow::tools::{host_tool_err, host_tool_outcome};

const NAME: &str = "wiki_review_submit";
const MAX_FINDINGS: usize = 20;
const MIN_QUOTE_CHARS: usize = 12;
const MAX_QUOTE_CHARS: usize = 300;
const MAX_DETAIL_CHARS: usize = 600;

#[derive(Debug, Deserialize)]
pub(super) struct Submission {
    pub source: String,
    pub sections_total: i64,
    pub sections_covered: i64,
    pub findings: Vec<Finding>,
}

pub(crate) struct WikiReviewSubmitTool {
    wiki: Wiki,
    reviews: WikiReviews,
}

impl WikiReviewSubmitTool {
    pub(crate) fn new(wiki: Wiki, reviews: WikiReviews) -> Self {
        Self { wiki, reviews }
    }
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Everything wrong with `submission`, one line each. `Wiki` reads block, so callers run this off
/// the async threads.
pub(super) fn problems(wiki: &Wiki, submission: &Submission) -> Vec<String> {
    let mut problems = Vec::new();
    let (covered, total) = (submission.sections_covered, submission.sections_total);
    let missing = submission
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::Missing);
    if total < 1 || !(0..=total).contains(&covered) {
        problems.push("sections_covered must be between 0 and sections_total (at least 1)".into());
    } else if covered < total && !missing {
        problems
            .push("sections_covered is below sections_total, so report what is `missing`".into());
    }
    if submission.findings.len() > MAX_FINDINGS {
        problems.push(format!(
            "at most {MAX_FINDINGS} findings: keep the most important ones"
        ));
        return problems;
    }
    for (index, finding) in submission.findings.iter().enumerate() {
        if let Some(problem) = problem(wiki, &submission.source, finding) {
            problems.push(format!("findings[{index}]: {problem}"));
        }
    }
    problems
}

fn problem(wiki: &Wiki, source: &str, finding: &Finding) -> Option<String> {
    if !finding.page.starts_with("wiki/") || !finding.page.ends_with(".md") {
        return Some("`page` must be a `wiki/....md` path".into());
    }
    if finding.detail.trim().is_empty() || finding.detail.chars().count() > MAX_DETAIL_CHARS {
        return Some(format!(
            "`detail` must have 1 to {MAX_DETAIL_CHARS} characters"
        ));
    }
    let quote = words(&finding.quote);
    if !(MIN_QUOTE_CHARS..=MAX_QUOTE_CHARS).contains(&quote.chars().count()) {
        return Some(format!(
            "`quote` must have {MIN_QUOTE_CHARS} to {MAX_QUOTE_CHARS} characters"
        ));
    }
    let file = match finding.kind {
        FindingKind::Missing => source,
        _ => &finding.page,
    };
    match wiki.files().read(file) {
        Ok(page) if words(&page.content).contains(&quote) => None,
        Ok(_) => Some(format!("`quote` is not in `{file}`; copy it exactly")),
        Err(_) => Some(format!("`{file}` cannot be read")),
    }
}

#[async_trait::async_trait]
impl HostTool for WikiReviewSubmitTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: NAME.to_owned(),
            description: "Submit the review of one ingested source. The source passes when `findings` is empty. Every quote is checked against its file; a submission with a quote that is not there is refused.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["source", "sections_total", "sections_covered", "findings"],
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "Path of the reviewed source, `sources/<domain>/<topic>/<slug>.md`."
                    },
                    "sections_total": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Sections in the source."
                    },
                    "sections_covered": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Sections whose content is in the Wiki."
                    },
                    "findings": {
                        "type": "array",
                        "maxItems": MAX_FINDINGS,
                        "items": {
                            "type": "object",
                            "required": ["kind", "page", "quote", "detail"],
                            "properties": {
                                "kind": {
                                    "type": "string",
                                    "enum": ["missing", "wrong", "misplaced", "contradiction"]
                                },
                                "page": {
                                    "type": "string",
                                    "description": "`wiki/....md` page to correct. For `missing`: the page that should carry the content."
                                },
                                "quote": {
                                    "type": "string",
                                    "description": "Exact text, 12 to 300 characters: from the source for `missing`, from `page` for every other kind."
                                },
                                "detail": {
                                    "type": "string",
                                    "description": "What is wrong and what the page should say, at most 600 characters."
                                }
                            }
                        }
                    }
                }
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        if ctx.scope().agent_id != REVIEWER_AGENT {
            return Err(host_tool_err(
                "WIKI_REVIEW_DENIED",
                "only wiki_reviewer submits reviews",
            ));
        }
        let submission: Submission = serde_json::from_value(args)
            .map_err(|error| host_tool_err("WIKI_REVIEW_INVALID", error.to_string()))?;
        let failed = |error: String| host_tool_err("WIKI_REVIEW_FAILED", error);
        let (submission, problems) = on_wiki(&self.wiki, move |wiki| {
            let problems = problems(wiki, &submission);
            Ok((submission, problems))
        })
        .await
        .map_err(|error| failed(error.to_string()))?;
        if !problems.is_empty() {
            return Err(host_tool_err("WIKI_REVIEW_INVALID", problems.join("\n")));
        }
        let state = self
            .reviews
            .submit(
                &submission.source,
                (submission.sections_covered, submission.sections_total),
                &submission.findings,
            )
            .await
            .map_err(|error| failed(error.to_string()))?
            .ok_or_else(|| {
                host_tool_err(
                    "WIKI_REVIEW_INVALID",
                    format!("`{}` is not waiting for a review", submission.source),
                )
            })?;
        let verdict = if state == PASSED { "passed" } else { "failed" };
        Ok(host_tool_outcome(
            &ctx,
            format!(
                "Review recorded: {verdict}, {} finding(s).",
                submission.findings.len()
            ),
            json!({"source": submission.source, "state": state}),
        ))
    }
}
