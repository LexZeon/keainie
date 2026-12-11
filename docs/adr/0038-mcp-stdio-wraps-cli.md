# 0038 `keainie mcp`：本机 stdio 上的 MCP 服务端，每个工具调用 keainie 自己的子命令

- 日期：2026-12-11
- 状态：已采纳（自主决定）

## 背景
路线图 M6：让 Claude 直接管环境。现在 agent 要自己拼命令行、读 `--json` 输出；MCP 客户端（Claude Code、Claude 桌面版）
能直接列出工具、按 schema 填参数。第一步只做本机 stdio，局域网和 `connect` 以后再说。

## 决定
- `keainie mcp`：JSON-RPC 2.0，一行一条消息，支持 initialize、ping、tools/list、tools/call。
  协议版本支持 2024-11-05 到 2025-11-25，客户端要的在列表里就照用，否则回最新的。不加依赖。
- 每个工具都运行 keainie 自己的子命令（`--json`），不另写一套逻辑，命令行和 MCP 行为永远一样：
  doctor、runtime_list、runtime_available、runtime_install、component_available、component_install、
  env_list、env_create、env_set、run。
- 不做删除环境的工具：环境里有用户的游戏和存档，AGENTS.md 规定只在用户本人要删时用（命令行 `env delete`）。
  也不做 `cache clean`（用处小）。
- 参数校验：名字类参数不能以 `-` 开头（免得被当成选项）；AVX、Retina、外壳是布尔值；DPI 96～480。
  参数不对、命令失败作为工具结果返回（`isError`），让模型自己改；不认识的工具名是协议错误（-32602）。
  `doctor` 发现不可用时退出码是 1，但 stdout 有完整 JSON，算结果不算错误。
- `run` 在后台启动 `keainie run`（单独的进程组：客户端退出时游戏不跟着被结束），等它报告「已启动」后再等 2 秒：
  程序已经结束的返回退出码（失败时是错误），还在运行的返回进程号、程序日志和 `keainie_log`。不等游戏结束。
  子进程由一个线程回收，服务端长时间运行也不留僵尸进程。
- 服务端的说明（instructions）里写明：`fix.by` 为 user 的事交给用户本人，游戏必须是用户合法拥有的。
- 接到哪个客户端由用户自己配（改 Claude 的配置是用户的事，AGENTS.md）；文档给出命令。

## 后果
- 实测：管道里按客户端的顺序走一遍（握手 0.13 秒，doctor 0.71 秒，建环境 8.3 秒，改设置 0.2 秒，
  启动命令行程序 1.5 秒拿到退出码，记事本 2.2 秒返回 running，服务端退出后记事本还在）；
  官方 MCP inspector（@modelcontextprotocol/inspector 2.19.0 的 CLI）列工具、调用 env_list、env_set 正常。
- 工具调用按顺序处理，一个长的调用（装 GStreamer 约 1 分钟）期间不回别的请求。先不管。
- `run` 的程序参数里不能有 `--json`（keainie 的命令行会把它当成自己的参数），会报错。（已被 ADR 0078 取代：程序的参数放在 `--` 后面，可以带 `--json`。）
