//! The tool-calling answer loop: the model searches and reads the Wiki, then answers with citations.
use super::{
    AskEvent,
    answer_graph::{Evidence, EvidenceTier},
    citations::{make_graph_snapshot, promote_answer_citations},
    read_tools::{
        ASK_TOOLS, ReadToolError, evidence_paths, execute_read_tool, record_evidence,
        tool_result_for_llm, without_filter_parameter,
    },
};
use crate::providers::llm::{
    ChatMessage, LlmEvent, LlmProvider, LlmRequest, ToolCall, ToolDefinition,
};
use ::wiki::Wiki;
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const MAX_TOOL_STEPS: usize = 6;
pub(crate) const MAX_ASK_TIME: Duration = Duration::from_secs(90);
const MAX_TOOL_TIME: Duration = Duration::from_secs(15);
pub(crate) const MAX_TOOL_RESULT_CHARS: usize = 12_000;
const ANSWER_GRAPH_MAX_NODES: usize = 60;

#[derive(Clone, Copy)]
pub(super) struct AskLimits {
    max_steps: usize,
    max_tool_time: Duration,
    max_total_time: Duration,
    max_result_chars: usize,
    max_graph_nodes: usize,
}

impl Default for AskLimits {
    fn default() -> Self {
        Self {
            max_steps: MAX_TOOL_STEPS,
            max_tool_time: MAX_TOOL_TIME,
            max_total_time: MAX_ASK_TIME,
            max_result_chars: MAX_TOOL_RESULT_CHARS,
            max_graph_nodes: ANSWER_GRAPH_MAX_NODES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AskTurnStatus {
    Completed,
    Stopped,
    Failed(&'static str),
}

#[derive(Clone, Debug)]
pub(super) struct AskToolStep {
    pub(super) call_id: String,
    pub(super) name: String,
    pub(super) state: &'static str,
    pub(super) query: Option<String>,
    pub(super) pages: Vec<String>,
}

impl AskToolStep {
    fn into_event(self) -> AskEvent {
        AskEvent::Tool {
            call_id: self.call_id,
            name: self.name,
            state: self.state,
            query: self.query,
            pages: self.pages,
        }
    }
}

pub(super) struct AskOutcome {
    pub(super) status: AskTurnStatus,
    pub(super) answer: String,
    pub(super) tools: Vec<AskToolStep>,
    pub(super) citations: Vec<String>,
    pub(super) graph: Option<Value>,
}

impl AskOutcome {
    fn stopped(answer: String, tools: Vec<AskToolStep>, graph: Option<Value>) -> Self {
        Self {
            status: AskTurnStatus::Stopped,
            answer,
            tools,
            citations: Vec::new(),
            graph,
        }
    }

    fn failed(
        code: &'static str,
        answer: String,
        tools: Vec<AskToolStep>,
        graph: Option<Value>,
    ) -> Self {
        Self {
            status: AskTurnStatus::Failed(code),
            answer,
            tools,
            citations: Vec::new(),
            graph,
        }
    }
}

pub(super) async fn run_ask(
    provider: Arc<dyn LlmProvider>,
    engine: Wiki,
    mut messages: Vec<ChatMessage>,
    mut pinned_reads: Vec<ToolCall>,
    limits: AskLimits,
    cancellation: CancellationToken,
    events: mpsc::Sender<AskEvent>,
) -> AskOutcome {
    let deadline = tokio::time::Instant::now() + limits.max_total_time;
    let tool_definitions = engine
        .tools()
        .definitions()
        .into_iter()
        .filter(|tool| ASK_TOOLS.contains(&tool.name.as_str()))
        .map(|tool| ToolDefinition {
            name: tool.name,
            description: tool.description,
            parameters: without_filter_parameter(tool.parameters),
        })
        .collect::<Vec<_>>();
    // `evidence` gathers every page this answer touched, so citations can name any of them.
    // `call_evidence` holds only the latest tool call: Graph shows that call alone instead
    // of piling every round of the answer onto one picture.
    let mut evidence = Evidence::default();
    let mut call_evidence = Evidence::default();
    let mut answer = String::new();
    let mut tool_steps = Vec::new();
    let mut graph_revision = 0u64;
    let mut last_graph: Option<Value> = None;
    macro_rules! stopped {
        () => {
            return AskOutcome::stopped(answer, tool_steps, last_graph)
        };
    }
    macro_rules! failed {
        ($code:literal) => {
            return AskOutcome::failed($code, answer, tool_steps, last_graph)
        };
    }

    // `max_steps` bounds tool rounds; the extra provider call lets the model
    // answer from the evidence gathered in the final allowed round. Reading the
    // pinned files is the server's own round, so it does not use up the model's.
    let pinned_round = usize::from(!pinned_reads.is_empty());
    let last_step = limits.max_steps + pinned_round;
    for step in 0..=last_step {
        if cancellation.is_cancelled() {
            stopped!();
        }
        let mut assistant_text = String::new();
        let mut calls = Vec::new();
        if step < pinned_round {
            calls = std::mem::take(&mut pinned_reads);
        } else {
            let provider_request = provider.stream(LlmRequest {
                messages: messages.clone(),
                tools: tool_definitions.clone(),

                generation: None,
                usage_source: crate::providers::llm::UsageSource::WikiChat,
            });
            let mut provider_stream = tokio::select! {
                biased;
                _ = cancellation.cancelled() => stopped!(),
                _ = tokio::time::sleep_until(deadline) => {
                    failed!("timeout");
                }
                result = provider_request => match result {
                    Ok(stream) => stream,
                    Err(_) => {
                        failed!("provider_failed");
                    }
                },
            };

            loop {
                let next = tokio::select! {
                    biased;
                    _ = cancellation.cancelled() => stopped!(),
                    _ = tokio::time::sleep_until(deadline) => {
                        failed!("timeout");
                    }
                    item = provider_stream.next() => item,
                };
                match next {
                    Some(Ok(LlmEvent::TextDelta(text))) => {
                        answer.push_str(&text);
                        assistant_text.push_str(&text);
                        if !send_event(&events, AskEvent::Delta(text), &cancellation).await {
                            stopped!();
                        }
                    }
                    Some(Ok(LlmEvent::ToolCall(call))) => calls.push(call),
                    Some(Ok(LlmEvent::Activity)) => {}
                    Some(Ok(LlmEvent::Usage(_))) => {}
                    Some(Ok(LlmEvent::Finished)) | None => break,
                    Some(Err(_)) => {
                        failed!("provider_failed");
                    }
                }
            }
        }

        if calls.is_empty() {
            break;
        }
        if step == last_step {
            let graph = match make_graph_snapshot(
                engine.clone(),
                call_evidence.clone(),
                limits.max_graph_nodes,
                graph_revision,
                cancellation.clone(),
                deadline,
            )
            .await
            {
                Ok(graph) => graph,
                Err("cancelled") => stopped!(),
                Err("timeout") => failed!("timeout"),
                Err(_) => failed!("knowledge_unavailable"),
            };
            last_graph = Some(graph.clone());
            if !send_event(&events, AskEvent::Graph(graph), &cancellation).await {
                stopped!();
            }
            failed!("step_limit");
        }
        if !assistant_text.is_empty() {
            messages.push(ChatMessage::AssistantText {
                content: assistant_text,
            });
        }
        messages.push(ChatMessage::AssistantToolCalls {
            calls: calls.clone(),
        });

        for call in calls {
            let query = tool_query(&call);
            let running_step = AskToolStep {
                call_id: call.id.clone(),
                name: call.name.clone(),
                state: "running",
                query: query.clone(),
                pages: Vec::new(),
            };
            record_tool_step(&mut tool_steps, running_step.clone());
            if !send_event(&events, running_step.into_event(), &cancellation).await {
                stopped!();
            }

            if !ASK_TOOLS.contains(&call.name.as_str()) {
                let content = json!({"error":"tool_not_allowed"}).to_string();
                messages.push(ChatMessage::ToolResult {
                    tool_call_id: call.id.clone(),
                    content,
                });
                let failed_step = AskToolStep {
                    call_id: call.id,
                    name: call.name,
                    state: "failed",
                    query,
                    pages: Vec::new(),
                };
                record_tool_step(&mut tool_steps, failed_step.clone());
                let _ = send_event(&events, failed_step.into_event(), &cancellation).await;
                continue;
            }

            let tool_deadline = (tokio::time::Instant::now() + limits.max_tool_time).min(deadline);
            let tool_result = execute_read_tool(
                engine.clone(),
                &call.name,
                call.arguments.clone(),
                limits.max_result_chars,
                cancellation.clone(),
                tool_deadline,
            )
            .await;
            match tool_result {
                Ok(outcome) => {
                    record_evidence(&mut evidence, &call.name, &outcome.metadata);
                    let mut this_call = Evidence::default();
                    let changed = record_evidence(&mut this_call, &call.name, &outcome.metadata);
                    if changed {
                        call_evidence = this_call;
                    }
                    let pages = evidence_paths(&call.name, &outcome.metadata);
                    let bounded = tool_result_for_llm(&call.name, outcome, limits.max_result_chars);
                    let content = serde_json::to_string(&bounded)
                        .unwrap_or_else(|_| "{\"error\":\"tool_result_unavailable\"}".to_owned());
                    messages.push(ChatMessage::ToolResult {
                        tool_call_id: call.id.clone(),
                        content,
                    });
                    let completed_step = AskToolStep {
                        call_id: call.id.clone(),
                        name: call.name.clone(),
                        state: "completed",
                        query,
                        pages,
                    };
                    record_tool_step(&mut tool_steps, completed_step.clone());
                    let _ = send_event(&events, completed_step.into_event(), &cancellation).await;
                    if changed {
                        graph_revision += 1;
                        match make_graph_snapshot(
                            engine.clone(),
                            call_evidence.clone(),
                            limits.max_graph_nodes,
                            graph_revision,
                            cancellation.clone(),
                            deadline,
                        )
                        .await
                        {
                            Ok(graph) => {
                                last_graph = Some(graph.clone());
                                if !send_event(&events, AskEvent::Graph(graph), &cancellation).await
                                {
                                    stopped!();
                                }
                            }
                            Err("cancelled") => stopped!(),
                            Err("timeout") => failed!("timeout"),
                            Err(_) => {
                                failed!("knowledge_unavailable");
                            }
                        }
                    }
                }
                Err(ReadToolError::Cancelled) => stopped!(),
                Err(ReadToolError::Timeout) => {
                    let failed_step = AskToolStep {
                        call_id: call.id,
                        name: call.name,
                        state: "failed",
                        query,
                        pages: Vec::new(),
                    };
                    record_tool_step(&mut tool_steps, failed_step.clone());
                    let _ = send_event(&events, failed_step.into_event(), &cancellation).await;
                    failed!("timeout");
                }
                Err(ReadToolError::Failed { code, message }) => {
                    tracing::warn!(
                        event = "wiki_chat_tool_failed",
                        tool = %call.name,
                        reason = code
                    );
                    messages.push(ChatMessage::ToolResult {
                        tool_call_id: call.id.clone(),
                        content: json!({"error":code,"message":message,"untrusted_data":true})
                            .to_string(),
                    });
                    let failed_step = AskToolStep {
                        call_id: call.id,
                        name: call.name,
                        state: "failed",
                        query,
                        pages: Vec::new(),
                    };
                    record_tool_step(&mut tool_steps, failed_step.clone());
                    let _ = send_event(&events, failed_step.into_event(), &cancellation).await;
                }
            }
        }
    }

    let cited = promote_answer_citations(
        engine.clone(),
        &answer,
        &mut evidence,
        cancellation.clone(),
        deadline,
    )
    .await;
    match cited {
        Ok((citations, _)) => {
            // Citations are marked only on the pages the shown graph already holds.
            let mut changed = false;
            for path in &citations {
                if call_evidence.contains(path) {
                    changed |= call_evidence.record(path, EvidenceTier::Cited, None);
                }
            }
            if changed {
                graph_revision += 1;
                match make_graph_snapshot(
                    engine.clone(),
                    call_evidence.clone(),
                    limits.max_graph_nodes,
                    graph_revision,
                    cancellation.clone(),
                    deadline,
                )
                .await
                {
                    Ok(graph) => last_graph = Some(graph),
                    Err("cancelled") => stopped!(),
                    Err("timeout") => failed!("timeout"),
                    Err(_) => failed!("knowledge_unavailable"),
                }
            }
            let final_graph = match last_graph.take() {
                Some(graph) => graph,
                None => match make_graph_snapshot(
                    engine,
                    call_evidence,
                    limits.max_graph_nodes,
                    graph_revision,
                    cancellation.clone(),
                    deadline,
                )
                .await
                {
                    Ok(graph) => graph,
                    Err("cancelled") => stopped!(),
                    Err("timeout") => failed!("timeout"),
                    Err(_) => failed!("knowledge_unavailable"),
                },
            };
            AskOutcome {
                status: AskTurnStatus::Completed,
                answer,
                tools: tool_steps,
                citations,
                graph: Some(final_graph),
            }
        }
        Err("cancelled") => AskOutcome::stopped(answer, tool_steps, last_graph),
        Err("timeout") => AskOutcome::failed("timeout", answer, tool_steps, last_graph),
        Err(_) => AskOutcome::failed("knowledge_unavailable", answer, tool_steps, last_graph),
    }
}

async fn send_event(
    events: &mpsc::Sender<AskEvent>,
    event: AskEvent,
    cancellation: &CancellationToken,
) -> bool {
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => false,
        result = events.send(event) => result.is_ok(),
    }
}

/// A saved turn keeps one step per call, in its latest state, as the live event stream shows it.
fn record_tool_step(steps: &mut Vec<AskToolStep>, step: AskToolStep) {
    match steps.iter_mut().find(|item| item.call_id == step.call_id) {
        Some(existing) => *existing = step,
        None => steps.push(step),
    }
}

fn tool_query(call: &ToolCall) -> Option<String> {
    ["query", "file", "pattern"]
        .iter()
        .find_map(|key| call.arguments.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
}
