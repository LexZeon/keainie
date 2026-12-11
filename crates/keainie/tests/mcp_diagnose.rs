use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn request(root: &Path, enabled: &str, name: &str, params: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_keainie"))
        .arg("mcp")
        .env_clear()
        .env("HOME", root)
        .env("KEAINIE_HOME", root)
        .env("KEAINIE_MCP_DIAGNOSE", enabled)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let message = json!({"id": 1, "jsonrpc": "2.0", "method": name, "params": params});
    writeln!(child.stdin.take().unwrap(), "{message}").unwrap();
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success());
    serde_json::from_slice(&done.stdout).unwrap()
}

#[test]
fn diagnose_is_opt_in_read_only_and_redacted() {
    let root = std::env::temp_dir().join(format!("keainie-mcp-diag-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(root.join("logs")).unwrap();
    std::fs::write(
        root.join("logs/private-name.log"),
        "err:module:import_dll failed c0000135 --password=synthetic-secret mail person@example.org\n",
    )
    .unwrap();
    std::os::unix::fs::symlink("missing", root.join("logs/ignored.log")).unwrap();
    let available = |flag| request(&root, flag, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().clone();
    let disabled = available("0");
    assert!(disabled.iter().all(|t| t["name"] != "diagnose"));
    assert_eq!(available("true"), disabled);
    assert_eq!(request(&root, "0", "tools/call", json!({"name":"diagnose"}))["error"]["code"], -32602);
    let enabled = available("1");
    assert_eq!(enabled.len(), disabled.len() + 1);
    let tool = enabled.iter().find(|t| t["name"] == "diagnose").unwrap();
    assert_eq!(tool["annotations"]["readOnlyHint"], true);
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    let result = request(&root, "1", "tools/call", json!({"name":"diagnose","arguments":{}}));
    assert_eq!(result["result"]["isError"], false);
    let text = result["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        !text.contains("synthetic-secret") && !text.contains("person@example.org") && !text.contains("private-name")
    );
    let report: Value = serde_json::from_str(text).unwrap();
    let logs = report["recent_logs"].as_array().unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0]["error_lines"], 1);
    assert_eq!(logs[0]["credential_redacted"], true);
    assert_eq!(logs[0]["privacy_redacted"], true);
    assert!(logs[0]["codes"].as_array().unwrap().contains(&json!("c0000135")));
    for arguments in [json!({"path":"unused"}), json!({"out":"unused"}), json!(["unused"])] {
        assert_eq!(
            request(&root, "1", "tools/call", json!({"name":"diagnose", "arguments":arguments}))["result"]["isError"],
            true
        );
    }
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn diagnose_reads_only_managed_records_and_single_link_logs() {
    use keainie_core::{EnvConfig, Home, RuntimeKind, RuntimeManifest};
    let root = std::env::temp_dir().join(format!("keainie-mcp-records-{}", std::process::id()));
    let home = Home::at(&root);
    home.ensure().unwrap();
    let mut cfg = EnvConfig::new("private-game", "private-runtime").unwrap();
    cfg.env.insert("CUSTOM_TOKEN".into(), "private-config-value".into());
    cfg.dpi = 144;
    cfg.save(&home.env_dir("private-game").unwrap()).unwrap();
    let runtime = home.runtimes().join("private-runtime");
    std::fs::create_dir(&runtime).unwrap();
    let manifest = RuntimeManifest {
        id: "private-runtime".into(),
        kind: RuntimeKind::Wine,
        version: "private-build".into(),
        source: "private-source".into(),
        sha256: "x".into(),
        entry: "unused".into(),
    };
    std::fs::write(runtime.join(keainie_core::runtime::MANIFEST_FILE), serde_json::to_vec(&manifest).unwrap()).unwrap();
    std::os::unix::fs::symlink("private-game", home.envs().join("extra")).unwrap();
    let data = home.logs().join("letter.txt");
    std::fs::write(&data, "err: c0000005").unwrap();
    std::fs::hard_link(&data, home.logs().join("copy.log")).unwrap();
    std::os::unix::fs::symlink("letter.txt", home.logs().join("alias.log")).unwrap();
    let get = |r: &Path| request(r, "1", "tools/call", json!({"name":"diagnose"}));
    let response = get(&root);
    assert_eq!(response["result"]["isError"], false);
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("private-") && !text.contains("CUSTOM_TOKEN"));
    let report: Value = serde_json::from_str(text).unwrap();
    assert_eq!(report["recent_logs"], json!([]));
    assert_eq!(report["environments"].as_array().unwrap().len(), 1);
    assert_eq!(report["environments"][0]["dpi"], 144);
    assert_eq!(report["runtimes"], json!([{"kind":"wine","id":"custom"}]));
    let alias = root.join("root-alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    assert_eq!(get(&alias), response);
    std::fs::remove_dir_all(root).unwrap();
}
