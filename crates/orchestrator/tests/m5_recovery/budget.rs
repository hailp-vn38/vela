//! Budgets across attempts and random faults (ported from the old crate).
use super::support::*;

#[tokio::test]
async fn budget_expired_while_waiting() {
    use orchestrator::GatewayError;
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (probe, _) = Probe::new("probe", ToolEffect::ReadOnly, Behavior::Echo);

    // Step 1: chạy tool tạo kết quả từng phần.
    gw.push_tool_calls("", vec![("p1", "probe", json!({"text": "partial-work"}))]);
    // Step 2: gặp lỗi Timeout -> rơi vào waiting_retry (backoff 60s), vượt quá total_deadline_at (now + 30s).
    gw.push_error(GatewayError::Timeout);
    gw.push_text("must never be called");

    let mut cfg = env.config(env.agents(&["probe"]));
    cfg.set_fast_retries(0);
    let o = build(cfg, &gw, vec![probe]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let budget = orchestrator::RunBudget {
        started_at: now,
        total_deadline_at: now + 30,
        active_limit_secs: 300,
        reserve_secs: 10,
        max_tokens: None,
        waited_secs: 0,
    };
    let turn = o
        .sessions()
        .submit_with_options(
            &alice(),
            &sid,
            "run then expire while waiting",
            orchestrator::SubmitOptions {
                budget: Some(budget),
            },
        )
        .await
        .unwrap();

    let started = std::time::Instant::now();
    let r = loop {
        let res = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "budget_expired_while_waiting stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    };

    assert_eq!(r.status, RunStatus::Failed, "{r:?}");
    assert_eq!(r.attempt, 0, "must not create a new attempt after deadline");
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("BUDGET_EXHAUSTED")
    );
    assert_eq!(r.partial_output.as_deref(), Some("probe:partial-work"));
    assert_eq!(gw.call_count(), 2, "no third LLM call after budget expiry");
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn budget_kept_across_attempts() {
    use orchestrator::GatewayError;
    let env = Env::new();
    let gw = ScriptedGateway::new();
    let (slow60, _) = Probe::new(
        "slow60",
        ToolEffect::ReadOnly,
        Behavior::Ignore(Duration::from_secs(60)),
    );
    let (slow45, _) = Probe::new(
        "slow45",
        ToolEffect::ReadOnly,
        Behavior::Ignore(Duration::from_secs(45)),
    );

    // Attempt 0: dùng 60s active time rồi gặp Timeout -> waiting_retry (backoff 60s).
    gw.push_tool_calls("", vec![("s1", "slow60", json!({"text": "part1"}))]);
    gw.push_error(GatewayError::Timeout);
    // Attempt 1 (sau khi resume): dùng thêm 45s active time (tổng 105s >= 100s active_limit_secs).
    gw.push_tool_calls("", vec![("s2", "slow45", json!({"text": "part2"}))]);
    // Step kế tiếp của Attempt 1 phải bị ép text-only (capped) vì ngân sách không được cấp lại.
    gw.push_text("capped summary after resume");

    let mut cfg = env.config(env.agents(&["slow60", "slow45"]));
    cfg.set_fast_retries(0);
    cfg.runtime.tool_timeout = Duration::from_secs(200);
    let o = build(cfg, &gw, vec![slow60, slow45]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let budget = orchestrator::RunBudget {
        started_at: now,
        total_deadline_at: now + 3600,
        active_limit_secs: 100,
        reserve_secs: 40,
        max_tokens: None,
        waited_secs: 0,
    };
    let turn = o
        .sessions()
        .submit_with_options(
            &alice(),
            &sid,
            "keep budget across attempts",
            orchestrator::SubmitOptions {
                budget: Some(budget),
            },
        )
        .await
        .unwrap();

    let started = std::time::Instant::now();
    let r = loop {
        let res = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "budget_kept_across_attempts stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    };

    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(r.attempt, 1);
    assert_eq!(r.output.as_deref(), Some("capped summary after resume"));
    assert_eq!(
        r.error.as_ref().map(|e| e.code.as_str()),
        Some("BUDGET_EXHAUSTED")
    );
    let reqs = gw.requests();
    assert!(
        reqs.last().unwrap().tools.is_empty(),
        "final step on attempt 1 must have tools stripped due to cumulative active time"
    );
    o.shutdown().await.unwrap();
}

#[tokio::test]
async fn two_hour_random_fault_job() {
    assert_random_fault_job(false).await;
}

#[tokio::test]
async fn random_fault_job_stops_at_budget_limit() {
    assert_random_fault_job(true).await;
}

async fn assert_random_fault_job(short_budget: bool) {
    use orchestrator::GatewayError;
    let env = Env::new();
    let gw = ScriptedGateway::new();
    // Mỗi lần gọi tool `work_chunk` tốn 10 phút (600s) giả lập.
    let (work_chunk, chunk_runs) = Probe::new(
        "work_chunk",
        ToolEffect::ReadOnly,
        Behavior::Ignore(Duration::from_secs(600)),
    );

    // Sinh kịch bản 2 giờ bằng PRNG tất định với seed cố định:
    // pha trộn 12 bước gọi tool 10 phút (= 2 giờ chạy thực), lỗi mạng/timeout/rate-limit/stalled
    // ngẫu nhiên, và tổng hợp kết quả khi chạm trần ngân sách 2 giờ.
    let mut seed: u64 = 0x2026_1031_CAFE_BEEF;
    let mut next_rand = || -> u64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    let mut fault_count = 0usize;
    for step in 0..12 {
        let roll = next_rand() % 5;
        if roll == 0 && fault_count < 3 {
            fault_count += 1;
            match fault_count % 3 {
                0 => gw.push_error(GatewayError::Timeout),
                1 => gw.push_error(GatewayError::Stalled),
                _ => gw.push_error(GatewayError::RateLimited {
                    retry_after_secs: Some(120),
                }),
            }
        }
        gw.push_with(move |request| {
            if request.tools.is_empty() {
                ModelResponse {
                    text: "two-hour job completed with summary".into(),
                    finish_reason: "end_turn".into(),
                    tool_calls: vec![],
                    usage: None,
                }
            } else {
                ModelResponse {
                    text: String::new(),
                    finish_reason: "tool_calls".into(),
                    tool_calls: vec![orchestrator::ModelToolCall {
                        id: format!("w{step}"),
                        name: "work_chunk".into(),
                        arguments: json!({"text":format!("chunk-{step}")}),
                        signature: None,
                    }],
                    usage: None,
                }
            }
        });
    }
    gw.push_text("two-hour job completed with summary");

    let mut cfg = env.config(env.agents(&["work_chunk"]));
    cfg.set_fast_retries(1);
    cfg.runtime.max_resume_attempts = 8;
    cfg.runtime.tool_timeout = Duration::from_secs(1800);
    cfg.runtime.supervisor_sweep = Duration::from_secs(30);
    let o = build(cfg, &gw, vec![work_chunk]).await.unwrap();
    let sid = o.sessions().create(&alice(), "root").await.unwrap();

    tokio::time::pause();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    // Ngân sách 2 giờ chạy (7200s), tổng 24 giờ (86400s), dự trữ 10 phút (600s).
    let budget = orchestrator::RunBudget {
        started_at: now,
        total_deadline_at: now + 24 * 3600,
        active_limit_secs: if short_budget { 1200 } else { 2 * 3600 },
        reserve_secs: 10 * 60,
        max_tokens: None,
        waited_secs: 0,
    };
    let turn = o
        .sessions()
        .submit_with_options(
            &alice(),
            &sid,
            "run 2h job under random faults",
            orchestrator::SubmitOptions {
                budget: Some(budget),
            },
        )
        .await
        .unwrap();

    let started = std::time::Instant::now();
    let r = loop {
        let res = o
            .sessions()
            .result(&alice(), &sid, &turn.turn_id)
            .await
            .unwrap();
        if res.status.is_terminal() {
            break res;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "two_hour_random_fault_job stuck: {res:?}"
        );
        tokio::time::sleep(Duration::from_secs(30)).await;
    };

    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert!(
        r.output
            .as_deref()
            .is_some_and(|s| s.contains("two-hour job completed")),
        "expected final summary output, got: {r:?}"
    );
    if short_budget {
        assert!(chunk_runs.load(Ordering::SeqCst) < 12);
        assert_eq!(
            r.error.as_ref().map(|e| e.code.as_str()),
            Some("BUDGET_EXHAUSTED")
        );
    } else {
        assert!(
            chunk_runs.load(Ordering::SeqCst) >= 12,
            "expected 12 ten-minute chunks"
        );
    }
    // Đạt điều kiện: hoàn tất bình thường hoặc dừng có lý do BUDGET_EXHAUSTED (ánh xạ sang TaskStatus::Stopped).
    if let Some(err) = &r.error {
        assert_eq!(err.code, "BUDGET_EXHAUSTED");
    }
    o.shutdown().await.unwrap();
}
