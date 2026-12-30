# 复制注册表父键以后打开哪一边（B137⑤，2026-12-28）

## 依据和复现

微软 [DuplicateHandle](https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-duplicatehandle)
规定两份句柄指向同一对象。[dupkey.c 的 Windows Server 2025 答案](../../tools/nt-answers/dupkey/windows-2025.tsv)
表明关掉原件后，副本仍能读到新值，通知等到最后一份关闭才响。
[上一轮](registry-parent-view.md)据 [wowmark 的 64 位卷](../../tools/nt-answers/wowmark/windows-2025.tsv)
和 [32 位卷](../../tools/nt-answers/wowmark32/windows-2025.tsv)把视图记在每次打开上。
两道题分开测了复制和视图。两件事连起来的真机题见[问题单](questions-for-windows.md#self-d-026b137)。

复查 bb356fd5。64 位程序打开机器的 SOFTWARE\Classes 时，默认和选 32 位得到的父键路径相同。
再打开 CLSID 时两者应该分开。交给另一个进程的消息只记是否选了 64 位，把前两种都记成了否。
副本拿错路径，接着新建子键就可能写进另一边。

先在一个进程里做一次交接，再用两棵独立的树往返。两次都在第一处查错。第二次同组里原来的直接打开仍通过。
改前输出节选和真 Windows 对应行如下。

```text
test calls::keys::tests::copied_parent_keeps_the_selected_view ... FAILED
Mark/classes_low_none	0 \REGISTRY\MACHINE\SOFTWARE\Classes\CLSID
test result: FAILED. 7 passed; 1 failed; 0 ignored; 0 measured; 880 filtered out; finished in 0.01s
```

```text
Mark/classes_low_none	0 \REGISTRY\MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID
```

## 改动和边界

按 [ADR 0319](../adr/0319-32-bit-programs.md) 和微软
[Accessing an Alternate Registry View](https://learn.microsoft.com/windows/win32/winprog64/accessing-an-alternate-registry-view)，
取和放句柄共用的消息都带上 OpenKey 的两位视图标志。接收方先按原路径取本地的键，再把标志交给 OpenKey。
权限照旧另传，视图字段夹带其他位时拒收。两位都置位只测消息是否原样传递，不改打开时对标志组合的判定。

按 peer.rs 的约定，原来的一字节改成四字节，通信目录从 p-12 换到 p-13，清理上一版残留时对准 p-12。
两版不能互通，换版本前应先正常关掉旧版环境里的程序。没改注册表落盘格式、启动时的句柄继承或第 7 类记号。
交接途中改名、删除后再建同名键仍有风险，接收方只按路径找。未测混合位数、真实安装器或两个进程间的消息收发。

## 本轮检查

- 在同一进程用真实的打包、字节编解码和接收函数。先确认中途副本指向接收树，关闭源句柄，再交回原树。
  对机器根、机器 Classes 和用户 Classes 各用三种选择，按真机答案核对继续查找、显式切换和找不到的情形。
  在前两组另建 Child，从选中的一边能打开，从另一边找不到。原有通知测试也走字节编解码。
- 消息测试逐字节截短并混入权限位。两架构 base-nt 的 registry 和 duplicate 各 `46 passed; 0 failed`。
  base-host 的相关测试 x86_64 为 `10 passed; 0 failed`，aarch64 为 `6 passed; 0 failed`。
  后者用 alone.rs，没跑 peer.rs。底座格式和双架构全目标 clippy -D warnings 通过。
- dupview.c 两种位数均用 MinGW-w64 的 -Wall -Wextra -Werror 编过。按任务书，跨进程题留到沙盒外运行。
  没把原题 dupkey 的 5 行或 wowmark 的 303、270 行当作本轮实测。

## 沙盒外复验

在有 rt 和 night-tools、target-cx 有足够余量的工作树根运行。先核对 dupkey 两份得分都到 5。
新题每种位数应有九行 source 和九行 copy，脚本检查两边的状态和路径一致。把输出再和[真 Windows](questions-for-windows.md#self-d-026b137)
同位数的结果逐行比。只在本机一致还不能说明路径正确。小题脚本打印的细账目录看完另清。

```sh
(
set -e
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/dupview.XXXXXX")
export TMPDIR="$work" KEAINIE_HOME="$work"
bash night-tools/small.sh dupkey.c
base="$CARGO_TARGET_DIR/bin/keainie-base"
for arch in x86_64 i686; do
  exe="$work/dupview-$arch.exe"
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/dupview.c -o "$exe" -ladvapi32
  home=$(mktemp -d "$work/test.XXXXXX")
  (
    cd "$home"
    export KEAINIE_HOME="$home"
    result=0
    "$base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe" > "$work/$arch.txt" || result=$?
    "$base" --stop 1
    exit "$result"
  )
  echo "$arch"
  tr -d '\r' < "$work/$arch.txt" > "$work/lines"
  cat "$work/lines"
  awk '$1=="source" && $3=="00000000" && NF==4 {s[$2]=$4}
       $1=="copy" && $3=="00000000" && NF==4 {c[$2]=$4}
       END {for (k in s) if (s[k]==c[k]) n++; exit n!=9}' "$work/lines"
  rm -rf "${home:?}"
done
rm -rf "${work:?}"
)
```
