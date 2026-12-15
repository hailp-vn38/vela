use super::*;

#[tokio::test]
async fn resumable_recovered_not_blocked() {
    struct ResumableProbe {
        seen_invocation_ids: Arc<std::sync::Mutex<Vec<String>>>,
        seen_op_statuses: Arc<std::sync::Mutex<Vec<Option<String>>>>,
    }

    #[async_trait::async_trait]
    impl HostTool for ResumableProbe {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "resumable_tool".into(),
                description: "resumable probe".into(),
                input_schema: json!({
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"],
                    "additionalProperties": false
                }),
                effect: ToolEffect::Resumable,
            }
        }

        async fn execute(&self, ctx: ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
            self.seen_invocation_ids
                .lock()
                .unwrap()
                .push(ctx.scope().invocation_id.clone());
            let cur = ctx.operation().current().await?;
            self.seen_op_statuses
                .lock()
                .unwrap()
                .push(cur.as_ref().map(|op| op.status.as_str().to_string()));
            if cur.is_none() {
                ctx.operation().begin(9999999999, "video_engine").await?;
            }
            ctx.operation()
                .advance(orchestrator::OperationUpdate {
                    status: Some(orchestrator::ToolOperationStatus::Committed),
                    result_json: Some(json!({"ok": true}).to_string()),
                    ..Default::default()
                })
                .await?;
            let text = args["text"].as_str().unwrap_or_default();
            Ok(ToolOutcome {
                call_id: ctx.scope().tool_call_id.clone(),
                content: format!("resumed:{text}"),
                metadata: Value::Null,
            })
        }
    }

    let env = Env::new();
    let seen_ids = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_statuses = Arc::new(std::sync::Mutex::new(Vec::new()));
    let res_tool: Arc<dyn HostTool> = Arc::new(ResumableProbe {
        seen_invocation_ids: seen_ids.clone(),
        seen_op_statuses: seen_statuses.clone(),
    });
    let (mt_tool, mt_runs) = Probe::new("mt", ToolEffect::Mutating, Behavior::Echo);

    let (sid_res, fp) = fresh_session(
        &env,
        vec![res_tool.clone(), mt_tool.clone()],
        &["resumable_tool", "mt"],
    )
    .await;
    let sid_mt = {
        let gw = ScriptedGateway::new();
        let o = build(
            env.config(env.agents(&["resumable_tool", "mt"])),
            &gw,
            vec![res_tool.clone(), mt_tool.clone()],
        )
        .await
        .unwrap();
        let sid = o.sessions().create(&alice(), "root").await.unwrap();
        o.shutdown().await.unwrap();
        sid
    };

    {
        let mut c = env.sql().await;
        // Session 1: invocation đang `running` với tool Resumable + dòng `tool_operations` ở `running`.
        let mut s1 = Seed::new(&mut c, &sid_res);
        s1.user("render video").await;
        s1.run("r-res-0", "turn-res", 0, &fp, "running", None).await;
        let a1 = s1
            .assistant_calls("r-res-0", &[("call-res", "resumable_tool")])
            .await;
        s1.invocation(
            "r-res-0",
            &a1,
            "inv-res-1",
            "call-res",
            "resumable_tool",
            "running",
        )
        .await;
        s1.finish().await;
        sqlx::query(
            "INSERT INTO tool_operations(id, invocation_id, provider_ref, status, deadline_at) \
             VALUES('op-res-1', 'inv-res-1', 'video_engine', 'running', 9999999999)",
        )
        .execute(&mut c)
        .await
        .unwrap();

        // Session 2: invocation đang `running` với tool Mutating.
        let mut s2 = Seed::new(&mut c, &sid_mt);
        s2.user("mutate state").await;
        s2.run("r-mt-0", "turn-mt", 0, &fp, "running", None).await;
        let a2 = s2.assistant_calls("r-mt-0", &[("call-mt", "mt")]).await;
        s2.invocation("r-mt-0", &a2, "inv-mt-1", "call-mt", "mt", "running")
            .await;
        s2.finish().await;
    }

    let gw = ScriptedGateway::new();
    gw.push_text("video resumed and finished");
    let o = build(
        env.config(env.agents(&["resumable_tool", "mt"])),
        &gw,
        vec![res_tool, mt_tool],
    )
    .await
    .unwrap();

    // Resumable được tự động phục hồi và gọi lại với cùng `inv-res-1`.
    let r_res = wait_terminal(&o, &sid_res, "turn-res").await;
    assert_eq!(r_res.status, RunStatus::Completed, "{r_res:?}");
    assert_eq!(r_res.attempt, 1);
    assert_eq!(
        seen_ids.lock().unwrap().as_slice(),
        &["inv-res-1".to_string()]
    );
    assert_eq!(
        seen_statuses.lock().unwrap().as_slice(),
        &[Some("running".to_string())]
    );

    // Mutating vẫn bị chặn với `TOOL_OUTCOME_UNKNOWN`.
    let r_mt = o
        .sessions()
        .result(&alice(), &sid_mt, "turn-mt")
        .await
        .unwrap();
    assert_eq!(r_mt.status, RunStatus::Interrupted);
    assert_eq!(
        r_mt.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    assert_eq!(mt_runs.load(Ordering::SeqCst), 0);

    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_preserves_resumable_invocation_for_restart() {
    struct ShutdownVideo {
        ids: Arc<std::sync::Mutex<Vec<String>>>,
    }
    #[async_trait::async_trait]
    impl HostTool for ShutdownVideo {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "shutdown_video".into(),
                description: "video".into(),
                input_schema: json!({"type":"object", "properties":{}, "additionalProperties":false}),
                effect: ToolEffect::Resumable,
            }
        }
        async fn execute(&self, ctx: ToolContext, _: Value) -> Result<ToolOutcome, ToolError> {
            self.ids
                .lock()
                .unwrap()
                .push(ctx.scope().invocation_id.clone());
            if ctx.operation().current().await?.is_none() {
                ctx.operation().begin(9999999999, "video_engine").await?;
                ctx.cancel_token().cancelled().await;
                return Err(ToolError {
                    code: "CANCELLED".into(),
                    message: "shutdown".into(),
                });
            }
            Ok(ToolOutcome {
                call_id: ctx.scope().tool_call_id.clone(),
                content: "recovered video".into(),
                metadata: Value::Null,
            })
        }
    }
    let env = Env::new();
    let ids = Arc::new(std::sync::Mutex::new(Vec::new()));
    let tool: Arc<dyn HostTool> = Arc::new(ShutdownVideo { ids: ids.clone() });
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("v1", "shutdown_video", json!({}))]);
    gw.push_text("video completed after restart");
    let mut cfg = env.config(env.agents(&["shutdown_video"]));
    cfg.runtime.shutdown_drain = Duration::from_millis(10);
    let o = build(cfg, &gw, vec![tool.clone()]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "render").await.unwrap();
    wait_until(|| !ids.lock().unwrap().is_empty()).await;
    o.shutdown().await.unwrap();
    let restored = build(env.config(env.agents(&["shutdown_video"])), &gw, vec![tool])
        .await
        .unwrap();
    let result = wait_terminal(&restored, &sid, &turn.turn_id).await;
    assert_eq!(result.status, RunStatus::Completed, "{result:?}");
    let seen = ids.lock().unwrap().clone();
    assert_eq!(
        seen.len(),
        2,
        "shutdown must replay the existing invocation"
    );
    assert_eq!(seen[0], seen[1], "recovery must keep the invocation ID");
    restored.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_with_short_grace_does_not_wait_twenty_seconds() {
    let env = Env::new();
    let (tool, runs) = Probe::new(
        "slow",
        ToolEffect::Mutating,
        Behavior::Ignore(Duration::from_secs(600)),
    );
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("s1", "slow", json!({"text":"render"}))]);
    let mut cfg = env.config(env.agents(&["slow"]));
    cfg.runtime.shutdown_drain = Duration::from_millis(10);
    cfg.runtime.shutdown_grace = Duration::from_secs(1);
    cfg.runtime.tool_timeout = Duration::from_secs(1200);
    let o = build(cfg, &gw, vec![tool]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    o.sessions().submit(&alice(), &sid, "render").await.unwrap();
    wait_until(|| runs.load(Ordering::SeqCst) == 1).await;
    tokio::time::pause();
    o.shutdown()
        .await
        .expect("tool cancellation must fit the configured shutdown grace");
}

pub(super) struct UncertainVideo {
    panic: bool,
}

#[async_trait::async_trait]
impl HostTool for UncertainVideo {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "uncertain_video".into(),
            description: "video".into(),
            input_schema: json!({"type":"object", "properties":{}, "additionalProperties":false}),
            effect: ToolEffect::Resumable,
        }
    }
    async fn execute(&self, ctx: ToolContext, _: Value) -> Result<ToolOutcome, ToolError> {
        ctx.operation().begin(9999999999, "video_engine").await?;
        if self.panic {
            panic!("lost provider connection");
        }
        Err(ToolError {
            code: "TOOL_OUTCOME_UNKNOWN".into(),
            message: "needs reconciliation".into(),
        })
    }
}

#[tokio::test]
async fn interrupted_operation_is_protected_until_reconciled() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("v1", "uncertain_video", json!({}))]);
    let o = build(
        env.config(env.agents(&["uncertain_video"])),
        &gw,
        vec![Arc::new(UncertainVideo { panic: false })],
    )
    .await
    .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "render").await.unwrap();
    assert_eq!(
        wait_terminal(&o, &sid, &turn.turn_id).await.status,
        RunStatus::Interrupted
    );
    // The operation stays open next to its interrupted turn (the `root_has_active_work` view of
    // `list_tool_operations` arrives with ticket 15).
    let mut c = env.sql().await;
    let ops: Vec<String> = sqlx::query_scalar("SELECT status FROM tool_operations")
        .fetch_all(&mut c)
        .await
        .unwrap();
    assert_eq!(ops, ["submitting"], "the open operation must be retained");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn resumable_panic_with_open_operation_does_not_settle_as_failure() {
    let env = Env::new();
    let gw = ScriptedGateway::new();
    gw.push_tool_calls("", vec![("v1", "uncertain_video", json!({}))]);
    gw.push_text("must not continue with a new invocation");
    let o = build(
        env.config(env.agents(&["uncertain_video"])),
        &gw,
        vec![Arc::new(UncertainVideo { panic: true })],
    )
    .await
    .unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();
    let turn = o.sessions().submit(&alice(), &sid, "render").await.unwrap();
    let r = wait_terminal(&o, &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Interrupted, "{r:?}");
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    assert_eq!(
        gw.call_count(),
        1,
        "model must not retry an open operation with a fresh tool call"
    );
    o.shutdown().await.unwrap();
}
