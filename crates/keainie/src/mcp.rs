//! `keainie mcp`：本机 stdio 上的 MCP 服务端（ADR 0038），让 Claude 这类客户端直接管环境。
//!
//! 协议是 JSON-RPC 2.0，一行一条消息。每个工具都调用 keainie 自己的子命令（`--json`），不另写一套逻辑：
//! 命令行和 MCP 的行为永远一样。`run` 在后台启动程序，几秒内返回进程号和日志路径，不等程序结束。
//! 删除环境不做成工具：环境里有用户的游戏和存档，只在用户本人要删时用命令行。

use std::io::{BufRead, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use keainie_core::Home;
use serde_json::{json, Map, Value};

/// 支持的协议版本，新的在前。客户端要的版本在列表里就照用，不在就回最新的（这几版里我们用到的部分一样）。
const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// 一条请求的最大字节数，换行分隔符另算。
const MAX_REQUEST_BYTES: usize = 256 * 1024;

/// 一次工具调用要做的事。
#[derive(Debug, PartialEq)]
enum Invocation {
    Diagnose,
    /// 运行 keainie 的子命令，等它结束。
    Cli(Vec<String>),
    /// 在后台运行 `keainie run …`，不等程序结束。
    Launch {
        env: String,
        args: Vec<String>,
    },
    /// `keainie open <path> --no-launch --json` 准备好环境，再像 Launch 一样在后台启动。
    /// .reg 不启动：`confirm` 为 false 时只返回预览，用户同意后带 `confirm` 再调用才导入（`env` 指定环境）。
    Open {
        path: String,
        confirm: bool,
        env: Option<String>,
        sha256: Option<String>,
        /// open <文件> --with <程序>（B61c，ADR 0108）
        with: Option<String>,
    },
}

/// 子命令的结果。
pub struct CliOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// 真正执行子命令的部分；测试里换成假的。
pub trait Runner {
    fn diagnose_home(&self) -> Option<&Home> {
        None
    }
    fn cli(&self, args: &[String]) -> Result<CliOutput>;
    /// 在后台运行 keainie 的一个子命令（`run …` 或 `open …`），等它报告「已启动」或者结束。`env` 只用来给日志起名。
    fn launch(&self, env: &str, args: &[String]) -> Result<Value>;
}

pub fn serve(home: &Home) -> Result<()> {
    let runner = SelfRunner {
        exe: std::env::current_exe().with_context(|| tr!("mcp.server.executable"))?,
        logs: home.logs(),
        diagnose_home: (std::env::var_os("KEAINIE_MCP_DIAGNOSE").as_deref() == Some(std::ffi::OsStr::new("1")))
            .then(|| home.clone()),
    };
    serve_stream(std::io::stdin().lock(), std::io::stdout().lock(), &runner, MAX_REQUEST_BYTES)
}

fn serve_stream(mut input: impl BufRead, mut output: impl Write, runner: &dyn Runner, limit: usize) -> Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        // 多读一个字节，才能区分恰好达到限额和超限。超长行的余下部分直接丢弃。
        let n = (&mut input)
            .take(limit as u64 + 1)
            .read_until(b'\n', &mut line)
            .with_context(|| tr!("mcp.server.stdin"))?;
        if n == 0 {
            return Ok(());
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.len() > limit {
            writeln!(output, "{}", error(Value::Null, -32600, &tr!("mcp.rpc.request_too_long")))?;
            output.flush()?;
            input.skip_until(b'\n')?;
            continue;
        }
        let reply = match std::str::from_utf8(&line) {
            Ok(text) if text.trim().is_empty() => None,
            Ok(text) => handle(text, runner),
            Err(_) => Some(error(Value::Null, -32700, &tr!("mcp.rpc.utf8")).to_string()),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
}

/// 处理一条消息，返回要回的那一行（通知不回）。
fn handle(line: &str, runner: &dyn Runner) -> Option<String> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &tr!("mcp.rpc.invalid_json", e)).to_string()),
    };
    let invalid = || Some(error(Value::Null, -32600, &tr!("mcp.rpc.invalid_request")).to_string());
    if msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return invalid();
    }
    let id = msg.get("id");
    if id.is_some_and(|v| !(v.is_string() || v.is_i64() || v.is_u64())) {
        return invalid();
    }
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        if !msg.as_object().is_some_and(|v| v.contains_key("method"))
            && id.is_some()
            && (msg.get("result").is_some() || msg.get("error").is_some())
        {
            return None; // 客户端给服务端的响应无需回复
        }
        return Some(error(id.cloned().unwrap_or(Value::Null), -32600, &tr!("mcp.rpc.missing_method")).to_string());
    };
    let id = id?.clone(); // 通知不回复，也不调用工具
    if msg.get("params").is_some_and(|p| !p.is_object()) {
        return Some(error(id, -32602, &tr!("mcp.rpc.params_object")).to_string());
    }
    let params = &msg["params"];
    let reply = match method {
        "initialize" => result(id, initialize(params)),
        "ping" => result(id, json!({})),
        "tools/list" => result(id, json!({ "tools": tools(runner.diagnose_home().is_some()) })),
        "tools/call" => call(id, params, runner),
        _ => error(id, -32601, &tr!("mcp.rpc.unsupported_method", method)),
    };
    Some(reply.to_string())
}

fn initialize(params: &Value) -> Value {
    let wanted = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
    let version = PROTOCOL_VERSIONS.iter().find(|v| **v == wanted).unwrap_or(&PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "keainie", "version": env!("CARGO_PKG_VERSION") },
        // 给助手的指引只用随包的那份（texts.rs 的 BUNDLED_ONLY）
        "instructions": tr!("mcp.agent.instructions"),
    })
}

fn call(id: Value, params: &Value, runner: &dyn Runner) -> Value {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return error(id, -32602, &tr!("mcp.rpc.missing_tool"));
    };
    let Some(tool) = tools(runner.diagnose_home().is_some()).into_iter().find(|t| t["name"] == name) else {
        return error(id, -32602, &tr!("mcp.unknown_tool", name));
    };
    let empty = Map::new();
    let validated = match params.get("arguments") {
        None => Ok(&empty),
        Some(value) => value.as_object().with_context(|| tr!("mcp.args.object")),
    }
    .and_then(|args| {
        // 工具列表和实际校验用同一份字段定义，客户端传错名字或类型时就地报错。
        for (k, v) in args {
            let field = tool["inputSchema"]["properties"].get(k).with_context(|| tr!("mcp.args.unsupported", k))?;
            let valid = match field["type"].as_str() {
                Some("string") => v.as_str().is_some_and(|s| !s.is_empty() && !s.contains('\0')),
                Some("boolean") => v.is_boolean(),
                Some("integer") => v.is_i64() || v.is_u64(),
                Some("array") => v.is_array(),
                _ => false,
            };
            if !valid || field["enum"].as_array().is_some_and(|choices| !choices.contains(v)) {
                bail!(tr!("mcp.args.invalid", k));
            }
        }
        invocation(name, args)
    });
    let outcome = validated.and_then(|inv| match inv {
        Invocation::Diagnose => {
            let home = runner.diagnose_home().with_context(|| tr!("mcp.diagnose_disabled"))?;
            Ok(crate::diagnose::mcp_report::read(home)?.to_string())
        }
        Invocation::Cli(cli) => {
            let out = runner.cli(&cli)?;
            // doctor 发现不可用时退出码是 1，但 stdout 里有完整的 JSON：那是结果，不是错误。
            if out.stdout.trim().is_empty() {
                if out.success {
                    Ok(tr!("mcp.done"))
                } else {
                    bail!("{}", out.stderr.trim())
                }
            } else {
                Ok(out.stdout.trim().to_string())
            }
        }
        Invocation::Launch { env, args } => {
            let mut cli = vec!["run".to_string(), "--events".to_string(), env.clone()];
            cli.extend(args);
            Ok(runner.launch(&env, &cli)?.to_string())
        }
        Invocation::Open { path, confirm, env, sha256, with } => {
            let mut args: Vec<String> = ["open", &path, "--no-launch", "--json"].map(String::from).to_vec();
            if let Some(e) = &env {
                args.extend(["--env".to_string(), e.clone()]);
            }
            let with: Vec<String> = with.map(|w| vec!["--with".to_string(), w]).unwrap_or_default();
            args.extend(with.iter().cloned());
            let out = runner.cli(&args)?;
            if !out.success {
                bail!("{}", out.stderr.trim());
            }
            let plan: Value = serde_json::from_str(out.stdout.trim()).with_context(|| tr!("mcp.open.invalid_json"))?;
            if plan["kind"] == "reg" {
                if !confirm {
                    return Ok(json!({
                        "imported": false,
                        "open": plan,
                        "next": tr!("mcp.agent.import_next"),
                    })
                    .to_string());
                }
                // 必须带预览给出的 sha256：保证先预览过，导入的也是给用户看过的那一份（ADR 0062）
                let sha = sha256.with_context(|| tr!("mcp.agent.import_preview_required"))?;
                args[2] = "--yes".into();
                args.extend(["--expect-sha256".to_string(), sha]);
                let out = runner.cli(&args)?;
                if !out.success {
                    bail!("{}", out.stderr.trim());
                }
                return Ok(out.stdout.trim().to_string());
            }
            if confirm {
                bail!(tr!("mcp.open.not_registry"));
            }
            let env = plan["env"].as_str().with_context(|| tr!("mcp.open.missing_environment"))?.to_string();
            keainie_core::paths::validate_name(&env)?;
            // 再用 open 启动（环境已经准备好）：.msi、.bat、快捷方式这些的运行方式由 open 决定
            let mut open = vec!["open".to_string(), "--events".to_string(), path];
            open.extend(with);
            let mut launched = runner.launch(&env, &open)?;
            launched["open"] = plan;
            Ok(launched.to_string())
        }
    });
    let (text, is_error) = match outcome {
        Ok(text) => (text, false),
        Err(e) => (crate::texts::error_text(&e), true),
    };
    result(id, json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }))
}

/// 工具和参数 → 要运行的子命令。
fn invocation(tool: &str, a: &Map<String, Value>) -> Result<Invocation> {
    let cli = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    if let Some(name) = a.get("env").or_else(|| a.get("name")).and_then(Value::as_str) {
        keainie_core::paths::validate_name(name)?;
    }
    Ok(Invocation::Cli(match tool {
        "diagnose" => return Ok(Invocation::Diagnose),
        "doctor" => cli(&["doctor", "--json"]),
        "runtime_list" => cli(&["runtime", "list", "--json"]),
        "runtime_available" => cli(&["runtime", "available", "--json"]),
        "runtime_install" => {
            let mut v = cli(&["runtime", "install"]);
            v.extend(word(a, "id")?);
            v.push("--json".into());
            v
        }
        "component_available" => cli(&["component", "available", "--json"]),
        "component_install" => cli(&["component", "install", &need(a, "id")?, "--json"]),
        "env_list" => cli(&["env", "list", "--json"]),
        "inspect" => cli(&["inspect", &mac_path(a)?, "--json"]),
        "open" => {
            let confirm = a.get("confirm").and_then(Value::as_bool).unwrap_or(false);
            let path = mac_path(a)?;
            // with：用这个程序打开 path 指的文件（.reg 也只是打开，不导入）
            let with = a.contains_key("with").then(|| mac_path_of(a, "with")).transpose()?;
            let registry =
                with.is_none() && Path::new(&path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("reg"));
            if !registry && (confirm || a.contains_key("env") || a.contains_key("sha256")) {
                bail!(if with.is_some() { tr!("mcp.open.registry_with") } else { tr!("mcp.open.registry_only") });
            }
            return Ok(Invocation::Open { path, confirm, env: word(a, "env")?, sha256: word(a, "sha256")?, with });
        }
        "env_create" => {
            let mut v = cli(&["env", "create", &need(a, "name")?]);
            v.extend(env_options(a)?);
            if let Some(user) = word(a, "username")? {
                v.extend(["--username".to_string(), user]);
            }
            v
        }
        "env_set" => {
            let mut v = cli(&["env", "set", &need(a, "name")?]);
            let opts = env_options(a)?;
            if opts.is_empty() {
                bail!(tr!("mcp.args.change_required"));
            }
            v.extend(opts);
            v.push("--json".into());
            v
        }
        "run" => {
            let env = need(a, "env")?;
            let mut args = vec![need(a, "program")?];
            match a.get("args") {
                None | Some(Value::Null) => {}
                Some(Value::Array(items)) => {
                    // 程序的参数放在 -- 后面，原样交给程序，带 --json 也不会被 keainie 当成自己的（ADR 0078）
                    if !items.is_empty() {
                        args.push("--".into());
                    }
                    for item in items {
                        let arg = item.as_str().filter(|s| !s.contains('\0')).with_context(|| tr!("mcp.args.item"))?;
                        args.push(arg.to_string());
                    }
                }
                Some(_) => bail!(tr!("mcp.args.array")),
            }
            return Ok(Invocation::Launch { env, args });
        }
        _ => bail!(tr!("mcp.unknown_tool", tool)),
    }))
}

/// `env create` / `env set` 的选项。`--runtime` 在两边都有。
fn env_options(a: &Map<String, Value>) -> Result<Vec<String>> {
    let mut v = Vec::new();
    for key in ["runtime", "graphics"] {
        if let Some(w) = word(a, key)? {
            v.extend([format!("--{key}"), w]);
        }
    }
    for key in ["avx", "retina", "shell"] {
        match a.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::Bool(b)) => v.extend([format!("--{key}"), if *b { "on" } else { "off" }.to_string()]),
            Some(_) => bail!(tr!("mcp.args.boolean", key)),
        }
    }
    match a.get("dpi") {
        None | Some(Value::Null) => {}
        Some(d) => {
            let d = d.as_u64().filter(|d| (96..=480).contains(d)).with_context(|| tr!("mcp.args.dpi"))?;
            v.extend(["--dpi".to_string(), d.to_string()]);
        }
    }
    Ok(v)
}

/// Mac 上的完整路径（open、inspect 的 path）。
fn mac_path(a: &Map<String, Value>) -> Result<String> {
    mac_path_of(a, "path")
}

/// 参数 `key` 里 Mac 上的完整路径（path、open 的 with）。
fn mac_path_of(a: &Map<String, Value>, key: &str) -> Result<String> {
    let p =
        a.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).with_context(|| tr!("mcp.args.missing", key))?;
    if !p.starts_with('/') || p.contains('\0') {
        bail!(tr!("mcp.args.absolute_path", key));
    }
    if Path::new(p).components().any(|c| c == Component::ParentDir) {
        bail!(tr!("mcp.args.parent_directory"));
    }
    Ok(p.to_string())
}

/// 必填的名字类参数。
fn need(a: &Map<String, Value>, key: &str) -> Result<String> {
    word(a, key)?.with_context(|| tr!("mcp.args.missing", key))
}

/// 名字类参数（环境名、运行时 id 等）：不能以 `-` 开头，免得被当成选项。
fn word(a: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(Value::String(s)) if s.starts_with('-') => bail!(tr!("mcp.args.leading_dash", key)),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => bail!(tr!("mcp.args.string", key)),
    }
}

fn tools(diagnose_enabled: bool) -> Vec<Value> {
    let read_only = json!({ "readOnlyHint": true, "openWorldHint": false });
    let local = json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false });
    let download =
        json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true });
    let launches = json!({"readOnlyHint":false, "destructiveHint":true, "idempotentHint":false, "openWorldHint":true});
    let none = json!({ "type": "object", "properties": {} });
    let env_props = |name_doc: &str| {
        json!({
            "name": { "type": "string", "description": name_doc },
            "runtime": { "type": "string", "description": tr!("mcp.param.env.runtime") },
            "graphics": { "type": "string", "enum": ["auto", "dxmt", "wined3d", "keainie-d3d12"], "description": tr!("mcp.param.env.graphics") },
            "avx": { "type": "boolean", "description": tr!("mcp.param.env.avx") },
            "retina": { "type": "boolean", "description": tr!("mcp.param.env.retina") },
            "dpi": { "type": "integer", "minimum": 96, "maximum": 480, "description": tr!("mcp.param.env.dpi") },
            "shell": { "type": "boolean", "description": tr!("mcp.param.env.shell") },
        })
    };
    let mut create_props = env_props(&tr!("mcp.param.env_name"));
    create_props["username"] = json!({ "type": "string", "description": tr!("mcp.param.env_create.username") });
    let mut list = vec![
        json!({ "name": "doctor", "title": tr!("mcp.title.doctor"),
            "description": tr!("mcp.desc.doctor"),
            "inputSchema": none, "annotations": read_only }),
        json!({ "name": "runtime_list", "title": tr!("mcp.title.runtime_list"),
            "description": tr!("mcp.desc.runtime_list"),
            "inputSchema": none, "annotations": read_only }),
        json!({ "name": "runtime_available", "title": tr!("mcp.title.runtime_available"),
            "description": tr!("mcp.desc.runtime_available"),
            "inputSchema": none, "annotations": read_only }),
        json!({ "name": "runtime_install", "title": tr!("mcp.title.runtime_install"),
            "description": tr!("mcp.desc.runtime_install"),
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": tr!("mcp.param.runtime_install.id") } } },
            "annotations": download }),
        json!({ "name": "component_available", "title": tr!("mcp.title.component_available"),
            "description": tr!("mcp.desc.component_available"),
            "inputSchema": none, "annotations": read_only }),
        json!({ "name": "component_install", "title": tr!("mcp.title.component_install"),
            "description": tr!("mcp.desc.component_install"),
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": tr!("mcp.param.component_install.id") } }, "required": ["id"] },
            "annotations": download }),
        json!({ "name": "env_list", "title": tr!("mcp.title.env_list"),
            "description": tr!("mcp.desc.env_list"),
            "inputSchema": none, "annotations": read_only }),
        json!({ "name": "env_create", "title": tr!("mcp.title.env_create"),
            "description": tr!("mcp.desc.env_create"),
            "inputSchema": { "type": "object", "properties": create_props, "required": ["name"] },
            "annotations": local }),
        json!({ "name": "env_set", "title": tr!("mcp.title.env_set"),
            "description": tr!("mcp.desc.env_set"),
            "inputSchema": { "type": "object", "properties": env_props(&tr!("mcp.param.env_set.name")), "required": ["name"] },
            "annotations": local }),
        json!({ "name": "inspect", "title": tr!("mcp.title.inspect"),
            "description": tr!("mcp.desc.inspect"),
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": tr!("mcp.param.inspect.path") },
            }, "required": ["path"] },
            "annotations": read_only }),
        json!({ "name": "open", "title": tr!("mcp.title.open"),
            "description": tr!("mcp.desc.open"),
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string", "description": tr!("mcp.param.open.path") },
                "confirm": { "type": "boolean", "description": tr!("mcp.param.open.confirm") },
                "env": { "type": "string", "description": tr!("mcp.param.open.env") },
                "sha256": { "type": "string", "description": tr!("mcp.param.open.sha256") },
                "with": { "type": "string", "description": tr!("mcp.param.open.with") },
            }, "required": ["path"] },
            "annotations": launches }),
        json!({ "name": "run", "title": tr!("mcp.title.run"),
            "description": tr!("mcp.desc.run"),
            "inputSchema": { "type": "object", "properties": {
                "env": { "type": "string", "description": tr!("mcp.param.env_name") },
                "program": { "type": "string", "description": tr!("mcp.param.run.program") },
                "args": { "type": "array", "items": { "type": "string" }, "description": tr!("mcp.param.run.args") },
            }, "required": ["env", "program"] },
            "annotations": launches }),
    ];
    if diagnose_enabled {
        list.push(json!({
            "name": "diagnose", "title": tr!("mcp.title.diagnose"),
            "description": tr!("mcp.desc.diagnose"),
            "inputSchema": none, "annotations": read_only
        }));
    }
    for tool in &mut list {
        tool["inputSchema"]["additionalProperties"] = Value::Bool(false);
    }
    list
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// 调用 keainie 自己。
struct SelfRunner {
    diagnose_home: Option<Home>,
    exe: PathBuf,
    logs: PathBuf,
}

// 事件从上一次读到的位置继续，给调用方看的输出只在返回时读取尾部。
const LAUNCH_LOG_LIMIT: usize = 64 * 1024;
const CURSOR_CHECK_BYTES: usize = 32;

#[derive(Default)]
struct LaunchEvents {
    file_id: Option<(u64, u64)>,
    position: u64,
    // 同一个 inode 先截短再写长，大小未必能反映变化。保留游标前最后几个字节作比对。
    previous: Vec<u8>,
    line: Vec<u8>,
    oversized: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Scan {
    CaughtUp,
    More,
    Launched,
}

impl LaunchEvents {
    fn poll(&mut self, path: &std::path::Path) -> std::io::Result<Scan> {
        use std::io::{Read, Seek, SeekFrom};
        use std::os::unix::fs::{FileExt, MetadataExt};

        let mut file = std::fs::File::open(path)?;
        let meta = file.metadata()?;
        let id = (meta.dev(), meta.ino());
        let mut same = self.file_id == Some(id) && meta.len() >= self.position;
        if same && !self.previous.is_empty() {
            let mut check = [0; CURSOR_CHECK_BYTES];
            let n = self.previous.len();
            file.read_exact_at(&mut check[..n], self.position - n as u64)?;
            same = check[..n] == self.previous;
        }
        if !same {
            *self = Self { file_id: Some(id), ..Self::default() };
        }
        let n = (meta.len() - self.position).min(LAUNCH_LOG_LIMIT as u64) as usize;
        if n == 0 {
            return Ok(Scan::CaughtUp);
        }
        file.seek(SeekFrom::Start(self.position))?;
        let mut bytes = vec![0; n];
        file.read_exact(&mut bytes)?;
        self.position += n as u64;
        self.previous.clear();
        self.previous.extend_from_slice(&bytes[n.saturating_sub(CURSOR_CHECK_BYTES)..]);

        for part in bytes.split_inclusive(|&b| b == b'\n') {
            if !self.oversized {
                if self.line.len() + part.len() <= LAUNCH_LOG_LIMIT {
                    self.line.extend_from_slice(part);
                } else {
                    self.line.clear();
                    self.oversized = true;
                }
            }
            if part.ends_with(b"\n") {
                let launched = !self.oversized && std::str::from_utf8(&self.line).is_ok_and(has_launched);
                self.line.clear();
                self.oversized = false;
                if launched {
                    return Ok(Scan::Launched);
                }
            }
        }
        Ok(if self.position < meta.len() { Scan::More } else { Scan::CaughtUp })
    }
}

fn launch_output(path: &std::path::Path) -> std::io::Result<String> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let start = len.saturating_sub(LAUNCH_LOG_LIMIT as u64);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = vec![0; (len - start) as usize];
    file.read_exact(&mut bytes)?;
    // 窗口切开 UTF-8 字符时，从下一个字符开始。其他无效字节按原样使用替代字符显示。
    let first = if start == 0 { 0 } else { bytes.iter().take(3).take_while(|&&b| b & 0xc0 == 0x80).count() };
    let text = String::from_utf8_lossy(&bytes[first..]);
    let cut = text.ceil_char_boundary(text.len().saturating_sub(LAUNCH_LOG_LIMIT));
    let text = text[cut..].trim();
    Ok(if start != 0 || cut != 0 { tr!("mcp.launch.truncated", text) } else { text.to_owned() })
}

/// keainie 的输出里有没有「已启动」事件：单独一行、能解析成 JSON、`event` 是 `launched`（ADR 0079）。
fn has_launched(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim();
        l.starts_with('{')
            && serde_json::from_str::<Value>(l)
                .is_ok_and(|v| v.get("event").and_then(Value::as_str) == Some("launched"))
    })
}

impl Runner for SelfRunner {
    fn diagnose_home(&self) -> Option<&Home> {
        self.diagnose_home.as_ref()
    }
    fn cli(&self, args: &[String]) -> Result<CliOutput> {
        let out = Command::new(&self.exe).args(args).stdin(Stdio::null()).output()?;
        Ok(CliOutput {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }

    fn launch(&self, env: &str, args: &[String]) -> Result<Value> {
        keainie_core::paths::validate_name(env)?;
        std::fs::create_dir_all(&self.logs)?;
        let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let out_path = self.logs.join(format!("mcp-run-{env}-{millis}-{}.log", std::process::id()));
        let out = std::fs::File::options().write(true).create_new(true).mode(0o600).open(&out_path)?;
        let mut cmd = Command::new(&self.exe);
        cmd.args(args).stdin(Stdio::null()).stdout(out.try_clone()?).stderr(out);
        // 自己一个进程组：MCP 客户端退出、结束服务端时，已经启动的游戏不跟着被结束。
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let mut child = cmd.spawn()?;
        // 等到 run 报告「已启动」（--events 的那一行，ADR 0079）或者结束（启动失败、程序很快结束），最多 15 秒；
        // 报告「已启动」以后再等 2 秒，命令行工具这类很快结束的程序直接返回结果。
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut started: Option<Instant> = None;
        let mut events = LaunchEvents::default();
        let state = loop {
            if let Some(status) = child.try_wait()? {
                let text = launch_output(&out_path).unwrap_or_default();
                if !status.success() {
                    bail!(tr!("mcp.agent.failed_output", text));
                }
                return Ok(json!({
                    "state": "exited",
                    "exit_code": status.code(),
                    "output": text,
                    "output_note": tr!("mcp.agent.untrusted_output"),
                }));
            }
            let scan =
                if started.is_none() { events.poll(&out_path).unwrap_or(Scan::CaughtUp) } else { Scan::CaughtUp };
            if scan == Scan::Launched {
                started = Some(Instant::now());
            }
            if started.is_some_and(|t| t.elapsed() >= Duration::from_secs(2)) {
                break json!({
                    "state": "running",
                    "output": launch_output(&out_path).unwrap_or_default(),
                    "output_note": tr!("mcp.agent.untrusted_output"),
                    "keainie_log": out_path,
                    "note": tr!("mcp.agent.running"),
                });
            }
            if Instant::now() > deadline {
                break json!({ "state": "starting", "keainie_log": out_path });
            }
            if scan != Scan::More {
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        // 程序结束时回收子进程，服务端长时间运行也不留僵尸进程。
        std::thread::spawn(move || child.wait());
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 给 agent 看的图形后端名单，每一个命令行都得认
    #[test]
    fn graphics_choices_are_real() {
        let list = tools(false);
        let ids: Vec<&str> = list
            .iter()
            .filter_map(|tool| tool.pointer("/inputSchema/properties/graphics/enum")?.as_array())
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        assert!(ids.contains(&"keainie-d3d12"), "{ids:?}");
        for id in ids {
            assert!(keainie_core::GraphicsBackend::parse(id).is_some(), "{id}");
        }
    }
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<Vec<String>>>,
        fail: bool,
    }

    impl Runner for Fake {
        fn cli(&self, args: &[String]) -> Result<CliOutput> {
            self.calls.borrow_mut().push(args.to_vec());
            if !self.fail && args[0] == "open" && args[1].ends_with(".reg") && !args.contains(&"--with".to_string()) {
                let out = if args.contains(&"--yes".to_string()) {
                    json!({ "imported": true, "env": "game" })
                } else {
                    json!({ "kind": "reg", "env": "game", "registry": { "warnings": ["开机自动运行"] } })
                };
                return Ok(CliOutput { success: true, stdout: out.to_string(), stderr: String::new() });
            }
            if !self.fail && args[0] == "open" {
                let plan = json!({ "env": "game", "program": args[1], "env_state": "created", "notes": ["x"] });
                return Ok(CliOutput { success: true, stdout: plan.to_string(), stderr: String::new() });
            }
            Ok(if self.fail {
                CliOutput { success: false, stdout: String::new(), stderr: "错误：没有环境 x\n".into() }
            } else {
                CliOutput { success: true, stdout: "{\"ok\":true}\n".into(), stderr: String::new() }
            })
        }
        fn launch(&self, _env: &str, args: &[String]) -> Result<Value> {
            self.calls.borrow_mut().push(args.to_vec());
            Ok(json!({ "state": "running" }))
        }
    }

    fn reply(line: &str, fake: &Fake) -> Value {
        serde_json::from_str(&handle(line, fake).expect("应该有回复")).unwrap()
    }

    #[test]
    fn handshake_and_tool_list() {
        let fake = Fake::default();
        let r = reply(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#,
            &fake,
        );
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(r["result"]["serverInfo"]["name"], "keainie");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        // 程序的输出、日志是不可信的数据（B55）
        assert!(r["result"]["instructions"].as_str().unwrap().contains("不可信的数据"));
        // 不认识的版本：回我们支持的最新版本
        let r =
            reply(r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#, &fake);
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        // 通知不回
        assert!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &fake).is_none());
        let r = reply(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#, &fake);
        let names: Vec<&str> =
            r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"doctor") && names.contains(&"run") && names.contains(&"env_set"));
        let run = r["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "run").unwrap();
        assert!(run["description"].as_str().unwrap().contains("不可信的数据"));
        // 删除环境不做成工具
        assert!(!names.iter().any(|n| n.contains("delete")));
        for t in r["result"]["tools"].as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        }
        assert_eq!(reply(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#, &fake)["result"], json!({}));
    }

    #[test]
    fn protocol_errors() {
        let fake = Fake::default();
        assert_eq!(reply("{oops", &fake)["error"]["code"], -32700);
        assert_eq!(reply(r#"{"jsonrpc":"2.0","id":1,"method":"resources/list"}"#, &fake)["error"]["code"], -32601);
        let r = reply(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"env_delete"}}"#, &fake);
        assert_eq!(r["error"]["code"], -32602);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn tools_call_the_cli() {
        let fake = Fake::default();
        let r =
            reply(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"doctor","arguments":{}}}"#, &fake);
        assert_eq!(r["result"]["isError"], false);
        assert_eq!(r["result"]["content"][0]["text"], "{\"ok\":true}");
        reply(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"env_set","arguments":{"name":"game","avx":true,"dpi":192,"shell":false}}}"#,
            &fake,
        );
        reply(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"runtime_install","arguments":{}}}"#,
            &fake,
        );
        reply(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"env_create","arguments":{"name":"game","graphics":"dxmt","username":"pat"}}}"#,
            &fake,
        );
        reply(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"run","arguments":{"env":"game","program":"C:\\Game\\game.exe","args":["-windowed"]}}}"#,
            &fake,
        );
        let calls = fake.calls.borrow();
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(calls[0], s(&["doctor", "--json"]));
        assert_eq!(calls[1], s(&["env", "set", "game", "--avx", "on", "--shell", "off", "--dpi", "192", "--json"]));
        assert_eq!(calls[2], s(&["runtime", "install", "--json"]));
        assert_eq!(calls[3], s(&["env", "create", "game", "--graphics", "dxmt", "--username", "pat"]));
        assert_eq!(calls[4], s(&["run", "--events", "game", "C:\\Game\\game.exe", "--", "-windowed"]));
    }

    #[test]
    fn open_prepares_then_launches() {
        let fake = Fake::default();
        let r = reply(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"open","arguments":{"path":"/Users/me/Downloads/Setup Game.exe"}}}"#,
            &fake,
        );
        assert_eq!(r["result"]["isError"], false);
        let out: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["state"], "running");
        assert_eq!(out["open"]["env"], "game");
        reply(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"inspect","arguments":{"path":"/x/y.exe"}}}"#,
            &fake,
        );
        let calls = fake.calls.borrow();
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(calls[0], s(&["open", "/Users/me/Downloads/Setup Game.exe", "--no-launch", "--json"]));
        assert_eq!(calls[1], s(&["open", "--events", "/Users/me/Downloads/Setup Game.exe"]));
        assert_eq!(calls[2], s(&["inspect", "/x/y.exe", "--json"]));
        // open 失败（比如带反作弊）：不启动，错误原样返回
        let failing = Fake { fail: true, ..Default::default() };
        let r = reply(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"open","arguments":{"path":"/a.exe"}}}"#,
            &failing,
        );
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(failing.calls.borrow().len(), 1);
    }

    #[test]
    fn open_with_hands_a_file_to_a_program() {
        // open 带 with：用这个程序打开 path 指的文件（B61c，ADR 0108），先 --no-launch 准备，再 --events 启动
        let fake = Fake::default();
        let call = |args: &str| {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"open","arguments":{args}}}}}"#
            );
            reply(&line, &fake)
        };
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let r = call(r#"{"path":"/Users/me/Documents/存档/a b.txt","with":"/Users/me/Games/editor.exe"}"#);
        assert_eq!(r["result"]["isError"], false, "{r}");
        let out: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["state"], "running");
        {
            let calls = fake.calls.borrow();
            assert_eq!(
                calls[0],
                s(&[
                    "open",
                    "/Users/me/Documents/存档/a b.txt",
                    "--no-launch",
                    "--json",
                    "--with",
                    "/Users/me/Games/editor.exe"
                ])
            );
            assert_eq!(
                calls[1],
                s(&["open", "--events", "/Users/me/Documents/存档/a b.txt", "--with", "/Users/me/Games/editor.exe"])
            );
        }
        // 用记事本这类程序打开 .reg：是打开文件，不走注册表导入的预览
        let r = call(r#"{"path":"/Users/me/fix.reg","with":"/e/notepad.exe"}"#);
        let out: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["state"], "running", "{out}");
        assert_eq!(fake.calls.borrow().len(), 4);
        // with 要是完整路径；不能和只给 .reg 用的参数一起用；出错时什么都不运行
        for (args, want) in [
            (r#"{"path":"/a.txt","with":"editor.exe"}"#, "完整路径"),
            (r#"{"path":"/a.txt","with":"/g/../x.exe"}"#, "父目录"),
            (r#"{"path":"/a.txt","with":""}"#, "with"),
            (r#"{"path":"/a.reg","with":"/e/notepad.exe","confirm":true}"#, "with"),
            (r#"{"path":"/a.txt","with":"/e/n.exe","env":"x"}"#, "with"),
        ] {
            let r = call(args);
            let text = r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string();
            assert_eq!(r["result"]["isError"], true, "{args}");
            assert!(text.contains(want), "{args}: {text}");
        }
        assert_eq!(fake.calls.borrow().len(), 4);
    }

    #[test]
    fn reg_needs_confirmation() {
        let fake = Fake::default();
        // 不带 confirm：只返回预览，不导入，也不启动任何程序
        let r = reply(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"open","arguments":{"path":"/Users/me/fix.reg"}}}"#,
            &fake,
        );
        assert_eq!(r["result"]["isError"], false);
        let out: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["imported"], false);
        assert_eq!(out["open"]["registry"]["warnings"][0], "开机自动运行");
        assert!(out["next"].as_str().unwrap().contains("confirm: true"));
        // 带 confirm 和 env：先预览，再带 --yes 导入
        let r = reply(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"open","arguments":{"path":"/Users/me/fix.reg","confirm":true,"env":"game","sha256":"ab12"}}}"#,
            &fake,
        );
        let out: Value = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(out["imported"], true);
        let calls = fake.calls.borrow();
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(calls[0], s(&["open", "/Users/me/fix.reg", "--no-launch", "--json"]));
        assert_eq!(calls[1], s(&["open", "/Users/me/fix.reg", "--no-launch", "--json", "--env", "game"]));
        assert_eq!(
            calls[2],
            s(&["open", "/Users/me/fix.reg", "--yes", "--json", "--env", "game", "--expect-sha256", "ab12"])
        );
        assert_eq!(calls.len(), 3);
        drop(calls);
        // confirm 不带 sha256：报错说明要先预览，不导入
        let r = reply(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"open","arguments":{"path":"/Users/me/fix.reg","confirm":true}}}"#,
            &fake,
        );
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("open.registry.sha256"));
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 4, "只多了一次预览");
        assert!(!calls[3].contains(&"--yes".to_string()));
    }

    #[test]
    fn exited_launch_returns_bounded_tail() {
        let root = std::env::temp_dir().join(format!("keainie-mcp-output-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let transcript = root.join("transcript");
        std::fs::write(&transcript, format!("old-head\n{}last message\n", "progress\n".repeat(7400))).unwrap();
        let runner = SelfRunner { diagnose_home: None, exe: "/bin/cat".into(), logs: root.join("logs") };
        let result = runner.launch("fixture", &[transcript.display().to_string()]).unwrap();
        let failure = runner
            .launch("fixture-error", &[transcript.display().to_string(), root.join("missing").display().to_string()])
            .unwrap_err()
            .to_string();
        std::fs::remove_dir_all(root).unwrap();
        assert!(!failure.contains("old-head") && failure.contains("last message") && failure.contains("前文已省略"));
        let output = result["output"].as_str().unwrap();
        assert_eq!(result["state"], "exited");
        assert_eq!(result["output_note"], tr!("mcp.agent.untrusted_output"));
        assert!(output.ends_with("last message"));
        assert!(!output.contains("old-head"));
        assert!(output.len() <= 65536 + "（前文已省略）\n".len());
    }

    #[test]
    fn earlier_event_survives_output_window_and_first_line_boundary() {
        let path = std::env::temp_dir().join(format!("keainie-early-event-{}", std::process::id()));
        let event = "{\"event\":\"launched\"}\n";
        for prefix in ["", "previous\n"] {
            let mut transcript = format!("{prefix}{event}");
            if prefix.is_empty() {
                transcript.push_str(&"progress\n".repeat(7400));
            } else {
                transcript.push_str(&"x".repeat(LAUNCH_LOG_LIMIT - event.len()));
            }
            std::fs::write(&path, transcript).unwrap();
            assert_eq!(LaunchEvents::default().poll(&path).unwrap(), Scan::Launched);
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn scan_resumes_at_chunk_and_utf8_boundaries() {
        let path = std::env::temp_dir().join(format!("keainie-event-append-{}", std::process::id()));
        let mut file = std::fs::File::create(&path).unwrap();
        let event_prefix = b"{\"event\":\"launched\",\"log\":\"";
        let padding = vec![b'\n'; LAUNCH_LOG_LIMIT - event_prefix.len() - 1];
        file.write_all(&padding).unwrap();
        file.write_all(event_prefix).unwrap();
        let utf8 = "新".as_bytes();
        file.write_all(utf8).unwrap();
        file.write_all(b"\"}").unwrap();

        let mut events = LaunchEvents::default();
        assert_eq!(events.poll(&path).unwrap(), Scan::More);
        assert_eq!(events.position, LAUNCH_LOG_LIMIT as u64);
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp); // JSON 已完整，但换行符尚未写
        file.write_all(b"\n").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::Launched);
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn truncation_and_rotation_discard_partial_messages() {
        let dir = std::env::temp_dir().join(format!("keainie-event-replace-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("run.log");
        let mut events = LaunchEvents::default();
        std::fs::write(&path, b"first line\n{\"event\":").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp);
        std::fs::write(&path, b"\"launched\"}\n").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp); // 截短，不能拼上上代半行
        std::fs::write(&path, b"{\"event\":\"launched\"}\nmore ordinary text\n").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::Launched); // 同 inode，截短后写得比原来长
        std::fs::write(&path, b"x\n{\"event\":").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp);
        std::fs::rename(&path, dir.join("old.log")).unwrap();
        std::fs::write(&path, b"\"launched\"}\nnext line\n").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp); // 新 inode，从新一代开头读
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"event\":\"launched\"}\n").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::Launched);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oversized_line_resynchronizes_at_newline_and_utf8_tail_is_bounded() {
        let path = std::env::temp_dir().join(format!("keainie-event-long-line-{}", std::process::id()));
        let mut text = "新".repeat(LAUNCH_LOG_LIMIT / 3 + 5);
        text.push_str("{\"event\":\"launched\"}\n");
        std::fs::write(&path, &text).unwrap();
        let mut events = LaunchEvents::default();
        assert_eq!(events.poll(&path).unwrap(), Scan::More);
        assert_eq!(events.poll(&path).unwrap(), Scan::CaughtUp);
        assert!(events.line.is_empty());
        let output = launch_output(&path).unwrap();
        assert!(output.starts_with("（前文已省略）\n新"));
        assert!(!output.contains('�'));
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"event\":\"launched\"}\n").unwrap();
        assert_eq!(events.poll(&path).unwrap(), Scan::Launched);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn launched_needs_the_event_line() {
        assert!(has_launched("环境 game\n{\"event\":\"launched\",\"pid\":7}\n"));
        assert!(has_launched("{\"graphics\":\"dxmt\",\"event\":\"launched\"}"));
        // 中文提示、不是一整行的、别的事件都不算
        assert!(!has_launched("已启动（进程 7，图形后端 dxmt）\n"));
        assert!(!has_launched("说明：{\"event\":\"launched\"}\n"));
        assert!(!has_launched("{\"event\":\"other\"}\n{\"event\":\"launched\"\n"));
    }

    fn try_call(fake: &Fake, name: &str, arguments: Value) -> Value {
        let request =
            json!({"jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{"name":name,"arguments":arguments}});
        reply(&request.to_string(), fake)
    }

    #[test]
    fn every_tool_rejects_unlisted_fields() {
        let fake = Fake::default();
        for tool in tools(false) {
            let name = tool["name"].as_str().unwrap();
            let response = try_call(&fake, name, json!({"sample_extra":true}));
            assert_eq!(response["result"]["isError"], true, "{name}");
            assert!(response["result"]["content"][0]["text"].as_str().unwrap().contains("sample_extra"));
            assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{name}");
        }
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn launch_hints_describe_the_effects_of_the_guest_program() {
        for tool in tools(false).iter().filter(|t| t["name"] == "run" || t["name"] == "open") {
            let hints = &tool["annotations"];
            assert_eq!(hints["destructiveHint"], true);
            assert_eq!(hints["openWorldHint"], true);
            assert_eq!(hints["idempotentHint"], false);
        }
    }

    #[test]
    fn wrong_shapes_and_invalid_names_stay_out_of_the_runner() {
        let cases = [
            ("runtime_install", json!([])),
            ("runtime_install", json!({"id":null})),
            ("open", json!({"path":"/sample/fix.reg","confirm":"yes"})),
            ("env_create", json!({"name":"My Game"})),
            ("env_set", json!({"name":"game","graphics":"unknown"})),
            ("run", json!({"env":"My Game","program":"example.exe"})),
            ("open", json!({"path":"/sample/fix.reg","env":"My Game"})),
        ];
        for (name, arguments) in cases {
            let fake = Fake::default();
            let r = try_call(&fake, name, arguments);
            assert_eq!(r["result"]["isError"], true, "{name}");
            assert!(fake.calls.borrow().is_empty(), "{name}");
        }
    }

    #[test]
    fn registry_confirmation_only_applies_to_registry_files() {
        let fake = Fake::default();
        let r = try_call(&fake, "open", json!({"path":"/sample/demo.exe","confirm":true,"sha256":"sample"}));
        assert_eq!(r["result"]["isError"], true);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn stream_recovers_after_a_small_test_limit_and_non_utf8() {
        use std::io::{BufReader, Cursor};
        let fake = Fake::default();
        let ping = br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let mut input = ping.to_vec();
        input.extend_from_slice(b"  \n"); // 仅比测试限额多两个字节
        input.extend_from_slice(&[0xff, b'\n']);
        input.extend_from_slice(ping); // 最后一条恰好达到限额，结尾没有换行
        let mut out = Vec::new();
        serve_stream(BufReader::with_capacity(7, Cursor::new(input)), &mut out, &fake, ping.len()).unwrap();
        let messages: Vec<Value> =
            std::str::from_utf8(&out).unwrap().lines().map(|s| serde_json::from_str(s).unwrap()).collect();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[0]["error"]["code"], -32600);
        assert_eq!(messages[1]["error"]["code"], -32700);
        assert_eq!(messages[2]["result"], json!({}));
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn invalid_envelopes_receive_protocol_errors() {
        let fake = Fake::default();
        for value in [json!({"method":"ping","id":1}), json!({"jsonrpc":"2.0","id":[],"method":"ping"}), json!(null)] {
            assert_eq!(reply(&value.to_string(), &fake)["error"]["code"], -32600);
        }
        let r = reply(r#"{"jsonrpc":"2.0","id":1,"method":"ping","params":"wrong"}"#, &fake);
        assert_eq!(r["error"]["code"], -32602);
        assert!(fake.calls.borrow().is_empty());
    }

    #[test]
    fn bad_arguments_are_tool_errors() {
        let fake = Fake::default();
        let call = |args: &str| {
            let line = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{args}}}}}"#);
            reply(&line, &fake)["result"].clone()
        };
        for bad in [
            r#"env_set","arguments":{"name":"game"}"#,
            r#"env_set","arguments":{"name":"--force","avx":true}"#,
            r#"env_set","arguments":{"name":"game","dpi":1000}"#,
            r#"env_set","arguments":{"name":"game","avx":"yes"}"#,
            r#"env_create","arguments":{}"#,
            r#"run","arguments":{"env":"game"}"#,
            r#"open","arguments":{}"#,
            r#"open","arguments":{"path":"Downloads/x.exe"}"#,
            r#"open","arguments":{"path":"--dry-run"}"#,
            r#"inspect","arguments":{"path":42}"#,
        ] {
            let r = call(bad);
            assert_eq!(r["isError"], true, "{bad}");
        }
        assert!(fake.calls.borrow().is_empty());
        // 命令失败：stderr 作为错误返回
        let failing = Fake { fail: true, ..Default::default() };
        let r = reply(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"env_list"}}"#, &failing);
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(r["result"]["content"][0]["text"], "错误：没有环境 x");
    }
}
