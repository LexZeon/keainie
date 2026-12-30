# 界面文字普查（2026-12-27，B116）

按 [ADR 0213](../adr/0213-ui-text-in-replaceable-language-files.md) 查用户能读到的内容。每个原来写死的字串算一处，跨行算一处，同一行两种提示算两处。统计按改前的源码，和键数分开。新加 122 个中英成对的键，管理器 15、底座 107。相同的话共用键；底座还给原先直接显示的 PE 错误配了错误类型和 29 个静态原因的译文。

| 范围 | 文件 | 搬了几处 | 搬的内容或保留的理由 |
| --- | --- | ---: | --- |
| App | main.swift、LauncherScale.swift | 2 | 运行窗口标题、缩放百分比 |
| keainie | main.rs、archive.rs、diagnose.rs | 7 | 两种可安装列表、压缩包两种大小、诊断报告两种大小和变量分隔符 |
| keainie-core | runtime.rs、runlog.rs 等 | 0 | 停不掉的原因在命令行按类型翻译。日志标记、抹隐私的记号须和旧报告一致 |
| keainie-wine | shader_cache.rs | 8 | 建目录、写入、硬链接、复制、打开、缺记录、内存不足、空查询 |
| keainie-wine | chromium.rs、lib.rs | 2 | 两个文件名之间的顿号、跨行的 DXMT 报错 |
| host | main.rs、static_main.rs | 6 | 壳打不开库、入口不在、提示失败、编译架构 |
| host | cli.rs | 12 | 启停和启动用法、秒数、参数、通道、令牌、路径和读取错误 |
| host | shells.rs、cocoa/paste.rs | 7 | 环境、程序、运行时不在，壳建立或切换失败，粘贴菜单 |
| host | run.rs | 17 | 运行条件、文件位置、入口、Mono、注册表、NLS |
| host | load.rs、module.rs、api_sets.rs、blocks.rs | 27 | 各 15、6、5、1 处。内存、参数、映像、导入导出和 API 集合 |
| host | runtime_registry.rs | 14 | 准备、超时、登记失败、重试时机、32 位和列表分隔符 |
| host | cocoa/notifications.m、tray.rs、dock.rs、console.rs、conpty/service/window.rs | 0 | 气泡、提示、窗口标题和控制台内容由程序提供，标准图标保留 |
| host | print/device.rs、cocoa/print.m、cocoa.rs、leaving.rs | 0 | PDF 名原已有键，改接用户覆盖。存储面板由系统提供，存不存由程序回答。保留纸张代号、启停的 asking、refused、silent 等协议 |
| 合计 |  | **102** | 本轮普查已知待搬 **0** |

启动器和解压目录的落盘名字、产品名、系统或 SQLite 原始原因、开发工具、调试输出、测试和 Windows 返回值不计。本轮普查时，仓库两套文件都只有简体中文和英文。文件放法见 [语言文件说明](../../locales/README.md)。

## B174 补查

按 ADR 0213 沿启动失败的调用链再查。子进程没收到 START、消息过长、共享页映射失败、注册表被其他版本占用、检查超时、描述符过多或不对，共七个键。两处消息过长用同一键。连同外层的 `base.failed`，这八句在底座的 30 份语言文件里都有。新增的 28 份只翻这批话，未逐种人工校对。测试检查缺键、占位符和语言选择，见 [B174](b174.md)。

## 验证记录

按任务要求离线、无窗口，在工作目录里另建管理目录和临时目录。编译均通过 nice 启动，沙盒拒绝设置优先级，原命令继续执行。没有提权。以下为实际输出节选。

```text
nice: setpriority: Operation not permitted
ok   diagnose-report
ok   installed-programs
ok   job-output
ok   language-files
ok   launcher-scale
ok   open-with
ok   progress-text
ok   settings-changes
Swift 测试全部通过
typecheck=0
```

三个 crate 跑 `cargo test --workspace --lib --bins --no-fail-fast`。按离线要求过滤掉 9 项要启动本地 HTTP 服务器的下载测试。第一次有两项未通过，未改动系统、缓存目录或测试断言。

```text
test disc::tests::mounts_a_real_image ... FAILED
    /usr/sbin/diskutil 退出码 1：Unable to run because unable to use the DiskManagement framework.
test result: FAILED. 157 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.70s
test result: ok. 89 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.18s
test shader_cache::tests::the_default_place_is_the_users_cache_folder ... FAILED
Mac 上总有用户缓存文件夹
test result: FAILED. 163 passed; 1 failed; 3 ignored; 0 measured; 9 filtered out; finished in 2.60s
```

最后一轮另外过滤掉上面两项，顺序是 keainie、keainie-core、keainie-wine。底座另跑 x86_64 的四项。主工作区 Clippy 查所有目标，底座查 base-host 的 x86_64 库和命令，均带 `-D warnings`。两工作区都跑了 `cargo fmt --all --check`。

```text
test result: ok. 157 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 3.60s
test result: ok. 89 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.14s
test result: ok. 163 passed; 0 failed; 3 ignored; 0 measured; 10 filtered out; finished in 2.43s
test shells::tests::every_language_says_the_same ... ok
test print::device::tests::default_and_modes ... ok
test runtime_registry::tests::what_is_missing_is_kept_with_the_seed ... ok
test texts::tests::translations ... ok
fmt=0
clippy=0
底座 fmt=0
底座 clippy=0
```

底座静态命令带 `KEAINIE_BASE_HEADLESS=1`，用 `--wait abc` 分别试 en、zh-Hans、fr-CA（临时的 fr.strings 只换了秒数那句）。第四行指定不存在的语言目录，选 en，不带参数。

```text
Could not run: Enter a duration in seconds
没能运行：要写几秒
没能运行：Essai
Could not run: Usage: keainie-base [--ntdll-start] <ntdll.dll> <program.exe> [arguments…]
```

`python3 -I tools/locale-move/left.py --check` 带正反例自测。用改前的四份源码在内存里试，依次列命中的处数、第一处的行号和开头。最后两行是改后整仓检查。它按常见调用找字面量，拼接、多次转手的字仍要审。

```text
apps/macos/main.swift 1 227 Keainie：\(url.lastPathComponent)
crates/keainie-wine/src/lib.rs 1 835 运行时 {} 不支持 DXMT：需要 Keainie 从 CrossOver 源码自建的 Wine（导出 macdrv_functions、\
base/crates/host/src/cocoa/paste.rs 1 17 粘贴
base/crates/host/src/cli.rs 8 30 没能运行：{error}
一共	0
定好了各种语言一样、留着的	7
```

没开窗口，也没量冷启动时间。真机上看欢迎页、运行标题、启动设置和已安装程序的长标签；注册表环境选择和卸载确认的按钮、文件名方向；程序坞里失效的图标、打印机列表。再看托盘、通知、控制台标题和退出确认是否仍按程序原话显示。
