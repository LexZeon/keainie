# B126 逐文件核对

以 `d9ebbcd9a` 为准。下面的行号用来追溯出处。给重写者读的各页只约束程序可见的结果。这里不裁定版权归属，不改许可证，不移除署名。

## 范围

```sh
git grep -in 'dlls/.*\.[ch]\|server/.*\.[ch]\|include/wine' d9ebbcd9a -- base/crates
```

原式命中 **39 文件、72 行**。B126 第①项的三个文件中，只有 host/src/thread.rs 也在这 39 个里。加上另两个共 **41** 个。末尾另列 7 个相关文件，共 48 份规格。扩查仅跟进启动、线程、进程信息与配套测试，不声称找齐了所有提过 Wine 的地方。

- 先重写第①项三处，再一并看 **host/build.rs、host/src/api_sets.rs、host/src/clock.rs、nt/src/numbers.rs、nt/src/exception.rs**。后五个按本仓库注释保守归入重写队列。范围落在列出的相关段，不能由一行署名推断整文件来源。
- **复核** 9 个。接口与行为混在一起或证据不足。真机卷只能回答程序可见的问题。无法从 Windows 观察的私有约定留在现有许可范围，等替换依赖时一并处理。
- **接口** 17 个，注释指向声明、编号或字段。**接口表** 2 个另查表的来源与生成过程。不能据此认定可原样改协议。
- **测试** 6 个，区分当前组件对接检查与独立行为判据。**对照** 3 个只见比较或调用方线索。**误中** 3 个只指向本项目的文件。build.rs 第 161 行也是这种误中，但该文件第 6 行另有来源说明。
- 第③项两个补丁目录和第④项贡献约定仍按 BACKLOG 办。本轮没动补丁、底座或贡献条款。

## 怎么读

路径从 `base/crates/` 起。原式栏逐行列完，破折号表示未命中。复核位置包括上下文和使用处，供下一轮定位，不应把区间中的每行都算作取自外部。点击文件名看独立规格。H/、N/ 在各页测试列表中分别指 `base/crates/host/tests/`、`base/crates/nt/tests/`。

| 文件和规格 | 原式行号 | 处理 | 复核位置 | 理由 |
|---|---|---|---|---|
| [host/build.rs](host-build.md) | 161 | 重写 | 2–6、38–75。161 是本仓库路径 | 另有明确参考说明，链接配置与低地址两项一同处理 |
| [host/src/api_sets.rs](host-src-api_sets.md) | 7 | 重写 | 5–7、16–51 | 装载检查和错误处理均需重新取证 |
| [host/src/calls.rs](host-src-calls.md) | 586、1947、2600、4671、11725 | 复核 | 154–165、449、586–595、1780、1947–1956、2600–2645、2697、2775、3770、4671–4674、4860、11051、11127、11320、11351–11423、11438、11725–11729、11781–11806、11827、11904、11935 | 多处混合，特别是 1780、2618、11369、11781 的失败或写回 |
| [host/src/calls/narrow.rs](host-src-calls-narrow.md) | 5 | 接口 | 4–9，连看 10–170 | 跨位数的消息参数接口 |
| [host/src/calls/socket.rs](host-src-calls-socket.md) | 191 | 误中 | 191 指向本项目 httpapi.c、httpd.c | 项目内文件名 |
| [host/src/child.rs](host-src-child.md) | 8 | 接口 | 6–10，另看 791–835 测试 | 启动时点是调用方行为 |
| [host/src/clock.rs](host-src-clock.md) | 57、86 | 重写 | 50–70、81–101，重点 57、86 | 注明参考了读法与更新时间次序 |
| [host/src/cocoa/webview.m](host-src-cocoa-webview.md) | 12 | 误中 | 12 引本项目 wire.h | 项目内头文件 |
| [host/src/files.rs](host-src-files.md) | 1734 | 接口 | 1734–1781 | 路径转换的私有接口，输出名与公开 API 分开 |
| [host/src/main_thread.rs](host-src-main_thread.md) | 4 | 对照 | 2–6、56–94、180–209 | 同类方案的比较，未据此断定沿用实现 |
| [host/src/memory.rs](host-src-memory.md) | 440 | 对照 | 438–498 | 只称比过异常对应关系 |
| [host/src/nls.rs](host-src-nls.md) | 5、170 | 复核 | 4–6、136–170，检查 171–307 的格式依赖 | 格式和找不到表时的行为要分看 |
| [host/src/opengl.rs](host-src-opengl.md) | 5 | 接口 | 5、36、369–424、1673–1720 | 驱动接口声明 |
| [host/src/opengl/names.rs](host-src-opengl-names.md) | 2 | 接口表 | 2–57 全表独立核来源 | 次序来源需单独处理，不能照旧表生成新表 |
| [host/src/parked.rs](host-src-parked.md) | 4 | 误中 | 4 为本项目 httpapi.c | 项目内文件名 |
| [host/src/thread.rs](host-src-thread.md) | 5、46、61、150、154 | 重写 | 5–7 署名。33–174、183–219、242、539、583–652、771–805、1089、1143–1179、1340、1584、1737、1866–1876、1925–2051、2065 | 明确署名，启动与回调还需连带检查 |
| [host/src/unix.rs](host-src-unix.md) | 8 | 接口 | 4–10、96、133、222–246 | 函数编号与参数。95 行另有日志行为对照 |
| [host/src/unix_libraries.rs](host-src-unix_libraries.md) | 7、8、61、118 | 接口 | 7–12、58–68、118、145–177、267 | 私有装库约定，另查缺库处理 |
| [host/src/vulkan.rs](host-src-vulkan.md) | 2 | 接口 | 2、46–149。另核 773–837 测试 | 驱动接口声明 |
| [host/src/vulkan/names.rs](host-src-vulkan-names.md) | 3 | 接口表 | 3–1104 全表独立核来源 | 名字集合与次序需独立核实 |
| [host/src/wine.rs](host-src-wine.md) | 18、19、52、190、196、197、220、316、489、510、511、515、521、527、544、550 | 复核 | 2–29、52、190–197、220、234、316、489、510–527、544–550、716、766、776、796、805 | 表项与回调行为混合，重点 196–197 |
| [host/tests/gdi.rs](host-tests-gdi.md) | 44 | 测试 | 44–55、100–197 | 内部预期和真机结果混用 |
| [host/tests/nls.rs](host-tests-nls.md) | 3 | 测试 | 3、139–208 | 资源缺失的旧预期 |
| [host/tests/threads.rs](host-tests-threads.md) | 290 | 测试 | 25–53、93–170、290–312 | 线程初值的旧预期 |
| [host/unix/fixture_so.rs](host-unix-fixture_so.md) | 32、37 | 测试 | 12–39，重点 32、37 | 配套测试库的声明 |
| [host/unix/ntdll_calls.rs](host-unix-ntdll_calls.md) | 9 | 接口 | 9–31 | 函数签名 |
| [host/unix/ntdll_so.rs](host-unix-ntdll_so.md) | 9、12 | 接口 | 9–12、30–77、250–377 | 替代库签名与日志约定 |
| [host/unix/strings.rs](host-unix-strings.md) | 6 | 复核 | 6–70 | 字符串转换需要独立边界答案 |
| [nt/src/adapters.rs](nt-src-adapters.md) | 6 | 接口 | 6、16–38 及各查询的字段定义 | 网络查询接口字段 |
| [nt/src/apc.rs](nt-src-apc.md) | 173 | 接口 | 173–179、205–206 | 异步调用接口 |
| [nt/src/bundled.rs](nt-src-bundled.md) | 6、24 | 接口 | 6、24、26–39 | 可选组件的定位约定 |
| [nt/src/console.rs](nt-src-console.md) | 4、55 | 接口 | 4、52–55、158–201、269、359 | 控制台设备协议 |
| [nt/src/exception.rs](nt-src-exception.md) | 5、6 | 重写 | 5–8、26–87、228–229。另核 400–463 测试 | 明确依赖非公开现场规则 |
| [nt/src/hook.rs](nt-src-hook.md) | 166 | 接口 | 166–191、192–221 | 消息回调参数 |
| [nt/src/listing.rs](nt-src-listing.md) | 1061 | 对照 | 1060–1079 为测试，另看 1009–1050 | 测试中提及调用方筛选 |
| [nt/src/numbers.rs](nt-src-numbers.md) | 5 | 重写 | 5、20–45、47–74、82–93 | 注明参考入口形式，包含构造与识别 |
| [nt/src/socket.rs](nt-src-socket.md) | 8 | 接口 | 8、78–110、128–261 | 私有操作号和参数 |
| [nt/src/thread.rs](nt-src-thread.md) | 40 | 接口 | 40–48、1605–1621 | 调用方保留值 |
| [nt/tests/wine_ntdll.rs](nt-tests-wine_ntdll.md) | 27 | 测试 | 8–28，重点 27 | 对照版的清单数量 |
| [host/link/low_segment.rs](host-link-low_segment.md) | — | 重写 | 6–7 署名，2–13 整体 | 明确署名 |
| [host/src/low.rs](host-src-low.md) | — | 重写 | 7–8 署名，17–54、55–84、107–128。85–106 另核处理器特性 | 明确署名 |
| [host/src/run.rs](host-src-run.md) | — | 复核 | 609、762、958、1047，另看 1175 | 装载失败策略 |
| [host/tests/api_sets.rs](host-tests-api_sets.md) | — | 测试 | 3、85–109、133、152–末尾 | 与装载表绑定的旧断言 |
| [nt/src/lib.rs](nt-src-lib.md) | — | 复核 | 369–370 | 线程参数错误的依据待换 |
| [host/src/entry.rs](host-src-entry.md) | — | 复核 | 15–17 | 回调现场需和线程一起看 |
| [host/src/calls/procinfo.rs](host-src-calls-procinfo.md) | — | 接口 | 11–46、661、688 | 信息类别与字段约定 |
| [nt/src/info.rs](nt-src-info.md) | — | 复核 | 179、291–292、332–339、354–366 | 内容与长度依据不同 |
| [nt/src/start.rs](nt-src-start.md) | — | 复核 | 19、35、42、80–86、233–242、334 | 宿主路径选择和默认环境取值 |

## 验收边界

各页第一段链接到微软文档或 `tools/nt-answers` 的真机卷。windows 指 64 位总卷，windows32 指 32 位总卷，其余按题名。没有特别说明时为 Windows Server 2025。NT 状态、卷中按十六进制打印的大小、偏移、消息号和标志沿用原进制，Win32 错误沿用题面。只在相同输入和位数下比，不能把一次观测的地址、硬件能力或时间分辨率写死。

1. 先复跑引用的原题，逐项看返回值、写回、未改动的输出、下一次调用和回调顺序。宿主单测只说明现有覆盖，不能给规格定答案。
2. [补题与收卷](../../../tools/nt-answers/clean/README.md)列出两种位数的独立测试。[待答问题](../questions-for-windows.md#clean-a)拿到真机输出后再收录。未答项暂时不能成为实现常量。
3. 先单独验低地址和线程，再验装载、回调和上层接口。内部编号、宿主二进制布局、运行库路径与驱动表顺序都没有 Windows 真机对照。图形库能装载只证明能查入口，设备行为仍待另一份证据。
