# 等待同一份下载（B142⑳，2026-12-28）

按 [ADR 0028](../adr/0028-download-cache.md) 用原下载缓存，按 [ADR 0079](../adr/0079-machine-readable-launch-events.md) 给启动窗口逐行输出。
Rust 标准库 [File::metadata](https://doc.rust-lang.org/std/fs/struct.File.html#method.metadata) 和 [Metadata::len](https://doc.rust-lang.org/std/fs/struct.Metadata.html#method.len) 能从已打开的文件读出字节数。
这是 Keainie 自己的等候提示，不改变 Windows 接口。

## 读哪一份

运行时及其依赖、组件、底座附件原来每隔 100 毫秒试一次锁。没拿到锁，仍先查别人装好没有。还没装好才从刚刚试锁的文件读长度，不重新按名字找。
这样即使文件已从半截改成整包，原名又有了别的内容，也不会把另一份的长度报出来。读完就关掉，不占着文件睡觉。

包名来自钉死的清单，下载百分比用当前字节数除以清单大小，向下取整。第一次直接报，以后和上次不同且相隔至少一秒才报。坏的半截清空后可以回到 0%。
总数为零、文件过长、不是普通文件或读不到长度时跳过。100% 只表示字节已到齐，仍要等大小、摘要和安装检查。安装完成就返回，不补写 100%。
等候提示仍只说一次。按 [ADR 0213](../adr/0213-ui-text-in-replaceable-language-files.md) 随命令行选语言，进度另写标准错误，输出失败不改变安装结果。
`--json` 静默。启动前补 Mono 时，`--events` 仍关闭 curl 的回车进度条，保留等包的整行消息。

## 离线实测

测试家在本目录的 target-cx 下。测试进程持有缓存文件的独占锁，改长度模拟另一份下载，另起真正的命令行等它。没有下载第三方包，没有启动 Windows 程序。

- 组件题先把 DXMT 半截设为四分之一，再改到一半。改前 aarch64 新题报 `left: ""`。改后普通命令只提醒一次，标准错误逐行核对如下。同一时间另一个 `--json` 的标准错误为空，返回一个 JSON 对象，状态为 `already-installed`。锁仍在时写入替身组件清单，两个命令都能结束，半截长度未变。

      keainie-dxmt-v0.81-k3 已下载 25%
      keainie-dxmt-v0.81-k3 已下载 50%

- 附件题用只有文件头的 .NET 样本，日语 `run --events` 收到 `wine-mono-10.4.1 を 50% ダウンロード済み`。此时撤下测试清单，命令报错结束，没有发 launched。
- 运行时题临时按 `runtime available --json` 中的大小把 Wine 稳定版半截设成 37%，每种语言起一次 `runtime install`，见到标准错误后用一次换名摆入替身清单。两种架构各 30 行逐字一致，含土耳其语的 `%37`。首次文字对照发现阿拉伯语少了方向标记。按 Unicode UAX #9 和命令行的做法给参数加 FSI、PDI 后，两种架构的阿拉伯语和希伯来语分别核对包名、数字的边界。母语措辞和窗口实际排版待验。
- 单测用固定时刻核对 999、1000 毫秒，另验不足 1% 的变化、回到零、超长、零总数、最大整数和改名后旧名复用。没有改下载重试、校验和加锁顺序。

## 沙盒外复验

在允许本机回环和测试子进程的 Mac 验收副本根运行。前两题仍用本地文件，末两题用仓库自带的回环服务器，核对同一份只下一次、先到的测试进程被结束后从半截接手。要有 Rust 两套目标、Rosetta 和已缓存的依赖。还要另验真实慢网、旧版并发、真窗口显示和母语措辞。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/download-wait.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" CURL_HOME="$work"
mkdir "$KEAINIE_HOME"
for arch in x86_64 aarch64; do
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p keainie --test addons waiting_ -- --test-threads=1
    cargo test --offline -j 3 --target "$arch-apple-darwin" -p keainie-wine --lib -- --test-threads=1 \
        download::tests::the_same_thing_is_downloaded_once download::tests::who_waits_goes_on_from_the_half_the_dead_one_left
done
~~~
