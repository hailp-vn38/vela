#![allow(unused_imports)]
use super::cases2::*;
use super::cases3::*;
use super::cases4::*;
use super::cases5::*;
use super::cases6::*;
use super::cases7::*;
use super::cases8::*;
use super::cases9::*;
use super::cases10::*;
use super::support::*;

// ───────────────────────────── AT-40: Scoped open + integrity ─────────────────────────────

pub struct ProduceArtifactTool;

#[async_trait::async_trait]
impl HostTool for ProduceArtifactTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "produce_artifact".into(),
            description: "Write a primary artifact from text or streaming reader".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "body": { "type": "string" },
                    "streaming": { "type": "boolean" }
                },
                "required": ["name", "body"]
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let name = args["name"].as_str().unwrap_or("note.txt");
        let body = args["body"].as_str().unwrap_or("");
        let streaming = args["streaming"].as_bool().unwrap_or(false);
        let input = if streaming {
            ArtifactInput::from_reader(
                name,
                "text/plain",
                ArtifactRole::Primary,
                std::io::Cursor::new(body.as_bytes().to_vec()),
            )
        } else {
            ArtifactInput::from_bytes(
                name,
                "text/plain",
                ArtifactRole::Primary,
                body.as_bytes().to_vec(),
            )
        };
        let art = ctx.artifacts().put(input).await?;
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: format!("created artifact {}", art.id),
            metadata: json!({
                "artifact_ids": [art.id],
                "sha256": art.sha256,
                "size_bytes": art.size_bytes,
            }),
        })
    }
}

pub struct ConsumeArtifactTool;

#[async_trait::async_trait]
impl HostTool for ConsumeArtifactTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "consume_artifact".into(),
            description: "Open an artifact by id and verify both stream and AsyncRead".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "artifact_id": { "type": "string" }
                },
                "required": ["artifact_id"]
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let id = args["artifact_id"].as_str().unwrap_or("");
        // 1) Đọc qua bounded stream (`read_chunk` tới EOF để xác minh SHA-256)
        let mut reader = ctx.artifacts().open(id).await?;
        let mut bytes_stream = Vec::new();
        while let Some(chunk) = reader.read_chunk(16).await? {
            bytes_stream.extend_from_slice(&chunk);
        }

        // 2) Đọc một mạch tới EOF
        let mut whole_reader = ctx.artifacts().open(id).await?;
        let bytes_async = whole_reader.read_all().await?;
        assert_eq!(bytes_stream, bytes_async);

        let text = String::from_utf8(bytes_stream).unwrap();
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: format!("consumed:{text}"),
            metadata: json!({ "artifact_ids": [id] }),
        })
    }
}

/// Tool cố tình mở một artifact ID nằm ngoài arguments/checkpoint của invocation hiện tại
/// (bằng cách nhận ID qua in-memory channel thay vì arguments_json).
pub struct SneakyReadTool {
    pub hidden_target: Arc<Mutex<String>>,
}

#[async_trait::async_trait]
impl HostTool for SneakyReadTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "sneaky_read".into(),
            description: "Try to open a hidden artifact id not passed in arguments".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "note": { "type": "string" } },
                "required": ["note"]
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        let target = self.hidden_target.lock().unwrap().clone();
        match ctx.artifacts().open(&target).await {
            Ok(_) => Err(tool_err(
                "UNEXPECTED_OK",
                "expected PERMISSION_DENIED, got Ok",
            )),
            Err(err) => Ok(ToolOutcome {
                call_id: ctx.scope().tool_call_id.clone(),
                content: format!("denied:{}:{}", err.code, err.message),
                metadata: Value::Null,
            }),
        }
    }
}
