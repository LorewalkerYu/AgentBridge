use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    Unavailable,
    Missing,
    Registered,
    DifferentPort,
    Conflict,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Check,
    Register,
    Remove,
}

// Only accept exact addresses that AgentBridge itself would generate.
pub fn local_endpoint(value: &str) -> bool {
    exact_endpoint(value, "127.0.0.1")
}

pub fn exact_endpoint(value: &str, host: &str) -> bool {
    value
        .strip_prefix(&format!("http://{host}:"))
        .and_then(|s| s.strip_suffix("/mcp"))
        .and_then(|s| s.parse::<u16>().ok())
        .is_some_and(|port| port != 0 && value == format!("http://{host}:{port}/mcp"))
}
