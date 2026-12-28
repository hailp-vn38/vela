use serde_json::json;

use super::{normalize_tool_parameters, require_project_id};
use crate::{
    FailureKind, GatewayLease, GatewayVendor,
    wire::{new_call_detail_sink, take_call_detail},
};

#[test]
fn nullable_type_unions_become_a_single_type_with_nullable() {
    let normalized = normalize_tool_parameters(&json!({
        "type": "object",
        "properties": {
            "session_id": { "type": ["string", "null"] },
            "type": { "type": "string" },
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "count": { "type": ["null", "integer"] } }
                }
            }
        },
        "required": ["type"]
    }));

    assert_eq!(
        normalized,
        json!({
            "type": "object",
            "properties": {
                "session_id": { "type": "string", "nullable": true },
                "type": { "type": "string" },
                "items": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "count": { "type": "integer", "nullable": true } }
                    }
                }
            },
            "required": ["type"]
        })
    );
}

#[test]
fn a_lease_without_a_project_is_refused_before_sending() {
    let mut lease = GatewayLease {
        account_key: "acc".to_owned(),
        vendor: GatewayVendor::Gemini,
        access_token: secrets::secrets::SecretString::new("tok".to_owned()),
        base_url: String::new(),
        extra_headers: Vec::new(),
        account_context_id: Some("  ".to_owned()),
    };
    let sink = new_call_detail_sink();
    assert_eq!(
        require_project_id(&lease, &sink),
        Err(FailureKind::Rejected)
    );
    assert!(take_call_detail(&sink).is_some_and(|d| d.contains("no Code Assist project")));

    lease.account_context_id = Some("proj".to_owned());
    assert_eq!(require_project_id(&lease, &sink), Ok("proj"));
}
