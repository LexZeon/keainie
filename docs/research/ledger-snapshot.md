# 接上注册表后再读子键（B137⑤）

[Server 2025 的 regshare 答卷](../../tools/nt-answers/regshare/windows-2025.tsv)中 child_reads、child_writes、died 核对其他进程写入的值。
[ADR 0318 第 1、4、6 条](../adr/0318-one-registry-as-a-ledger.md)规定后写的改动追加到账尾，树用到哪把键才展开哪把。
[ADR 0391](../adr/0391-ledger-start.md)要求把账读完整才能接入、做续装。这里检查的是底座自己的文件，未推断 Windows 修复注册表的行为。

## 同一份账能读出三个值

在 121ce2798 上先加[临时账本题](../../base/crates/host/src/hive/tests/snapshot.rs)。初次漏建父键，返回 Status(3221225524)，
改成逐层建键后重测。每次写 131085 个 7，关闭再打开，把流水账压成一棵树。新开一份注册表，先不查最下面的 Cold。
用另一把文件句柄把树换成一笔同长、校验正确、值全是 6 的树。另一次截到首页之后 64 KiB，再补回原长。
取值时核对长度、第 65537 个字节和末字节。两种架构分别得到以下结果。

~~~text
late_read_after_equal_rewrite
  left: (Ok((131085, 6, 6)), Ok((131085, 6, 6)))
 right: (Ok((131085, 7, 7)), Ok((131085, 7, 7)))
late_read_after_regrowth
  left: Ok((131085, 0, 0))
 right: Ok((131085, 7, 7))
different_valid_tree_before_connect
  left: (false, true, true)
 right: (true, false, false)
test result: FAILED. 1 passed; 3 failed; 0 ignored
~~~

最后一例在开门核对之后、接入之前换树。三项分别是出错、进入续装回调、已接上账本。通过的那项是原有计时题。
旧版只试补回长度再读，没在文件短着时碰映射。Apple mmap(2)、ftruncate(2) 说明这种访问有风险，不能据此说已观察到崩溃。

## 只共享首页

- [hive.rs](../../base/crates/host/src/hive.rs) 按 Apple pread(2) 读出树，核对两层长度和整笔。树大于 64 KiB 时申请余下空间，逐块补全。
  认出范围后读不全，返回读取错误，不能当校验不合去修账。仍照原来的办法处理校验确实不合的完整记录。
- 初读和压短回放前分块对照原字节。位置倒退、原处变长变短或换入另一笔都停止。别人刚在后面压成新树，接上时核对那棵新树。
  不再用文件时间决定是否需要复核。后续查键用核过的那份内存，后来正常写的值从账尾追读。
- 加测发现第一版漏了本次共享压短新写的树。aarch64 的 new_tree_replaced_before_connect 得到「left: (false, true)」。
  现在独占换账保留草稿的整笔，共享压短保留刚才写出的整笔，补回长度并去掉尾部预留的四个零。两条路都和原件再比一次。
- 新版还测了文件仍短时展开子键，逐字节读到全部 7，不能续写。补回原件后，同一句柄可写，重开读到 next。
  读正文前截到一块或少一字节都报 UnexpectedEof。另查共享树位置前进和倒退，原件恢复后重开，以及同进程两份打开之间的正常追加。

## 重开代价

用原有 cost_of_reopening_a_tree，test 配置，关增量和调试信息，单线程。每次建临时账、压短、预热均不计时。
两种架构各在修改前后先随故障题跑一次，再分开跑五轮，共 20 轮单独计时，失败 0 轮。下表为五轮平均微秒的中位数，先旧后新。
空账也有波动，不能把全部差值都算在读树上。

| 值大小 | 每轮次数 | aarch64 前 | 后 | x86_64 前 | 后 |
|---|---:|---:|---:|---:|---:|
| 空 | 300 | 69.618 | 86.316 | 92.292 | 95.891 |
| 64 KiB | 200 | 142.290 | 162.269 | 192.167 | 210.673 |
| 1 MiB | 50 | 973.872 | 1108.938 | 1388.258 | 1493.211 |
| 8 MiB | 10 | 7349.462 | 8366.179 | 10560.675 | 10996.658 |

aarch64 中间版给整棵树逐字节清零，8 MiB 一轮平均 28337.217 微秒，改成按块后如表。应另在发布配置和实际应用中量启动代价。
原先文件页可由几个进程共享，现在每个进程在还有未展开的键引用树时保留整笔私有字节。压短时新旧树可能同时在内存里。
没测多进程总内存。首页仍是共享映射，不能截掉。最后一次比完某一块再改它、已读旧账被改后继续写、整份账在启动前被换成另一份有效账，都没解决。

## 验收

根和底座各过 cargo fmt --all --check、两架构 cargo clippy --offline --locked -j 3 --all-targets --target 对应架构 -- -D warnings。
宿主选 hive::tests::、calls::keys::tests::、reboot::tests::，略过 400 线程的 one_of_many_goes_on_with_what_was_left，单线程串行。
failed_drive_record_does_not_notify 另给尚未建立的 KEAINIE_BASE_HOME。NT 选 registry::。宿主数字已含八项新题，重开计时另外跑。

~~~text
aarch64 宿主 test result: ok. 184 passed; 0 failed; 9 ignored
x86_64  宿主 test result: ok. 185 passed; 0 failed; 10 ignored
独立家各     test result: ok. 1 passed; 0 failed; 0 ignored
NT 各         test result: ok. 81 passed; 0 failed; 0 ignored
~~~

[父子大值题](../../base/tests/ledger-shared-tree.c)加了只写值就退出的入口。两种位数各用一个新家，三次运行分别写、核对后改、再核对。
下列是两边相同的输出，最后一行是从账本读到的树位置记号、整笔字节数、账尾。记号 1 表示树是第一笔。
每次启动还报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，没有做跨进程验收。

~~~text
--write 262147 1
--reply 262147 1
--check 262147 1
独占树 1 262843 263064
~~~

## 沙盒外复验

在带 rt、timeout 和两套 MinGW-w64 的独立 Mac 验收树根，使用空的 target-cx。
先测故障、顺序重开，再按[共享压短](ledger-shared-tree.md)里的脚本跑真正的父子大值题和 regshare 两卷。断电与盘满另验。

~~~bash
(
set -euo pipefail
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_TEST_LOCAL_VOLUME=1 KEAINIE_BASE_RT="$PWD/rt"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/snapshot.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work"
mkdir "$KEAINIE_HOME" "$work/bin"
for arch in aarch64 x86_64; do
    (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- \
        hive::tests::snapshot:: hive::tests::cost_of_reopening_a_tree --include-ignored --test-threads=1 --nocapture)
done
(cd base && cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
b=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
so=$(find "$b/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$so"
ln "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
for bits in x86_64 i686; do
    drive=$work/$bits/base/drive_c
    mkdir -p "$drive" "$work/$bits/base/dosdevices"
    "$bits-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -municode -static base/tests/ledger-shared-tree.c -ladvapi32 -o "$drive/ledger.exe"
    (
        cd "$drive"
        export KEAINIE_HOME="$work/$bits"
        for op in --write --reply --check; do
            timeout --foreground 45 "$work/bin/keainie-base" --ntdll-start "$ntdll" "$drive/ledger.exe" "$op" </dev/null
        done
        python3 - ../registry.ledger <<'PY'
import struct, sys
with open(sys.argv[1], 'rb') as f:
    _, end, _, marker = struct.unpack('<4Q', f.read(32))
    f.seek(16384)
    size, = struct.unpack('<I', f.read(4))
    print('独占树', marker, size, end)
    assert marker == 1 and 262147 < size <= end
PY
    )
    du -sk "$CARGO_TARGET_DIR"
    rm -rf "${work:?}/$bits"
done
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/ledger-shared-tree.md | sed '1d;$d' | bash
)
~~~
