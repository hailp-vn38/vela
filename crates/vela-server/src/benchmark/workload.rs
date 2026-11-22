use std::{fs, path::Path};

use serde::Deserialize;

use super::{AsrFeedMode, BenchmarkErrorCategory as Category, Target};
use crate::providers::llm::{ChatMessage, LlmRequest, UsageSource};

pub const TTS_WORKLOAD_VERSION: &str = "tts-vi-v1";
const BUILTIN_TTS: &str =
    include_str!("../../../../benchmarks/performance_tester/workloads/tts-vi-v1.json");

pub struct Workload {
    pub(super) version: String,
    pub(super) items: Vec<WorkloadItem>,
}

pub(super) struct WorkloadItem {
    pub id: String,
    pub input: WorkloadInput,
}

pub(super) enum WorkloadInput {
    Tts(String),
    Asr(Vec<f32>),
    Vad(Vec<f32>),
    Llm(LlmRequest),
}

impl Workload {
    pub fn builtin_tts() -> Self {
        Self::parse_tts_builtin().expect("embedded TTS workload is valid")
    }

    fn parse_tts_builtin() -> Result<Self, Category> {
        #[derive(Deserialize)]
        struct Builtin {
            schema_version: u8,
            workload_version: String,
            items: Vec<TtsItem>,
        }
        #[derive(Deserialize)]
        struct TtsItem {
            id: String,
            text: String,
        }
        let value: Builtin = serde_json::from_str(BUILTIN_TTS).map_err(|_| Category::Workload)?;
        if value.schema_version != 1
            || value.workload_version != TTS_WORKLOAD_VERSION
            || value.items.is_empty()
        {
            return Err(Category::Workload);
        }
        let mut items = value
            .items
            .into_iter()
            .map(|item| {
                if item.id.trim().is_empty() || item.text.trim().is_empty() {
                    return Err(Category::Workload);
                }
                Ok(WorkloadItem {
                    id: item.id,
                    input: WorkloadInput::Tts(item.text),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        redact_unsafe_report_ids(&mut items);
        Ok(Self {
            version: value.workload_version,
            items,
        })
    }

    pub fn load(target: Target, path: &Path) -> Result<Self, Category> {
        if target.is_tts() {
            return Err(Category::Workload);
        }
        let bytes = fs::read(path).map_err(|_| Category::Workload)?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        let (schema_version, version, mut items) = match target {
            Target::Asr { feed } => parse_audio_workload(&bytes, base, 960, feed, false)?,
            Target::Vad => parse_audio_workload(&bytes, base, 512, AsrFeedMode::Burst, true)?,
            Target::Llm => parse_llm_workload(&bytes)?,
            Target::TtsProvider | Target::TtsDelivery => return Err(Category::Workload),
        };
        if schema_version != 1 || !is_safe_report_identifier(&version) || items.is_empty() {
            return Err(Category::Workload);
        }
        redact_unsafe_report_ids(&mut items);
        Ok(Self { version, items })
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// True when every item carries the input kind `target` consumes.
    pub(super) fn matches_target(&self, target: Target) -> bool {
        self.items.iter().all(|item| {
            matches!(
                (&item.input, target),
                (
                    WorkloadInput::Tts(_),
                    Target::TtsProvider | Target::TtsDelivery
                ) | (WorkloadInput::Asr(_), Target::Asr { .. })
                    | (WorkloadInput::Vad(_), Target::Vad)
                    | (WorkloadInput::Llm(_), Target::Llm)
            )
        })
    }
}

fn redact_unsafe_report_ids(items: &mut [WorkloadItem]) {
    for (index, item) in items.iter_mut().enumerate() {
        if !is_safe_report_identifier(&item.id) {
            item.id = format!("~item-{:04}", index + 1);
        }
    }
}

fn is_safe_report_identifier(id: &str) -> bool {
    let Some(first) = id.chars().next() else {
        return false;
    };
    let lower = id.to_ascii_lowercase();
    let credential_marker = [
        "token",
        "secret",
        "password",
        "credential",
        "api_key",
        "apikey",
        "bearer",
        "authorization",
        "private_key",
        "privatekey",
        "sk-",
        "ghp_",
        "github_pat_",
        "glpat-",
        "xox",
        "ya29.",
    ];
    id.len() <= 64
        && first.is_ascii_alphanumeric()
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'))
        && id.chars().filter(char::is_ascii_alphanumeric).count() < 32
        && !credential_marker
            .iter()
            .any(|marker| lower.contains(marker))
}

#[derive(Deserialize)]
struct AudioWorkload {
    schema_version: u8,
    workload_version: String,
    items: Vec<AudioItem>,
}
#[derive(Deserialize)]
struct AudioItem {
    id: String,
    path: String,
}

fn parse_audio_workload(
    bytes: &[u8],
    base: &Path,
    frame: usize,
    feed: AsrFeedMode,
    vad: bool,
) -> Result<(u8, String, Vec<WorkloadItem>), Category> {
    let value: AudioWorkload = serde_json::from_slice(bytes).map_err(|_| Category::Workload)?;
    let items = value
        .items
        .into_iter()
        .map(|item| {
            if item.id.trim().is_empty() || item.path.trim().is_empty() {
                return Err(Category::Workload);
            }
            let pcm = read_canonical_wav(&base.join(item.path), frame)?;
            Ok(WorkloadItem {
                id: item.id,
                input: if vad {
                    WorkloadInput::Vad(pcm)
                } else {
                    let _ = feed;
                    WorkloadInput::Asr(pcm)
                },
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((value.schema_version, value.workload_version, items))
}

#[derive(Deserialize)]
struct LlmWorkload {
    schema_version: u8,
    workload_version: String,
    items: Vec<LlmItem>,
}
#[derive(Deserialize)]
struct LlmItem {
    id: String,
    messages: Vec<LlmMessage>,
}
#[derive(Deserialize)]
struct LlmMessage {
    role: String,
    content: String,
}

fn parse_llm_workload(bytes: &[u8]) -> Result<(u8, String, Vec<WorkloadItem>), Category> {
    let value: LlmWorkload = serde_json::from_slice(bytes).map_err(|_| Category::Workload)?;
    let items = value
        .items
        .into_iter()
        .map(|item| {
            if item.id.trim().is_empty() || item.messages.is_empty() {
                return Err(Category::Workload);
            }
            let messages = item
                .messages
                .into_iter()
                .map(|message| {
                    if message.content.trim().is_empty() {
                        return Err(Category::Workload);
                    }
                    match message.role.as_str() {
                        "system" => Ok(ChatMessage::System {
                            content: message.content,
                        }),
                        "user" => Ok(ChatMessage::User {
                            content: message.content,
                        }),
                        "assistant" => Ok(ChatMessage::AssistantText {
                            content: message.content,
                        }),
                        _ => Err(Category::Workload),
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(WorkloadItem {
                id: item.id,
                input: WorkloadInput::Llm(LlmRequest {
                    messages,
                    tools: Vec::new(),
                    generation: None,
                    usage_source: UsageSource::Other,
                }),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((value.schema_version, value.workload_version, items))
}

fn read_canonical_wav(path: &Path, frame: usize) -> Result<Vec<f32>, Category> {
    let mut reader = hound::WavReader::open(path).map_err(|_| Category::Workload)?;
    let spec = reader.spec();
    if spec.channels != 1
        || spec.sample_rate != 16_000
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err(Category::Workload);
    }
    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Category::Workload)?;
    if samples.is_empty() || !samples.len().is_multiple_of(frame) {
        return Err(Category::Workload);
    }
    Ok(samples
        .into_iter()
        .map(|sample| sample as f32 / i16::MAX as f32)
        .collect())
}
