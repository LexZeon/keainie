# 停程序，保留环境（B142⑩）

依据 [ADR 0320 第四条](../adr/0320-one-home-per-environment.md)、微软公开文档 WM_QUERYENDSESSION、WM_ENDSESSION 和真机题
[restartgone.c](../../tools/nt-answers/restartgone.c)，退出请求可以被拒绝。底座原来已经会问，管理器里只有删除环境才走这一步。
这次把单独的退出请求接进命令行，沿用原协议，没有新增 Windows 行为或 MCP 工具。预编译包要随新版更新。

## 用法和边界

`keainie env stop <名字> [--json]` 停一个环境。先保存、等后台工作完成。底座收到不带秒数的 `--stop`，先问有窗口的程序。
独立的无窗口任务可能直接结束。Wine 按 [ADR 0210](../adr/0210-keep-the-session-30-seconds.md) 查用户程序，已知还有程序就请用户先关。
没有列出程序也不能直接叫 `wineserver -k`。沿用换设置的 `wait_idle`，连续三次看见空闲才收服务端，忙或看不清就等，限时 15 秒。
不会为此修改下次的 linger 设置。沿用环境文件锁，与管理器启动、换运行时和删除串行。
不支持 `--force`、`--launchers`。不进清理程序坞图标、启动器或废纸篓的代码。

| 退出码 | JSON 的 state | 含义 |
|---|---|---|
| 0 | stopped | 运行时报告已停，也包括本来就空着 |
| 0 | absent | 环境目录不存在，没有创建 |
| 3 | still-open | reason 为 refused、silent 或 open，对应拒绝、无响应、Wine 仍有程序。programs 是可知的名字，可能为空 |
| 1 | 无 | 参数、配置、路径、运行时或等待出错，在标准错误说明 |

拒绝后先处理没存的东西。程序名来自运行时，按数据看。没有新加阻止用户另开程序的机制。
手动替换目录、绕开管理器直接启动、子进程还没登记就遇到父进程退出（B142⑰）仍可能影响结果。
不承诺程序自身没有改文件。持锁检查环境名、配置和路径，无法防止检查之后另一个 Mac 程序换掉它们。

## 先跑旧版，再接入口

[命令行测试](../../crates/keainie/tests/env_stop.rs)在临时家里摆两个环境，替身只记收到的家和参数。
改前 aarch64 的前三题全错。接入口后有两题过，缺拒绝时的程序名。加完文案再测繁体地区，发现 zh-TW 仍答简体。
另写 fr 和 fr-CA 两份用户表测旧命令，第一版连删除帮助也改成了 FR。改成只铺补译里的键后恢复。

~~~text
错误：不认识的命令：env stop demo。运行 keainie help 查看用法
test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.17s
zh-TW Output { status: ExitStatus(unix_wait_status(0)), stdout: "环境 demo 已停止\n", stderr: "" }
~~~

按 ADR 0213、0374，中英全本和 28 份命令行补译各查 7 个键，逐句比占位、用户覆盖和地区回退。JSON 不随语言换。
两种架构的 CLI 各对本次编出的 x86_64 底座连停空环境，逐一比成功消息，另设 KEAINIE_LOCALES 读仓库的语言目录。
存档标记叫「留着」。空环境没有启动过 Windows 程序，不能据此断定能停下真实程序。

~~~text
aarch64 30/30
zh-TW 已停止環境「empty」。
fr-CA Environnement « empty » arrêté.
{"name":"empty","state":"stopped"} 留着
x86_64 30/30
zh-TW 已停止環境「empty」。
fr-CA Environnement « empty » arrêté.
{"name":"empty","state":"stopped"} 留着
~~~

两工作区格式、双架构全目标 Clippy 禁警告、30 份 plutil 通过。每架构管理器单元 37、集成 11（停止 4、参数 3、共享 3、选项原子性 1），
运行时替身和 Wine 忙闲判定 6、NT 会话 4。宿主 leaving 只在 x86_64 编译，测 4 项。未验母语质量、真实桌面、实际 Wine 和真实程序间通信。

## 沙盒外

在有 rt、MinGW 和 Rust 双目标的 Mac 验收副本根执行。先重跑管理器的替身和 Wine 进程识别题。
后者会读系统进程表，只在沙盒外跑。再跑[有窗口但无头的写稿题](../../tools/nt-answers/leave-state.c)，它拒绝退出后继续写完自行结束。
第一次应退 3，答 refused，稿子共 40 行加 DONE，第二次应答 stopped。只在测试家跑。脚本不检查真实 Wine 的后台服务，另用专用 Wine 测试环境验。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/stop.XXXXXX")
child=
cleanup() {
    if [ -n "$child" ]; then wait "$child" || true; fi
    rm -r -- "${work:?}"
}
trap cleanup EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_LANGUAGE=zh-Hans
mkdir "$KEAINIE_HOME"
cargo test --offline --locked -j 3 --target aarch64-apple-darwin -p keainie --test env_stop -- --test-threads=1
cargo test --offline --locked -j 3 --target aarch64-apple-darwin -p keainie-wine --lib programs_in_a_wine_environment_are_not_ended_unasked -- --test-threads=1
(cd base && cargo build --locked --offline -j 3 --target x86_64-apple-darwin -p base-host)
cli="$CARGO_TARGET_DIR/aarch64-apple-darwin/debug/keainie"
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
rt="$KEAINIE_HOME/runtimes/own"
envdir="$KEAINIE_HOME/envs/demo"
prefix="$envdir/prefix"
mkdir -p "$rt/bin" "$prefix/drive_c" "$prefix/dosdevices"
cp rt/keainie-runtime.json "$rt/"
ln -s "$PWD/rt/lib" "$rt/lib"
cp -c "$bin/keainie-base" "$bin/libbase_host.dylib" "$rt/bin/"
ln -s ../drive_c "$prefix/dosdevices/c:"
echo '{"name":"demo","schema":1,"runtime":"keainie-base-0.1.0","graphics":"auto","sync":"auto","retina":false,"advertise_avx":false}' > "$envdir/keainie.json"
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static -o "$prefix/drive_c/state.exe" tools/nt-answers/leave-state.c -lole32
(cd "$prefix/drive_c" && KEAINIE_BASE_HOME="$prefix" exec "$bin/keainie-base" --ntdll-start "$rt/lib/wine/x86_64-windows/ntdll.dll" state.exe 'C:\saved.txt' show no psave:4) > "$work/log" &
child=$!
for ((i=0;i<300;i++)); do
    if grep -q ready "$work/log"; then break; fi
    sleep 0.1
done
grep -q ready "$work/log"
code=0
"$cli" env stop demo --json > "$work/reply" || code=$?
cat "$work/reply"
test "$code" = 3
grep -q '"reason":"refused"' "$work/reply"
wait "$child"
child=
awk '{sub(/\r$/, "")} NR<=40 && $0!=("line " (NR-1)) {bad=1} END {exit (bad || NR!=41 || $0!="DONE")}' "$prefix/drive_c/saved.txt"
"$cli" env stop demo --json | grep '"state":"stopped"'
~~~
