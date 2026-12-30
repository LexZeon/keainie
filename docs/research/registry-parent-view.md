# 从共用的父键继续打开 32 位注册表（B137⑤，2026-12-28）

## 依据

微软 [Accessing an Alternate Registry View](https://learn.microsoft.com/windows/win32/winprog64/accessing-an-alternate-registry-view)
建议以后每次打开子键都带相同的视图标志。程序省掉第二次的标志会怎样，按 [wowmark.c](../../tools/nt-answers/wowmark.c)
在 Windows Server 2025 的 [64 位](../../tools/nt-answers/wowmark/windows-2025.tsv)和
[32 位](../../tools/nt-answers/wowmark32/windows-2025.tsv)答案核对。[ADR 0319](../adr/0319-32-bit-programs.md) 的两种视图仍用同一棵树。

64 位程序带 KEY_WOW64_32KEY 打开机器根、机器或用户的 Classes，父键的路径和不带标志的一样。
底座以前只记得有没有选 64 位，拿到同一条路径就分不出另外两种打开。再往下找 CLSID 或 SOFTWARE 下的子键，
就可能读到 64 位那份，还会把原本要给 32 位程序的配置写到那里。

现在 OpenKey 单独记下这次打开选的视图。相对查找时，调用者没选视图且父键明确选了 32 位，沿用已有的 32 位路径规则。
子键显式选了 64 位仍能切回。没改句柄权限、值里的字符串、注册表文件、对外第 7 类的记号或跨进程协议。

## 先复现，再逐行核对

x86_64 的 base-host 基线编过。aarch64 新测试改前为 `0 passed; 1 failed`，第一处错在
`Mark/classes_low_none 0 \REGISTRY\MACHINE\SOFTWARE\Classes\CLSID`。测试同时保留默认、32 位、64 位三次打开，
轮流指定和省略下次打开时的视图。新建后从选定的一边重新打开，核对是不是同一把键，再查另一边没有多出来的键。
两架构 base-nt 的 registry:: 各 44 项、base-host 的 calls::keys::tests 各 3 项都通过。底座格式及两架构全目标 clippy -D warnings 通过。

按每份真机答案逐行比较，重复行按出现次数计。六份中原来对的丢了 0 行。除 64 位 wowmark 外，其余五份改前改后用 cmp 比完全相同。

| 题 | 64 位改前 → 改后 / 真机行数 | 32 位改前 → 改后 / 真机行数 |
|---|---|---|
| wowmark | 298 → 303 / 362 | 270 → 270 / 362 |
| wowreg | 226 → 226 / 232 | 300 → 300 / 304 |
| reglink | 46 → 46 / 46 | 46 → 46 / 46 |

下列五行是 64 位新对上的答案。用户的 32 位视图里没有这把 CLSID，答 2 以后原先多做的一次新建也消失了。
只把 small.txt 的 64 位 wowmark 下限提到 303。

```text
Mark/classes_low_none	0 \REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID
Mark/made_classes_low_next	0 how=1 \REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID\KeainieProbe
Mark/own_classes_low_none	2
Mark/root_low_none	0 \REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Microsoft
Mark/made_root_low_next	0 how=1 \REGISTRY\MACHINE\SOFTWARE\Wow6432Node\Microsoft\KeainieProbe
```

## 还差的

- [真机题和命令](questions-for-windows.md#self-d-024b137b200)里的 wowbelow 在底座上两种位数都跑了。机器根选 32 位，一次直达 SOFTWARE\Classes\CLSID 都在 WOW6432Node 下。
  如果先开共用的 Classes 再开 CLSID，两次都不写标志，64 位走 64 位，32 位走 32 位。这一步和第 7 类各个记号都等真机。没有据此多传一层标志。
- 沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测了同进程。跨进程传键仍只记是否选 64 位，没验真实安装器。
- 筛候选时重跑 fclasses，64 位 452、32 位 455。第 28 类原卷只有长度。另放的 compressioninfo 题两种位数都编过、跑过，底座均答
  `size=1000 alloc=4096 status=c0000002 bytes=0 win=1`。等 Windows 核对压缩大小和移位数，未改文件实现。

## 沙盒外复测

本轮自动审批拒绝清理，原话 `Rejected("approval request failed")`，没有说明原因，没重试。测试家已停，留在原处，target-cx 共 1801 MiB。
仅在本轮 d 工作树根清理这些残留。

```bash
rm -rf target-cx/d024-home target-cx/d024-tmp target-cx/d024-trash target-cx/small.7ETu3N target-cx/small.BgjkhR target-cx/small.JV2Yob target-cx/small.gOVlsH target-cx/small.Htnbyl target-cx/small.Izq9IC target-cx/small.RTWjGj
```

有 rt 和 night-tools 的仓库根运行。每份原卷核对两种位数得分与下限。看完清掉脚本逐次打印的 small 目录。
dupkey 只在允许跨进程的地方跑，核对原有复制行为，不能证明 32 位选择也传过去了。

```sh
(
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/view024.XXXXXX")
export KEAINIE_HOME="$work" TMPDIR="$work"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
for arch in aarch64 x86_64; do
  (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib registry:: -- --test-threads=1)
  (cd base && cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib calls::keys::tests -- --test-threads=1)
done
for q in wowmark.c wowreg.c reglink.c dupkey.c; do bash night-tools/small.sh "$q"; done
rm -rf "${work:?}"
)
```
