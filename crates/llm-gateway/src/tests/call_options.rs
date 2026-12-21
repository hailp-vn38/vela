//! Call options come from the catalog row, with the request's overrides merged in the way the
//! old provider line merged them (`effective_generation`).

use llm_types::GenerationOverrides;

use crate::{
    CallMode, GatewayModel, GatewayModelSettings, GatewayVendor, ModelRef, gateway::CallOptions,
};

fn row(model_ref: &str, edit: impl FnOnce(&mut GatewayModelSettings)) -> GatewayModel {
    let mut settings = GatewayModelSettings::new(
        ModelRef::parse(model_ref).expect("model ref"),
        "Display".to_owned(),
    );
    edit(&mut settings);
    GatewayModel {
        id: 1,
        settings,
        created_at: 0,
        updated_at: 0,
    }
}

fn overrides(
    max_tokens: Option<u32>,
    temperature: Option<u16>,
    effort: Option<&str>,
) -> GenerationOverrides {
    GenerationOverrides {
        max_tokens,
        temperature_percent: temperature,
        reasoning_effort: effort.map(str::to_owned),
    }
}

#[test]
fn row_supplies_every_option_when_the_request_overrides_nothing() {
    let row = row("gm/gemini-3-pro", |s| {
        s.max_tokens = Some(8192);
        s.temperature_percent = Some(70);
        s.reasoning_effort = Some("high".to_owned());
    });

    let options = CallOptions::from_model(&row, None, CallMode::default());

    assert_eq!(options.bound_vendor, GatewayVendor::Gemini);
    assert_eq!(options.model, "gemini-3-pro");
    assert_eq!(options.base_url, None);
    assert_eq!(options.max_tokens, Some(8192));
    assert_eq!(options.temperature_percent, Some(70));
    assert_eq!(options.reasoning_effort.as_deref(), Some("high"));
    assert!(!options.strict_completion);
}

#[test]
fn request_overrides_win_over_the_row_within_its_limits() {
    let row = row("cx/gpt-6-luna", |s| {
        s.max_tokens = Some(4096);
        s.temperature_percent = Some(50);
        s.reasoning_effort = Some("low".to_owned());
    });
    let request = overrides(Some(1024), Some(120), Some("high"));

    let options = CallOptions::from_model(&row, Some(&request), CallMode::default());

    assert_eq!(options.max_tokens, Some(1024));
    assert_eq!(options.temperature_percent, Some(120));
    assert_eq!(options.reasoning_effort.as_deref(), Some("high"));
}

#[test]
fn request_max_tokens_is_capped_by_the_row() {
    let row = row("cx/gpt-6-luna", |s| s.max_tokens = Some(2048));
    let request = overrides(Some(9000), None, None);

    let options = CallOptions::from_model(&row, Some(&request), CallMode::default());

    assert_eq!(options.max_tokens, Some(2048));
}

#[test]
fn invalid_request_effort_falls_back_to_the_row() {
    let row = row("cx/gpt-6-luna", |s| {
        s.reasoning_effort = Some("medium".to_owned())
    });
    let request = overrides(None, None, Some("extreme"));

    let options = CallOptions::from_model(&row, Some(&request), CallMode::default());

    assert_eq!(options.reasoning_effort.as_deref(), Some("medium"));
}

#[test]
fn force_reasoning_fills_only_an_empty_effort() {
    let empty = row("cx/gpt-6-luna", |_| {});
    let set = row("cx/gpt-6-luna", |s| {
        s.reasoning_effort = Some("high".to_owned())
    });
    let force = CallMode {
        force_reasoning: true,
        ..CallMode::default()
    };

    let filled = CallOptions::from_model(&empty, None, force);
    let kept = CallOptions::from_model(&set, None, force);

    assert_eq!(filled.reasoning_effort.as_deref(), Some("medium"));
    assert_eq!(kept.reasoning_effort.as_deref(), Some("high"));
}

#[test]
fn strict_completion_comes_from_the_mode() {
    let row = row("cx/gpt-6-luna", |_| {});
    let strict = CallMode {
        strict_completion: true,
        ..CallMode::default()
    };

    assert!(CallOptions::from_model(&row, None, strict).strict_completion);
    assert!(!CallOptions::from_model(&row, None, CallMode::default()).strict_completion);
}

/// The agent route merged overrides as they came, before the gateway provider took over. That law
/// stays on the route: no cap at the row's max or context limit, and no effort check.
#[test]
fn route_overrides_replace_the_row_without_a_cap() {
    let row = row("gm/gemini-3-pro", |s| {
        s.max_tokens = Some(512);
        s.context_limit_tokens = Some(1_000);
    });
    let request = overrides(Some(5_000), None, None);
    let verbatim = CallMode {
        verbatim_overrides: true,
        ..CallMode::default()
    };

    let route = CallOptions::from_model(&row, Some(&request), verbatim);
    let capped = CallOptions::from_model(&row, Some(&request), CallMode::default());

    assert_eq!(route.max_tokens, Some(5_000));
    assert_eq!(capped.max_tokens, Some(512));
}

#[test]
fn route_overrides_keep_an_effort_the_row_would_not_accept() {
    let row = row("gm/gemini-3-pro", |s| {
        s.reasoning_effort = Some("low".to_owned())
    });
    let request = overrides(None, None, Some("bogus"));
    let verbatim = CallMode {
        verbatim_overrides: true,
        ..CallMode::default()
    };

    let route = CallOptions::from_model(&row, Some(&request), verbatim);
    let checked = CallOptions::from_model(&row, Some(&request), CallMode::default());

    assert_eq!(route.reasoning_effort.as_deref(), Some("bogus"));
    assert_eq!(checked.reasoning_effort.as_deref(), Some("low"));
}
