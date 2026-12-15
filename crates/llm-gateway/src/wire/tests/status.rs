use crate::{
    FailureKind, GatewayVendor,
    wire::{adapter_for, classify_codex_status, classify_default_status, classify_gemini_status},
};

#[test]
fn adapter_lookup_covers_http_vendors_and_excludes_muse() {
    for vendor in [
        GatewayVendor::Anthropic,
        GatewayVendor::OpenaiCodex,
        GatewayVendor::Gemini,
        GatewayVendor::GithubCopilot,
    ] {
        assert!(adapter_for(vendor).is_some());
    }
    assert!(adapter_for(GatewayVendor::Muse).is_none());
}

#[test]
fn anthropic_and_copilot_status_matrix_matches_existing_http_semantics() {
    for adapter_name in ["anthropic", "copilot"] {
        assert_eq!(
            classify_default_status(401, None),
            FailureKind::Unauthorized,
            "{adapter_name}"
        );
        assert_eq!(
            classify_default_status(403, None),
            FailureKind::Unauthorized,
            "{adapter_name}"
        );
        assert_eq!(
            classify_default_status(408, None),
            FailureKind::Fatal,
            "{adapter_name}"
        );
        assert_eq!(
            classify_default_status(429, Some(30)),
            FailureKind::RateLimited {
                retry_after_secs: Some(30)
            },
            "{adapter_name} with retry-after"
        );
        assert_eq!(
            classify_default_status(429, None),
            FailureKind::RateLimited {
                retry_after_secs: None
            },
            "{adapter_name} without retry-after"
        );
        assert_eq!(
            classify_default_status(500, None),
            FailureKind::Transient,
            "{adapter_name}"
        );
        assert_eq!(
            classify_default_status(400, None),
            FailureKind::Rejected,
            "{adapter_name}"
        );
    }
}

#[test]
fn codex_status_matrix_preserves_its_authentication_semantics() {
    assert_eq!(classify_codex_status(401, None), FailureKind::Unauthorized);
    assert_eq!(classify_codex_status(403, None), FailureKind::Unauthorized);
    assert_eq!(classify_codex_status(408, None), FailureKind::Fatal);
    assert_eq!(
        classify_codex_status(429, Some(30)),
        FailureKind::RateLimited {
            retry_after_secs: Some(30)
        }
    );
    assert_eq!(
        classify_codex_status(429, None),
        FailureKind::RateLimited {
            retry_after_secs: None
        }
    );
    assert_eq!(classify_codex_status(500, None), FailureKind::Transient);
    assert_eq!(classify_codex_status(400, None), FailureKind::Rejected);
}

#[test]
fn gemini_403_remains_rejected_while_other_statuses_use_default_policy() {
    assert_eq!(classify_gemini_status(401, None), FailureKind::Unauthorized);
    assert_eq!(classify_gemini_status(403, None), FailureKind::Rejected);
    assert_eq!(classify_gemini_status(408, None), FailureKind::Fatal);
    assert_eq!(
        classify_gemini_status(429, Some(30)),
        FailureKind::RateLimited {
            retry_after_secs: Some(30)
        }
    );
    assert_eq!(
        classify_gemini_status(429, None),
        FailureKind::RateLimited {
            retry_after_secs: None
        }
    );
    assert_eq!(classify_gemini_status(500, None), FailureKind::Transient);
    assert_eq!(classify_gemini_status(400, None), FailureKind::Rejected);
}
