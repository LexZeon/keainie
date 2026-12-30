# 注册表追账时漏掉改名（B137⑤）

Server 2025 的 [64 位](../../tools/nt-answers/regshare/windows-2025.tsv)和 [32 位](../../tools/nt-answers/small32/regshare.windows-2025.txt)
regshare 答卷各 48 行。rename 答 0 0 9，rename_old 答 2，rename_new 答 0。
一方改了名，另一方的原句柄仍跟着那把键。hears_unvalue 答 1 2，删掉值要通知另一方，随后按名查不到。
以下故障只涉及 [ADR 0318](../adr/0318-one-registry-as-a-ledger.md) 的 Mac 账本。

## 两边看到的值不同

在 9404a30b4 上先加[临时账本题](../../base/crates/host/src/hive/tests/follow.rs)。同一进程独立打开两份，甲写入 keep=one，乙持有原句柄。
甲改名，写入 131075 字节，乙追上。甲再改名、共享压短、最后改成 New。另开文件把新树的整笔长度和根节点长度都加上最后一次改名的长度。
此时只看两个长度仍然相符。乙追账后删 keep，原句柄说已经没有，甲在 New 下仍读到 one。没动账本的开机号、树位置或校验字段。

另试只动树末字节、让树位置指着下一笔、把位置写成无符号八字节的最大值。三题原来都能写，触发了通知、公布了新账尾。
还试了已经读完，文件末尾只留到已公布账尾前一个字节。这时继续写会在旧账留下空洞。判错只针对这些人为制造的损坏，不代表实际发生频率。

两种架构修前各有以下输出。第一行是树长度包含改名一题，元组依次是删值结果、是否收到通知、是否继续公布账尾。

~~~text
原句柄 Err(Status(3221225524))，改名方 Ok([111, 110, 101])
  left: (Ok(()), true, true)
 right: (Err(Status(3221225805)), false, false)
test result: FAILED. 1 passed; 5 failed; 0 ignored
~~~

## 修复和边界

按 [ADR 0394](../adr/0394-ledger-follow.md)，[宿主](../../base/crates/host/src/hive.rs)追账先核对本地进度、树位置、公布的账尾和文件长度。
先照做树前的账，按块核对整棵树后再读后面的账。[NT](../../base/crates/nt/src/registry/ledger.rs)沿用原来的校验次序。
不再按首页声称的全部未读长度一次分配。每批最多 64 KiB，遇到跨块的单笔大值或成对建键才扩到该笔大小。
已读到末尾的写方仍会在原有的文件名检查中核对长度。查长度先取已公布的账尾，免得把正常追加看成截短。

- 坏树和位置异常都连试两次，拒绝删值，文件逐字节不动，不通知。原件复原后重试才通知。核对原句柄指向 New，甲和关掉重开的都已查不到 keep，大值逐字节还在。
- 原账截短后不能续写，长度没变。补回缺字后再写，重开能取到新值。另试账尾为 2⁶⁴−1、2⁴⁸、文件末尾外一字节和零，恢复后按新路径写入。
- 连跨三棵树，分别看见和没看见最新位置。另用两种长类名使建键本身或紧随的描述符跨块，破坏第二条后不能见到新键，恢复后重试。
- NT 用 16 种尾长核对整笔与分块结果，另试短一字节、块未对齐、多给一字节和中间改字。初测截短题误以为一定要到最后才报错，实际在末块未对齐时就拒绝了。改为两处拒绝都认。成对建键逐字节试补读长度。

本轮只处理运行中追读时遇到的新账和续写时可见的截短。读失败沿用最后照做的本地结果。单笔大值仍需要整笔内存。
已经读过的等长旧账改写、核对完某块后再改、最后查名后换件、在用的首页或启动时映射的树被截短仍有风险。

## 实测

test 配置，关增量和调试信息。两份打开同一临时账本，甲用同一把键改同一值，每批 1000 次四字节或 4 次 262147 字节。
每批写完让账本尝试共享压短，另计乙一次追完的耗时，计时后逐字节比末值。压短本身不计时。各取 9 批的单次平均纳秒的中位。
两次构建分开跑，负载会影响结果。跨过大树要多读和校验，未测真实应用启动和安装时长。

| 架构 | 每值字节 | 写入改前 | 写入改后 | 追读改前 | 追读改后 |
|---|---:|---:|---:|---:|---:|
| aarch64 | 4 | 14927 | 14340 | 2859 | 2761 |
| x86_64 | 4 | 18127 | 17115 | 4749 | 4606 |
| aarch64 | 262147 | 312187 | 383229 | 246354 | 424989 |
| x86_64 | 262147 | 479104 | 477448 | 362218 | 524698 |

aarch64 第一版大值追读每笔 923677 纳秒，后来让同一段账内的各批共用已扩展的缓冲区。
定稿大值追读两架构分别慢约 73% 和 45%。小值的差异很小，不能据此认定提速。

两架构含计时各跑一次，另各三轮不含计时。宿主合跑 hive、calls::keys、reboot 的 tests，略过 400 线程题和手动题，
给盘符写失败的通知题单独开临时家。NT 合跑 registry::。下列摘自定稿输出。

~~~text
test hive::tests::follow::length_includes_rename ... ok
test hive::tests::follow::two_records_across_boundary ... ok
test result: ok. 9 passed; 0 failed; 0 ignored
test result: ok. 8 passed; 0 failed; 1 ignored
aarch64 宿主 test result: ok. 176 passed; 0 failed; 9 ignored
x86_64  宿主 test result: ok. 177 passed; 0 failed; 10 ignored
独立家各     test result: ok. 1 passed; 0 failed; 0 ignored
NT 各         test result: ok. 81 passed; 0 failed; 0 ignored
~~~

## 沙盒外复验

本机只验同进程多份打开。未验跨进程、真实断电和盘满。下列脚本在带 rt、timeout、两套 MinGW-w64 的独立 Mac 验收树根运行。
用空的 target-cx，先验故障题和计时，再沿用[共享压短](ledger-shared-tree.md)的父子大值题、重开和 regshare 双卷各 48 行。
父子题检查正常读写，损坏和修复只在临时账本单元测试里做。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/follow.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home"
mkdir "$KEAINIE_HOME"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        hive::tests::follow:: --include-ignored --test-threads=1 --nocapture)
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- \
        registry::ledger::tests:: --test-threads=1)
done
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-shared-tree.md | sed '1d;$d' | bash
)
~~~
