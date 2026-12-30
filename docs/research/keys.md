# 键盘的边角（B185）

2026-12-28。依据 [layouts.c 的 Windows 2025 卷](../../tools/nt-answers/layouts/windows-2025.tsv.gz)、[窗口题](../../tools/nt-answers/window/windows-2025.tsv)、微软《Keyboard Input Overview》《WM_CHAR》《ToUnicodeEx》和 [ADR 0338](../adr/0338-mac-keyboard-layouts.md)。在底座无头模式跑 64、32 位 PE，全程用替身，没切换或修改 Mac 输入源。

## 六种布局和死键

[上轮](input-print.md)测 Mac 实际键面。这次把真机题的无修饰、Shift、Caps Lock、AltGr 和重音组合整理成[后备键面](../../base/crates/nt/src/layout/standard.rs)。仍用 Table::build 排键、换扫描码、建反查，没在运行时读答案。无头模式装入这六个标准号时优先用替身，桌面有实际表时仍照 Mac。下面是同一份答卷上的回归，不能据此推断实物键盘吻合度。

第一次两种位数都是 `合计 13808/13829，差 21 行，额外 1 行`。西语 º 和 ª 不随大写锁翻档，影响一行键和十八行死键。另两行是反查。西语 Ctrl 加两个键都能给 1C，反查选 E2。西语 00、1F 和俄语 1D 有反查，照返回的虚拟键再翻却不出字。按 scan/00 单独处理，保留 key/40、5f、5d 的答案。

最后两套 PE 各输出 13830 行，去掉回车后 cmp 相同。32 位仍借用同一份 64 位答案。用 layout_diff.py 按题名比，原卷没有西语 load 行，没删掉底座多答的行。

```text
00000409 513/513 {}
00000407 3585/3585 {}
0000040c 3585/3585 {}
0000040a 5120/5120 {}
00000419 513/513 {}
00000411 513/513 {}
合计 13829/13829，差 0 行，额外 1 行 {}
0000040a/load	无	有
preview 172032 different 0
```

每张表问 MapVirtualKeyExW 的 0～4、无效的 5、E0/E1，GetKeyNameTextW 的扩展与不分左右四档，ToUnicodeEx 的 16 档，VkKeyScanExW 的 65536 个单元。每行 dead 拆 16 对，比较标志 4 的预览与随后的实按。例子是德语重音接 E，`00000407/dead/dd.0/45` 首两格为 `1:00e9/1:00e9,1:00c9/1:00c9`。另测在非当前布局留一个重音、用当前布局出字、再预览及完成合成。六个布局重复装入后 GetKeyboardLayoutList 有六项，装入不激活。

## 小键盘、长按和 WM_UNICHAR

- key/60～69、dead/dd.0/65 中，Shift 或 Alt 配小键盘数字不出字。原先只有 ToUnicodeEx 挡住，队列翻译仍出 5。新增测试改前 `left: [53]`、`right: []`，现共用 type_key 判断，美式后备也改。w_keyboard.h 的 numpad5 和 numlock_numpad5 对已给定的 VK_NUMPAD5 都答 0035。没有据此猜实物键在 NumLock 关闭时送哪个虚拟键。
- key/1c 的 E0 1C 是 VK_RETURN。只给扫描码时原来反查不到，单测改前 `left: 0`、`right: 13`，已补。按 Window/input_repeat、input_ctrl_alt_a 和 WM_CHAR，队列模拟左 Ctrl、右 Alt、两次 E、逐个松开。核对欧元字符的 lParam 依次为 20120001、60120001，左右状态最后都松开。
- [ansimap.c](../../tools/nt-answers/ansimap.c) 全题分别对上 264/369、260/369，均到原下限。两种位数的 Char/AW_UNICHAR、Char/WA_UNICHAR 都对。另编 [keyedges.c](../../tools/nt-answers/keyedges.c)，无参数 286 行，--isolated 571 行，同种跑法两种位数各自 cmp 相同。下面只是底座的值。默认过程和标准 EDIT 要分开核对，没拿 EDIT 的答案改默认过程。

```text
Char/WA_UNICHAR	 UNICHAR(61) UNICHAR(e9) UNICHAR(2022) UNICHAR(4e2d) UNICHAR(50061) UNICHAR(700e9)
msg/0109 01f600 401e0003
return/W/1f600 0
list/load count=2 current=04090409
list/load/1 1 deadbeef 04090409 a5a5a5a5
```

## 复跑

在带 night-tools 和 rt 的工作目录根上运行。下面用 bash，先用小题脚本构建并摆好宿主，整卷直接在各自的新家跑。只在无头底座或可丢弃的 Windows 桌面跑隔离题。

```bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_STAGE
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export CARGO_TARGET_DIR="$PWD/target-cx" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
export KEAINIE_BASE_LANG=en-US KEAINIE_BASE_RT="$PWD/rt"
mkdir -p target-cx
export KEAINIE_HOME="$(mktemp -d "$PWD/target-cx/keys-main.XXXXXX")"
bash night-tools/small.sh layouts.c
b="$PWD/target-cx/bin/keainie-base"
dll="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
for a in x86_64 i686; do
  out="$PWD/target-cx/keys-$a"
  "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/layouts.c -luser32 -o "$out.exe"
  home=$(mktemp -d "$PWD/target-cx/keys.XXXXXX")
  (cd "$home" && export KEAINIE_HOME="$home" TMPDIR="$home" && "$b" --ntdll-start "$dll" "$out.exe" --isolated > "$out.raw" && "$b" --stop 1)
  rm -rf "${home:?}"
  tr -d '\r' < "$out.raw" > "$out.tsv"
  python3 tools/nt-answers/layout_diff.py --summary tools/nt-answers/layouts/windows-2025.tsv.gz "$out.tsv"
done
cmp target-cx/keys-x86_64.tsv target-cx/keys-i686.tsv
rmdir "$KEAINIE_HOME"
```

两种位数无参数 layouts.c 均为 `513 513`。沙盒中底座另报 `底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)`，未验证跨进程。日语 0411 卷是美式字母区。丹麦、芬兰、挪威、瑞典只用人造键帽核对布局号、56 键和 AltGr 传递。JIS 106/109 键、北欧实物、长按合并、NumLock 换档、短缓冲区、布局列表顺序及默认过程见[补问和真机命令](questions-for-windows.md#keysb185)。

## 普通按键开销

沿用 [layout_cost](../../base/crates/nt/examples/layout_cost.rs)，原生 release，200 万次一轮，九轮一组。只量 A 从队列跟上键状态到取出字符。先后各跑四组，改前中位 12.0985 ns，改后 12.2295 ns。最后用保留的改前程序和最终版，按旧、新、新、旧的次序跑四遍。

```text
改前 72 轮中位 11.9625 ns，各组 11.945 11.979 11.945 11.947 11.967 11.951 11.957 12.143
改后 72 轮中位 12.1125 ns，各组 12.026 12.104 12.229 12.100 12.004 12.060 12.256 12.609
```

本轮多 0.150 ns，约 1.25%。没有量真实键盘到窗口显示的延迟。复跑时在 base 目录沿用前面的构建变量和新的空家，运行 `cargo run -j 3 --release -p base-nt --example layout_cost`。
