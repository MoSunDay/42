//! Structured automation CLI and deterministic Playbook Runner for OpenCoder Agents.

pub fn cli_version_json() -> String {
    serde_json::json!({
        "name": "xianmeng-cli",
        "protocol_version": shared_proto::PROTOCOL_VERSION,
        "ok": true
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_outputs_valid_single_json() {
        let v: serde_json::Value = serde_json::from_str(&cli_version_json()).unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["protocol_version"], shared_proto::PROTOCOL_VERSION);
    }
}
