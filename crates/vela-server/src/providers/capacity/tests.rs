use super::*;

fn config(extra: &str) -> AppConfig {
    toml::from_str(&format!(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"

{extra}
"#
    ))
    .expect("the capacity configuration parses")
}

const LOCAL_PROVIDERS: &str = r#"
[workers.vad]
max_workers = 4
[workers.asr]
max_workers = 2
[workers.tts]
max_workers = 2

[runtime.onnx.threads]
silero_onnx = 1
zipformer_sherpa = 2
zerotts_onnx = 3

"#;

#[test]
fn every_kind_resolves_logical_and_global_capacity_from_one_place() {
    let plan = CapacityPlan::new(&config(
        "[workers.vad]\nmax_workers = 5\n[workers.asr]\nmax_workers = 3\n\
         [workers.tts]\nmax_workers = 4\n[limits]\nllm_concurrency = 6\ntts_concurrency = 2\n",
    ));

    assert_eq!(plan.logical(CapacityKind::Vad), 5);
    assert_eq!(plan.logical(CapacityKind::Asr), 3);
    assert_eq!(plan.logical(CapacityKind::Tts), 4);
    assert_eq!(plan.logical(CapacityKind::Llm), 6);
    assert_eq!(plan.logical(CapacityKind::Speaker), 1);
    assert_eq!(plan.global(CapacityKind::Tts), 2);
    assert_eq!(plan.global(CapacityKind::Asr), 3);
    assert_eq!(CapacityKind::parse("tts"), Some(CapacityKind::Tts));
    assert_eq!(CapacityKind::parse("embedding"), None);
}

#[test]
fn voice_admission_wait_defaults_to_one_second() {
    let plan = CapacityPlan::new(&config(
        "[limits]\nllm_concurrency = 2\ntts_concurrency = 2\n",
    ));

    assert_eq!(
        plan.voice_admission_wait(),
        Some(Duration::from_millis(1_000))
    );
}

#[test]
fn zero_voice_admission_wait_disables_waiting() {
    let plan = CapacityPlan::new(&config("[limits]\nvoice_admission_wait_ms = 0\n"));

    assert_eq!(plan.voice_admission_wait(), None);
}

#[test]
fn voice_admission_wait_has_a_ten_second_upper_bound() {
    let plan = CapacityPlan::new(&config("[limits]\nvoice_admission_wait_ms = 10_001\n"));

    assert_eq!(plan.validate(), Err(CapacityError::VoiceAdmissionWait));
}

#[test]
fn physical_width_follows_logical_capacity_unless_the_adapter_fixes_replicas() {
    let plan = CapacityPlan::for_host(
        &config("[workers.tts]\nmax_workers = 3\n"),
        HostBudget { cores: 1 },
    );

    assert_eq!(
        plan.physical(
            CapacityKind::Tts,
            "zerotts_onnx",
            PhysicalCapacity::FollowsLogicalCapacity
        ),
        3
    );
    assert_eq!(
        plan.physical(
            CapacityKind::Tts,
            "zerotts_onnx",
            PhysicalCapacity::Replicas(1)
        ),
        1
    );
    assert_eq!(
        plan.physical(
            CapacityKind::Tts,
            "zerotts_onnx",
            PhysicalCapacity::Replicas(0)
        ),
        1
    );
}

#[test]
fn worker_settings_carry_the_voice_reservation_and_an_optional_physical_width() {
    let plan = CapacityPlan::new(&config(
        "[workers.asr]\nmax_workers = 3\ncommand_queue_capacity = 7\nfinal_timeout_ms = 900\n\
         cleanup_grace_ms = 40\n[tts]\ntimeout_ms = 1200\n",
    ));

    let asr = plan.worker(WorkerPool::Asr, None);
    assert_eq!(asr.max_workers, 3);
    assert_eq!(asr.voice_reserved_capacity, VOICE_RESERVED_CAPACITY);
    assert_eq!(asr.command_capacity, 7);
    assert_eq!(asr.final_timeout, Duration::from_millis(900));
    assert_eq!(asr.cleanup_grace, Duration::from_millis(40));
    assert_eq!(plan.worker(WorkerPool::Asr, Some(1)).max_workers, 1);
    assert_eq!(
        plan.worker(WorkerPool::Tts, None).final_timeout,
        Duration::from_millis(1200)
    );
    assert!(plan.worker(WorkerPool::Vad, None).validate().is_ok());
}

#[test]
fn validation_rejects_any_zero_worker_capacity_or_timeout() {
    assert!(CapacityPlan::new(&config("")).validate().is_ok());
    for broken in [
        "[workers.vad]\nmax_workers = 0\n",
        "[workers.vad]\nreset_timeout_ms = 0\n",
        "[workers.asr]\ncommand_queue_capacity = 0\n",
        "[workers.asr]\nfinal_timeout_ms = 0\n",
        "[workers.tts]\nmax_workers = 0\n",
        "[workers.tts]\ncleanup_grace_ms = 0\n",
    ] {
        assert_eq!(
            CapacityPlan::new(&config(broken)).validate(),
            Err(CapacityError::Workers),
            "{broken}"
        );
    }
}

#[test]
fn a_tts_pool_wider_than_the_process_quota_is_reported() {
    let plan = CapacityPlan::for_host(
        &config("[workers.tts]\nmax_workers = 4\n[limits]\ntts_concurrency = 2\n"),
        HostBudget { cores: 64 },
    );

    assert_eq!(
        plan.warnings(),
        vec![CapacityWarning::TtsPoolExceedsConcurrency {
            pool: 4,
            concurrency: 2
        }]
    );
}

#[test]
fn host_budget_policy_narrows_only_local_tts_pools_to_what_the_cores_can_run() {
    let budget = format!("{LOCAL_PROVIDERS}\n[limits]\ntts_concurrency = 4\n").replace(
        "[workers.tts]\nmax_workers = 2",
        "[workers.tts]\nmax_workers = 4\nreplicas = \"host_budget\"",
    );
    let config = config(&budget);
    let plan = CapacityPlan::for_host(&config, HostBudget { cores: 7 });
    let follows = PhysicalCapacity::FollowsLogicalCapacity;

    // ZeroTTS uses 3 threads per session: 7 cores hold 2 sessions.
    assert_eq!(plan.physical(CapacityKind::Tts, "zerotts_onnx", follows), 2);
    // Remote TTS and fixed replicas keep their width.
    assert_eq!(plan.physical(CapacityKind::Tts, "edge_tts", follows), 4);
    assert_eq!(
        plan.physical(
            CapacityKind::Tts,
            "zerotts_onnx",
            PhysicalCapacity::Replicas(3)
        ),
        3
    );
    // Pinned VAD and ASR pools never shrink.
    assert_eq!(
        plan.physical(CapacityKind::Asr, "zipformer_sherpa", follows),
        2
    );
    // At least one session survives on a host smaller than one session.
    let tiny = CapacityPlan::for_host(&config, HostBudget { cores: 2 });
    assert_eq!(tiny.physical(CapacityKind::Tts, "zerotts_onnx", follows), 1);
}

#[test]
fn logical_replicas_remain_the_default() {
    let plan = CapacityPlan::for_host(&config(LOCAL_PROVIDERS), HostBudget { cores: 1 });

    assert_eq!(
        plan.physical(
            CapacityKind::Tts,
            "zerotts_onnx",
            PhysicalCapacity::FollowsLogicalCapacity
        ),
        2
    );
}

#[test]
fn a_shared_onnx_runtime_pool_must_have_a_usable_width() {
    for threads in [0, 129] {
        let plan = CapacityPlan::new(&config(&format!(
            "[runtime.onnx]\nshared_pool_threads = {threads}\n"
        )));
        assert_eq!(plan.validate(), Err(CapacityError::SharedPoolThreads));
    }
}

#[test]
fn adapters_declare_whether_they_run_on_the_onnx_runtime_environment() {
    use crate::providers::local_uses_onnx_runtime;
    for adapter in [
        "silero_onnx",
        "kokoro_vi_onnx",
        "kokoro_vi_lite_onnx",
        "vifasttts_onnx",
        "vieneu",
        "zerotts_onnx",
    ] {
        assert!(local_uses_onnx_runtime(adapter), "{adapter}");
    }
    for adapter in [
        "zipformer_sherpa",
        "gipformer_sherpa_offline",
        "sensevoice_sherpa_offline",
        "campplus_sherpa",
        "edge_tts",
    ] {
        assert!(!local_uses_onnx_runtime(adapter), "{adapter}");
    }
}

#[test]
fn inference_api_with_fewer_than_three_llm_slots_is_reported() {
    let host = HostBudget { cores: 64 };
    let inference_api = |llm_concurrency: usize| {
        config(&format!(
            "[api]\nenabled = true\ninference_api_enabled = true\n[limits]\nllm_concurrency = {llm_concurrency}\n"
        ))
    };
    for llm_concurrency in [1, 2] {
        assert!(
            CapacityPlan::for_host(&inference_api(llm_concurrency), host)
                .warnings()
                .contains(&CapacityWarning::InferenceApiConcurrency { llm_concurrency }),
            "llm_concurrency = {llm_concurrency}"
        );
    }
    assert!(
        !CapacityPlan::for_host(&inference_api(3), host)
            .warnings()
            .iter()
            .any(|warning| matches!(warning, CapacityWarning::InferenceApiConcurrency { .. })),
        "three LLM slots leave /v1 two"
    );
}

#[test]
fn inference_api_off_is_not_reported_whatever_the_llm_concurrency() {
    let plan = CapacityPlan::for_host(
        &config(
            "[api]\nenabled = true\ninference_api_enabled = false\n[limits]\nllm_concurrency = 1\n",
        ),
        HostBudget { cores: 64 },
    );

    assert!(
        !plan
            .warnings()
            .iter()
            .any(|warning| matches!(warning, CapacityWarning::InferenceApiConcurrency { .. }))
    );
}

fn fitted(text: &str, cores: usize) -> OnnxRuntimeConfig {
    let mut onnx = config(text).runtime.onnx;
    fit_onnx_threads(&mut onnx, text, HostBudget { cores });
    onnx
}

#[test]
fn unset_onnx_threads_take_at_most_half_the_cores() {
    for (cores, four_by_default, two_by_default) in [(1, 1, 1), (2, 1, 1), (4, 2, 2), (16, 4, 2)] {
        let onnx = fitted("", cores);
        for adapter in [
            "gipformer_sherpa_offline",
            "sensevoice_sherpa_offline",
            "bambu_onnx",
        ] {
            assert_eq!(
                onnx.threads_for(adapter),
                four_by_default,
                "{adapter} on {cores}"
            );
        }
        for adapter in ["zipformer_sherpa", "zerotts_onnx", "vieneu"] {
            assert_eq!(
                onnx.threads_for(adapter),
                two_by_default,
                "{adapter} on {cores}"
            );
        }
        assert_eq!(onnx.threads_for("silero_onnx"), 1);
    }
}

#[test]
fn onnx_threads_written_in_the_file_are_kept_on_a_small_host() {
    for text in [
        "[runtime.onnx.threads]\nbambu_onnx = 4\n",
        "[runtime.onnx]\nthreads.bambu_onnx = 4\n",
    ] {
        let onnx = fitted(text, 4);

        assert_eq!(onnx.threads_for("bambu_onnx"), 4);
        assert_eq!(onnx.threads_for("gipformer_sherpa_offline"), 2);
    }
}
