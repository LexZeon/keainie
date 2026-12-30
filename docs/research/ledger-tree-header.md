# 重开注册表时，哪一笔能代替前面的账（B137⑤）

[ADR 0318 第 1、4、6 条](../adr/0318-one-registry-as-a-ledger.md)规定，程序写的改动一笔笔记，账长了压成树。
再开时接上最后一棵树，从它后面接着读。认错树会跳过前面的建键和写值。
[regshare 的真机答案](../../tools/nt-answers/regshare/windows-2025.tsv)中，child_reads、child_writes、rename 记录了程序之间读到的值。
下面只检验底座自己的存盘格式，没给 Windows 接口加规则。

## 两次重开

[以前核过](ledger-same-boot.md)首页指向一笔普通改值的情况。这次看的是普通记录和二进制数据恰好也带着树的记号。
在 cb937266 上先加两项[实盘测试](../../base/crates/host/src/hive.rs)，给每项单独建临时文件，改前 aarch64 输出如下。

```text
test hive::tests::tree_tag_in_path_keeps_previous_tree ... FAILED
test hive::tests::tree_tag_in_value_keeps_previous_entries ... FAILED
  left: Err(Status(3221225524))
 right: Ok([111, 110, 101])
test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 797 filtered out; finished in 0.02s
```

- 第一项先让底座压出一棵真树，里面有旧值 one。再直接在底座根键下建「合」，写入 two，最后在原键写 three。改测试文件的开机号，触发重查。
  账上路径从根的下一层写起。「合」是 U+5408，小端首字节 08。旧代码把两笔普通记录都认成了树。改后重查和再开都读回三个值，首页仍指向原树。
  这是特意造的顶层路径。通常路径以 MACHINE 或 USER 开头，下面的中文名不会因此触发误判。
- 第二项在普通键下先写 one，再写 96 字节的二进制值。保持开机号，模拟首页的树位置错指到这个值开头。数据里长度和记号像一笔树，根节点长度不合。
  改后找回 one 和整个二进制值，清掉错的位置，账尾没变，无需留下坏账副本。初测数据里根长为 0，终测改为 74，距正确长度只差 1 字节。

## 改动和边界

[流水账](../../base/crates/nt/src/registry/ledger.rs)的每一笔先写长度和校验，再写时间、路径和种类。树的时间是零，路径为空，种类 8 在偏移 20。
旧代码只比偏移 20。现在从文件取头的那一次读 25 字节（原来 21），同时看时间、路径长度、种类和根节点长度。根至少放得下固定字段，
根节点长度加 21 要等于整笔长度。拿到完整一笔时再核对实际长度。重查时仍按原办法校验整笔。

[改动树](../../base/crates/nt/src/registry/tree.rs)和流水账共用[读写字段](../../base/crates/nt/src/registry/record.rs)。字串前记字节数，
种子另有格式，没改。测试用固定字节核对写值和一棵 70 字节的树，另测七种改动、各处截短、头部字段逐项不符、根节点太短。
同次开机的快速检查不扫描整棵树，不能排除头部全都吻合但内容有误的情况。未模拟真实断电、盘满或第三方程序实际遇到这两种情况。

## 复验范围

底座格式和两种架构的全目标 clippy（-D warnings）通过。两边均有以下输出。

```text
test registry::ledger::tests::old_tree_layout_and_header ... ok
test registry::ledger::tests::old_value_layout ... ok
test registry::ledger::tests::tree_tag_in_an_ordinary_path ... ok
test hive::tests::tree_tag_in_path_keeps_previous_tree ... ok
test hive::tests::tree_tag_in_value_keeps_previous_entries ... ok
```

| 架构 | 注册表、登记脚本、种子和名字 | 账本、注册表入口和运行时登记 | 给 rt 补跑 | 监看入口 |
|---|---:|---:|---:|---:|
| aarch64 | 66 | 52 | 2 | 8 |
| x86_64 | 66 | 53 | 3 | 8 |

表内均为通过数，每组 0 failed。跳过 400 线程的 one_of_many_goes_on_with_what_was_left，未跑 x86_64 单独计时的 cost_of_an_empty_day。
实盘题在一个进程里分别打开文件，不代替 Windows 程序间的读写验证。

为限制测试家占用，把小题脚本复制到 target-cx，改回原题目录并去掉并行启动，计分没改。六份输出和本工作目录里上轮 small.LDfwWU 的同名文本逐字节相同。
按 small.txt 逐行比真机答案，每行最多计一次。下表为相符行数和答案总行数。

| 题 | 64 位 | 32 位 |
|---|---:|---:|
| reglink.c | 46/46 | 46/46 |
| wowreg.c | 226/232 | 300/304 |
| wowmark.c | 303/362 | 270/362 |

日志报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。没跑跨进程的 regshare.c。

## 沙盒外复测

在有 rt、night-tools 和足够编译空间的工作树根执行。末项要能跨进程，两种位数应各对上 48 行。小题脚本各自清测试家，另留的细账目录看完清掉。

```sh
(
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=3 KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/tree-header.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export KEAINIE_HOME="$work/home" TMPDIR="$work" KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
mkdir "$KEAINIE_HOME"
(
cd base
cargo fmt --all --check
for arch in aarch64 x86_64; do
    t="$arch-apple-darwin"
    cargo clippy -j 3 --all-targets --target "$t" -- -D warnings
    cargo test -j 3 --target "$t" -p base-nt --lib -- registry:: registrar:: seed:: names::tests:: --test-threads=1
    cargo test -j 3 --target "$t" -p base-host --lib -- hive::tests:: calls::keys::tests:: runtime_registry:: --test-threads=1 --skip one_of_many_goes_on_with_what_was_left
    cargo test -j 3 --target "$t" -p base-host --lib -- runtime_registry:: --ignored --test-threads=1
    cargo test -j 3 --target "$t" -p base-host --test key_watches -- --test-threads=1
done
)
for q in reglink.c wowreg.c wowmark.c regshare.c; do bash night-tools/small.sh "$q"; done
)
```
