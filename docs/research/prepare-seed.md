# 本机预备中断后再建环境（B142⑧，2026-12-27）

> 以下为旧提交 `70fc2c63` 的 self-d-010 记录。第二批复验另列。

[ADR 0320 第十条](../adr/0320-one-home-per-environment.md)要求预备没完成时仍能建环境。按 macOS 的 rename(2)，一次换名只换一个目录项。
旧版先换 `registry.folders`，再换 `registry.seed`。后一次失败或两个写者交错时，两份都能读完，却可能来自两轮。

## 复现和回归

[宿主测试](../../base/crates/host/src/runtime_registry.rs) `interrupted_preparation_does_not_mix_two_runs` 直接布置两次换名之间的盘面。
原生改前输出如下。只证明底座会采纳错误清单，没量中断概率，也没观察到用户文件损失。

~~~text
  left: Some(["另一批的目录"])
 right: None
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 750 filtered out; finished in 0.00s
~~~

按 [ADR 0357](../adr/0357-prepared-seed.md) 把两份装在一个文件里，环境自己的种子仍只映射原格式。
回归覆盖旧单错配和截短、临时名占用时保留旧文件和占位内容、重试、逐字节截断以及目录和树各翻转一位。
另用固定字节核对随包格式。两架构均含直接读运行时 DLL 的测试，x86_64 多一项 conwin_setup。

~~~text
test result: ok. 26 passed; 0 failed; 0 ignored; 0 measured; 726 filtered out; finished in 2.69s
test result: ok. 27 passed; 0 failed; 0 ignored; 0 measured; 844 filtered out; finished in 5.86s
~~~

## 用现有运行时开五张新盘

下面每行末尾是这次启动的底座进程数，靠各进程自报。只在建环境时计数，预备和后台预热不算。
第一次预备、再备、只留共享文件头 512 字节、重新预备、只给拼包文件。第三次多两批登记，分别跑 32 位和 64 位。
五次沿用第一张盘的电脑名和机器号，环境种子用 cmp 逐份对过，命令退出 0。

~~~text
first 1
again 1
broken 3
repaired 1
packed 1
 2789573 first/runtime-registry.seed
~~~

五次还各有一句 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`。没试跨进程传句柄，没提权。
没做强停、真实盘满、掉电或两进程同时换包。旧题 `tools/nt-answers/prepare.sh` 涉及挂盘和进程组，更新了文件数和文件头的判定，只查过语法。
在有配套 rt 的 Mac 仓库根用下面的命令复测，临时家和库副本放在 target-cx，运行时数据目录用链接。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p target-cx
work=$(mktemp -d "$PWD/target-cx/p.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME" "$work/bin" "$work/share"
trap 'rm -rf -- "$work"' EXIT
(cd base && cargo build --offline -j 3 -p base-host --target x86_64-apple-darwin)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
cp -cRp rt/lib "$work/"
ln -s "$PWD/rt/share/wine" "$work/share/wine"
ln -s "$PWD/rt/share/icu" "$work/share/icu"
cd "$work"
base="$work/bin/keainie-base"
nt="$work/lib/wine/x86_64-windows/ntdll.dll"
seed=share/keainie/registry.seed
unset KEAINIE_BASE_HOME
start_case() {
    mkdir "$1" "$1/pids"
    if [ "$1" != first ]; then cp first/{machine-guid,computer-name} "$1/"; fi
    KEAINIE_BASE_HOME="$work/$1" KEAINIE_BASE_TEST_PIDS="$work/$1/pids" "$base" --ntdll-start "$nt" cmd /c exit </dev/null
    count=$(find "$1/pids" -type f | wc -l | tr -d ' ')
    echo "$1 $count"
    test "$count" = "$2"
    cmp first/runtime-registry.seed "$1/runtime-registry.seed"
}
"$base" --prepare "$nt"
test "$(head -c 8 "$seed")" = KNREADY1
test ! -e share/keainie/registry.folders
start_case first 1
"$base" --prepare "$nt"
start_case again 1
mv "$seed" saved
head -c 512 saved > "$seed"
start_case broken 3
"$base" --prepare "$nt"
start_case repaired 1
"$base" --pack-seed "$nt"
test "$(head -c 8 share/keainie/firstopen.bin)" = KNFIRST1
mv "$seed" second
start_case packed 1
wc -c first/runtime-registry.seed
~~~
