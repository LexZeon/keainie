# 首进程的配置和子进程的环境块（B142②，2026-12-28）

> 这是旧提交 `70fc2c63` 的记录。本次合入、复测和保留项见第三批。

[ADR 0133](../adr/0133-start-data-and-direct-imports.md) 不把 Mac 的环境整体交给程序。
[ADR 0215](../adr/0215-first-process-environment.md) 定了第一份环境怎么造。
[第四十四批](../../tools/nt-answers/q_env.h)的 [64 位](../../tools/nt-answers/windows/windows-2025.tsv)
和 [32 位](../../tools/nt-answers/windows32/windows-2025.tsv)真 Windows 答卷中，
`env_default_order` 都是 `8sefgp2wuvtli34jmno9bcdxah056rq71`，按名字排。
`env_child_null_same` 都答 `exit=440001`，`env_child_given` 都答 `exit=44040d`。
父进程给空指针时继承，另给块时按给的来。微软公开文档 CreateProcessW 说了名和值之间的等号和各项结尾的零。

## 两边怎么接

[管理器](../../crates/keainie-wine/src/base.rs)原来只把 `keainie.json` 的 `env` 交给 Mac 进程。
[底座](../../base/crates/host/src/run.rs)自己造 Windows 环境块，那些值就没进程序。
比如 M12 里跑脚本、编译程序要指定工具目录，或者 [ADR 0303](../adr/0303-render-passes-and-shown-refresh-rate.md) 里想指定图形日志级别。

[ADR 0320](../adr/0320-one-home-per-environment.md) 这次给管理器和底座约定了以下做法。

- 管理器沿用原有的 Mac 侧设置，另用 `KEAINIE_BASE_ENV_V1` 装明确写给程序的项。普通项会占两份启动空间，特大的配置可能先碰到系统的启动参数长度限制。
  从管理器开时会去掉外面传来的同名项。不给程序任何 `KEAINIE_` 开头的配置（不分 ASCII 大小写），也不让配置改底座的家。
- 每项是十进制 UTF-8 字节数、冒号、`名=值`。名字为空、带等号或含零，以及值含零，管理器拒绝。传来的项读不完整，[底座](../../base/crates/host/src/configured.rs)整份不用。
  没有末尾总数，在两项正中间切断且前项完整时辨认不出。只从传来的内容取值，不用它列的名字回查 Mac 的环境。
- 先造默认值、合并登记项，再放启动设置，最后照 32、64 位调整。启动设置里的 Path 覆盖旧值。值里的换行、等号、百分号和空字符串原样保留。
  大小写不同的同名配置按管理器的有序表依次放，后值覆盖前值，名字沿用首次拼法。非 ASCII 名字沿用底座现有的逐个 UTF-16 单元大写比较，没验所有语言。
- 换程序坞的壳或回退到原入口时照带。Windows 子进程、另开的登记、预备、服务管理器和会话收尾入口去掉传递项。
  新管理器配旧底座，仍只有原来的 Mac 侧设置。绕过管理器直接点程序坞固定的图标也不读配置。

## 实测

用临时家，从管理器的 Runtime::launch 开 [C 题](../../base/tests/configured.c)。在同一环境里先给配置，再清空重开。
改前第一格 `configured 64 on 2`，表示同名项数不对。改后两轮都得到下面四行。

```text
configured 64 on 0
configured 64 off 0
configured 32 on 0
configured 32 off 0
```

只看指定项和数目，不打印变量内容。验了大小写重复、中文、换行、等号、字面的 %TEMP%、空值、覆盖 TEMP、处理器架构。
Mac 单独设的 KN_MAC_ONLY、底座语言、家和传递项在程序里都没读到。初始化走真的底座，配置在测试内交给管理器，没从 App 操作或改用户文件。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑跨进程格。

## 子进程拿到什么（self-d-050）

上面的真机卷还有三格。父子位数相同，`env_child_unsorted` 答 `440301`（三项原顺序），
`env_child_empty` 答 `440000`（零项），`env_child_ansi` 答 `440101`（转宽后一项）。
[裸环境答卷](../../tools/nt-answers/bareenv/windows-2025.tsv)又说 `BareEnv/nothing/user` 是 1，给空块也能问到和父进程相同的用户名。

[同进程题](../../base/crates/host/src/calls/child_environment.rs)用 Start 摆出父进程要交的启动参数，
让 read_launch 从内存读出来，经 Launch 编码、START 消息收发和解码，最后走[启动时的选择](../../base/crates/host/src/configured.rs)。
先把真机 given 四项和最后的块直接对比，aarch64 原答如下。

~~~text
  left: ["=C:=C:\\k44", "A44=one", "b44=Two", "K44=中文", "KEAINIE_USERNAME=Keainie"]
 right: ["=C:=C:\\k44", "A44=one", "b44=Two", "K44=中文"]
~~~

消息交接时四项完全相同。多出来的在交接以后，[ADR 0257](../adr/0257-game-probe-and-user-folders.md) 记了缘由。
现用的 advapi32 靠它认用户名，直接删掉会影响用户目录。这轮保留原约定，分别断言交接时逐项相同、补项后只多这一项。
这四格不能计入真机全对。启动 DLL 还可能再改环境，见 [ADR 0215](../adr/0215-first-process-environment.md)。

- 继承格按 `env_child_null_same`，先给管理器配置，再改值、删项，留一个空值。同位数整块不变。
  跨位数按微软 WOW64 Implementation Details 和两份 `env_self_*` 核对处理器和两组程序目录。四种组合都在内存里走，不含 DLL 的 ANSI 转换。
- 只给首进程读登记项和配置。用截在半项的配置分别查回退到登记项和初值。给子进程的 Mac 命令也查一遍，确认明确移除了传递项。
- [WOW64 两种转换](../../base/crates/nt/src/wow.rs)共用查值和写回。临时对照取改前两函数，枚举 17 项的全部子集，含同名异写、空值、隐藏名、缺等号、换行和补充平面字符，轮换起点，部分倒序。两架构各答
  `131072 份输入，两个方向共 262144 次，新旧逐项相同`。重复名等边界只比改前结果。

这轮在 aarch64、x86_64 串行跑 start、wow、child、configured 和 child_environment 的单测。x86_64 另有 PowerShell 路径题。
NT 各过 21，宿主各过 15、16。更新后的 C 题按下段去掉 KN_CONFIGURED_FAMILY，首进程四行和前次相同，沙盒的传句柄提示也相同。
同进程的三项新题可在底座工作区用以下命令筛选，沿用下段的临时家和编译设置。

~~~sh
cargo test --locked -j 3 --target aarch64-apple-darwin -p base-host --lib -- child_environment --test-threads=1
~~~

## 沙盒外复测

有 rt、Rust 和两套 MinGW 的 Mac 仓库根执行。去掉 KN_CONFIGURED_FAMILY 只跑上面的四格。
加上后，每种位数还应有 inherited、given、empty、family 四行以 0 结尾。先改父进程的值、删除 KnEmpty 再继承，随后另给块、给空块。
C 题逐项数指定名字，区分缺项和空值，不要求其它变量的总数和真机一致。
真窗口程序的程序坞换壳和已有图标、旧版配套、很长的配置未实测。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/configured.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$work/bin" "$KEAINIE_HOME"
ln -s "$PWD/rt/lib" "$work/lib"
ln -s "$PWD/rt/share" "$work/share"
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
cp -c "$b/keainie-base" "$b/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
x86_64-w64-mingw32-gcc -Wall -Wextra -Werror base/tests/configured.c -o "$work/configured64.exe"
i686-w64-mingw32-gcc -Wall -Wextra -Werror base/tests/configured.c -o "$work/configured32.exe"
export KN_CONFIGURED_TEST="$work" KN_MAC_ONLY=hidden
export KN_CONFIGURED_FAMILY=1
cargo test --locked -j 3 -p keainie-wine --lib configured_variables_reach_the_program -- --ignored --nocapture
~~~
