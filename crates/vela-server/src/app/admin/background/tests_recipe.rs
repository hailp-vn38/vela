//! Admin HTTP for recipe Tasks, run end to end against a fake `yt-dlp` and a scripted model.

use std::{sync::Arc, time::Duration};

use orchestrator::{
    AgentDefinition, AgentMode, CreateTask, Orchestrator, OrchestratorConfig, ScopeFilter,
    TaskRecipeRequest, TaskStatus, test_support::ScriptedGateway,
};

use crate::{
    app::{AppState, admin_web_token, router_with_state},
    config::{AppConfig, OrchestratorSectionConfig},
    database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
    services::task_flow::{
        PLAYLIST_COMPLETION_TOOL, PLAYLIST_DOMAIN_SELECTOR, PlaylistSourcesRecipe,
        TopicSelectionCompletionTool, collection_ledger,
        tools::sources::collection_host_tools_with_ytdlp,
    },
};

const FAKE_YTDLP: &str = "#!/bin/sh\nif [ \"$1\" = \"--flat-playlist\" ]; then case \"$*\" in *fail*) exit 1;; *mixed*) printf 'bad\\tBad Video\\nvidmix\\tGood Video\\n';; *max*) i=1; while [ $i -le 50 ]; do printf 'maxvid%02d\\tLong Playlist Video %02d\\n' $i $i; i=$((i + 1)); done;; *youtu.be/one*) printf 'vidone\\tVideo One\\n';; *youtu.be/two*) printf 'vidtwo\\tVideo Two\\n';; *) printf 'vid123\\tSample Video\\n';; esac; exit 0; fi\nvideo=''\nfor arg in \"$@\"; do case \"$arg\" in *watch?v=*) video=\"${arg##*watch?v=}\";; esac; done\nprintf '%s\\n' \"$video\" >> 'CALLS_LOG_PATH'\ncase \"$video\" in bad) exit 1;; esac\nout=''\nwhile [ \"$#\" -gt 0 ]; do if [ \"$1\" = \"-o\" ]; then out=\"$2\"; shift 2; else shift; fi; done\ndir=\"${out%/*}\"\nmkdir -p \"$dir\"\ncat > \"$dir/$video.en-orig.vtt\" <<VTT\nWEBVTT\n\n00:00:00.000 --> 00:00:02.000\nA useful source transcript for $video.\nVTT\n";

async fn wait_terminal(orchestrator: &Orchestrator, id: &str, attempts: u32) -> orchestrator::Task {
    for _ in 0..attempts {
        let task = orchestrator
            .tasks()
            .get(id, &ScopeFilter::Any)
            .await
            .unwrap();
        if task.status.is_terminal() {
            return task;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    orchestrator
        .tasks()
        .get(id, &ScopeFilter::Any)
        .await
        .unwrap()
}

fn sources_in(vault: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(vault.join("sources/youtube/playlist"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect()
}

#[tokio::test]
async fn recipe_admin_http_lists_validates_and_runs_playlist_recipe() {
    let temp = std::env::temp_dir().join(format!("admin-recipe-http-{}", uuid::Uuid::new_v4()));
    let vault = temp.join("vault");
    let ytdlp_calls = temp.join("ytdlp-calls.log");
    std::fs::create_dir_all(&temp).unwrap();
    let fake_ytdlp = temp.join("yt-dlp");
    std::fs::write(
        &fake_ytdlp,
        FAKE_YTDLP.replace("CALLS_LOG_PATH", &ytdlp_calls.display().to_string()),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake_ytdlp, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let config: AppConfig = toml::from_str(&format!("[server]\nbind='127.0.0.1:0'\npublic_ws_url='ws://127.0.0.1:0/voice/v1/'\n[database]\nurl='sqlite://{}?mode=rwc'\n[provider_defaults]\nvad='test'\nasr='test'\nllm='test'\ntts='test'\n[api]\nenabled=true\njwt_secret='recipe-test-jwt-signing-secret-0123456789'\n", temp.join("server.db").display())).unwrap();
    let wiki = wiki::Wiki::builder(wiki::WikiConfig::new(&vault))
        .open()
        .unwrap();
    let db = Database::connect(&config.database).await.unwrap();
    let resolver: Arc<dyn SecretResolver> = Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap());
    let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config.clone(),
        Arc::new(ProviderSet::unavailable()),
        Some(db),
        resolver,
        RuntimeLifecycle::from_config(&config),
    );
    Arc::make_mut(&mut state.config).wiki.vault_dir = vault.clone();
    let _ = state.wiki.set(wiki.clone());
    let ledger = collection_ledger(&state).expect("database is open");

    let orchestrator_config = OrchestratorSectionConfig {
        work_dir: temp.join("work"),
        ..Default::default()
    };
    let mut host_tools = collection_host_tools_with_ytdlp(
        &orchestrator_config,
        wiki,
        ledger.clone(),
        Arc::new(|_path| {}),
        &fake_ytdlp,
    );
    host_tools.push(Arc::new(TopicSelectionCompletionTool));
    let selector = AgentDefinition::new(PLAYLIST_DOMAIN_SELECTOR, "fake", "gpt-test")
        .with_mode(AgentMode::Subagent)
        .with_instructions("test")
        .with_allowed_tools([PLAYLIST_COMPLETION_TOOL])
        .with_steps(4);
    let gateway = ScriptedGateway::new();
    let orchestrator = Arc::new(
        Orchestrator::builder(OrchestratorConfig::new(temp.join("orch")))
            .gateway(gateway.clone())
            .agents(vec![selector])
            .host_tools(host_tools)
            .recipes(vec![Arc::new(PlaylistSourcesRecipe::default())])
            .build()
            .await
            .unwrap(),
    );
    state.orchestrator = Some(Arc::clone(&orchestrator));
    admin_web_token::seed_default_admin_password(state.database.as_ref().unwrap().pool()).await;
    let router = router_with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::new();
    let web_token =
        admin_web_token::admin_web_token(&client, base.trim_end_matches("/api/admin")).await;

    let list = client
        .get(format!("{base}/background/recipes"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), reqwest::StatusCode::OK);
    let listed_recipes: serde_json::Value = list.json().await.unwrap();
    assert_eq!(listed_recipes["items"][0]["id"], "playlist_sources");
    assert_eq!(
        listed_recipes["items"][0]["outline"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(listed_recipes["items"][0]["outline"][2]["kind"], "agent");

    let enqueue_topic_selection = || {
        gateway.push_tool_calls(
            "",
            vec![(
                "topic-selection",
                PLAYLIST_COMPLETION_TOOL,
                serde_json::json!({"domain":"youtube", "topic":"playlist"}),
            )],
        );
        gateway.push_text_with_usage(r#"{"domain":"youtube","topic":"playlist"}"#, 12, 4);
    };
    let create_job = |body: serde_json::Value| {
        let request = client
            .post(format!("{base}/jobs"))
            .bearer_auth(&web_token)
            .json(&body);
        async move { request.send().await.unwrap() }
    };
    let playlist =
        |url: &str| serde_json::json!({"recipe":{"id":"playlist_sources","params":{"url":url}}});

    let invalid = create_job(playlist("file:///private/list")).await;
    assert_eq!(invalid.status(), reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(
        invalid.json::<serde_json::Value>().await.unwrap()["error"]["validation_path"],
        "params.url"
    );

    enqueue_topic_selection();
    let created = create_job(playlist("https://www.youtube.com/playlist?list=PL1")).await;
    assert_eq!(created.status(), reqwest::StatusCode::CREATED);
    let job: serde_json::Value = created.json().await.unwrap();
    assert_eq!(job["title"], "Thu thập playlist · tối đa 50 video");
    let id = job["id"].as_str().unwrap();
    let task = wait_terminal(&orchestrator, id, 100).await;
    assert_eq!(task.status, TaskStatus::Completed, "{task:?}");
    let detail = orchestrator
        .tasks()
        .detail(id, &ScopeFilter::Any)
        .await
        .unwrap();
    let projected = crate::services::task_flow::project_task_to_admin_job(&task, Some(&detail));
    let budget = &projected["budget_used"];
    assert!(
        budget["input_tokens"].as_u64().unwrap_or(0)
            + budget["output_tokens"].as_u64().unwrap_or(0)
            > 0,
        "{budget}"
    );
    let files = sources_in(&vault);
    assert_eq!(files.len(), 1);
    let source = std::fs::read_to_string(&files[0]).unwrap();
    assert!(source.contains("A useful source transcript for vid123."));
    assert_eq!(
        ledger.deferred_video_ids().await.unwrap(),
        ["vid123"],
        "default false must durably defer Wiki Auto-Flow"
    );

    enqueue_topic_selection();
    let video_list = create_job(serde_json::json!({
        "title": "Video URL batch",
        "recipe": {"id":"playlist_sources", "params": {
            "video_urls":["https://youtu.be/one", "https://youtu.be/two"],
            "ingest_to_wiki":true
        }}
    }))
    .await;
    assert_eq!(video_list.status(), reqwest::StatusCode::CREATED);
    let video_list_job: serde_json::Value = video_list.json().await.unwrap();
    assert_eq!(video_list_job["title"], "Video URL batch");
    let video_list_task =
        wait_terminal(&orchestrator, video_list_job["id"].as_str().unwrap(), 200).await;
    assert_eq!(video_list_task.status, TaskStatus::Completed);
    let list_sources: Vec<String> = sources_in(&vault)
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    assert!(list_sources.iter().any(|source| source.contains("vidone")));
    assert!(list_sources.iter().any(|source| source.contains("vidtwo")));
    assert_eq!(
        ledger.deferred_video_ids().await.unwrap(),
        ["vid123"],
        "ingest=true must leave listed videos eligible for Auto-Flow"
    );

    enqueue_topic_selection();
    let mixed = create_job(playlist("https://www.youtube.com/playlist?list=mixed")).await;
    assert_eq!(mixed.status(), reqwest::StatusCode::CREATED);
    let mixed_job: serde_json::Value = mixed.json().await.unwrap();
    let mixed_task = wait_terminal(&orchestrator, mixed_job["id"].as_str().unwrap(), 200).await;
    assert_eq!(mixed_task.status, TaskStatus::Completed);
    let bad_attempts = std::fs::read_to_string(&ytdlp_calls)
        .unwrap()
        .lines()
        .filter(|line| *line == "bad")
        .count();
    assert_eq!(
        bad_attempts, 6,
        "three bounded ledger attempts each try the two subtitle language variants"
    );
    let mixed_sources = sources_in(&vault);
    assert_eq!(
        mixed_sources.len(),
        4,
        "the failed sibling must not prevent the good video from being saved"
    );
    assert!(
        mixed_sources
            .iter()
            .any(|path| std::fs::read_to_string(path).unwrap().contains("vidmix"))
    );

    enqueue_topic_selection();
    let failed = create_job(playlist("https://www.youtube.com/playlist?list=fail")).await;
    assert_eq!(failed.status(), reqwest::StatusCode::CREATED);
    let failed_job: serde_json::Value = failed.json().await.unwrap();
    let failed_task = wait_terminal(&orchestrator, failed_job["id"].as_str().unwrap(), 100).await;
    assert_eq!(failed_task.status, TaskStatus::Failed);
    assert_eq!(
        failed_task.error_code.as_deref(),
        Some("RECIPE_STEP_FAILED")
    );

    enqueue_topic_selection();
    let max_playlist_task = orchestrator
        .tasks()
        .create(CreateTask {
            recipe: Some(TaskRecipeRequest {
                id: "playlist_sources".into(),
                params: serde_json::json!({
                    "url":"https://www.youtube.com/playlist?list=max",
                    "max_videos":50
                }),
            }),
            ..CreateTask::new("", "")
        })
        .await
        .unwrap();
    assert_eq!(
        max_playlist_task.title,
        "Thu thập playlist · tối đa 50 video"
    );
    let max_task = wait_terminal(&orchestrator, &max_playlist_task.id, 300).await;
    assert_eq!(
        max_task.status,
        TaskStatus::Completed,
        "maximum playlist should complete without hitting the step cap: {max_task:?}"
    );
    assert_eq!(sources_in(&vault).len(), 54);

    server.abort();
    let _ = std::fs::remove_dir_all(&temp);
}
