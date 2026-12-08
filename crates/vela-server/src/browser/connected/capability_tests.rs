use serde_json::json;

use super::{BrowserCapabilities, capabilities_from_schema};

#[test]
fn schema_probe_requires_the_specific_command_and_event() {
    let capabilities = capabilities_from_schema(&json!({
        "domains": [
            {"name": "Fetch", "commands": [{"name": "enable"}]},
            {
                "name": "Page",
                "commands": [{"name": "setLifecycleEventsEnabled"}],
                "events": []
            },
            {"name": "Storage", "commands": [{"name": "clearData"}]},
            {"name": "Network", "commands": [{"name": "getCookies"}]}
        ]
    }));

    assert_eq!(
        capabilities,
        BrowserCapabilities {
            fetch: false,
            fetch_continue_request: false,
            lifecycle_events: false,
            storage_cookies: false,
            network_cookies: true,
            lp: false,
        }
    );
}

#[test]
fn schema_probe_detects_fetch_failure_and_continuation_separately() {
    let without_fail_request = capabilities_from_schema(&json!({
        "domains": [{"name": "Fetch", "commands": [{"name": "enable"}]}]
    }));
    let with_fail_request = capabilities_from_schema(&json!({
        "domains": [{
            "name": "Fetch",
            "commands": [{"name": "enable"}, {"name": "failRequest"}]
        }]
    }));
    let with_continue_request = capabilities_from_schema(&json!({
        "domains": [{
            "name": "Fetch",
            "commands": [
                {"name": "enable"},
                {"name": "failRequest"},
                {"name": "continueRequest"}
            ]
        }]
    }));

    assert!(!without_fail_request.fetch);
    assert!(with_fail_request.fetch);
    assert!(!with_fail_request.fetch_continue_request);
    assert!(with_continue_request.fetch);
    assert!(with_continue_request.fetch_continue_request);
}
