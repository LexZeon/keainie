# 安装器写快捷方式的应用标识（B208）

微软《Application User Model IDs (AppUserModelIDs)》说明安装器可把应用标识写在快捷方式上。
《IPropertyStore》约定按 PROPERTYKEY 读写，VT_EMPTY 删值，GetAt 和 GetCount 列举。
《IPersistFile::Save》和《IPersistStream::Save》负责写出。原先 [安装题](installs.md) 写值、提交都答成功，取值却答 80004001。

## 读写范围

[0611](../../base/wine-patches/0611-shell32-link-properties.patch) 接 0018，改 Wine 的 shell32/shelllink.c。
按 [MS-SHLLINK] 2.5 找 PropertyStoreDataBlock，按 [MS-PROPSTORE] 分组和整数属性号，按 [MS-OLEPS] TypedPropertyValue、UnicodeString 读值。
[真机安装答卷](../../tools/milestones/install/nsis.windows-2025.txt)里能看到 a0000009 前面还有别的块，只能说明这种排列会出现。

- 属性跟着链接对象，SetValue 复制值，Commit 后用 Save 存盘。返回的字符串、GUID 由调用者用 PropVariantClear 释放。支持 VT_LPWSTR、VT_BOOL、VT_UI4、VT_I4 和 VT_CLSID。未实现的值类型读写答 E_NOTIMPL。
- 改一项时先备齐新内容再换，删到组空就连组头一起去掉。按名字存的组不列举，原始数据和不解码的其他值一起保留。写流前复制属性块，避免外部流重入时用到旧指针。
- 读新链接先清旧属性。逐层核对块、组、值和结束字，字符串另查字符数和末尾零。结构不全时沿用旧库容许链接目标继续读取的做法。防止异常长度耗尽内存，附加块扫描总量限 16 MiB，只读第一块属性；超限、坏块重存可能丢失属性。没有补其他类型的附加块，也没有生成 Windows 自动添的属性。
- 只测显式保存。对已载入的文件只 Commit 能否落盘、合成属性、属性规范化、坏数据精确答法及 Windows 互读待[真机核对](questions-for-windows.md#self-c-012b208)。

## 怎么测

2026-12-28，在本地已打前序补丁的 Wine 树单独回放 0611，patch -F0 -p1 后与编译文件逐字节相同。
用 make -j3 编两种 shell32.dll，去调试信息后换入 rt。运行时暂限宿主卷和字体目录在工作树里，HOME 指向临时家。
[linkprops.c](../../tools/nt-answers/linkprops.c) 由 [installs.sh](../../base/tests/installs.sh) 用两种 MinGW 禁警告编译。只开 COM 对象、临时文件和内存流，不打开链接指向的程序。

旧库的 installcom 两边都答下列第一行。新题最初只测文件和内存属性，用临时后缀，各报 8 错。改后两边都答第二行，定稿再用 .lnk 后缀。

~~~text
SetValue=00000000 Commit=00000000 GetValue=80004001 same=0 ShellLink=80004001
SetValue=00000000 Commit=00000000 GetValue=00000000 same=1 ShellLink=00000000
~~~

文件题写中文标识，改掉输入和读回的副本，再查原值。另一个对象重开，核对原来参数、替换标识、并存布尔值和删除结果。
内存流题用手列的 161 字节，跳过前一块后读 A.B，跨组增删，删完再写，核对末尾 69 字节。另把值改作 VT_BLOB，改动旁边一项后逐字节对照。
八处各换一个字节，另试短读和重载空链接。以下为底座输出节选，未取得 Windows 对这些变体的答卷。

~~~text
keys=1 id=1
keys=2 id=1
keys=1 id=0
sample loaded
tail=69 same=1
opaque checked
offset=124 load=00000000 get=00000000 type=0
offset=137 load=00000000 get=800300fb type=0
linkprops errors=0
~~~

`bash base/tests/installs.sh` 定稿退出 0。两种位数均答上述各行，另有首开和再开均读到 new。
两边各有 `M10 expected 208 行相同`、`M10 fixed 25 行相同`、`M10 conditions 20 行相同`，`M10 scopes 76 行相同` 各五次。
AppxFactory 缺编译头文件，仍是 skip。最初两种位数自建的临时家清理被自动审批拒绝，后续脚本自己的家已按退出清理。宿主还原后已重编。

## 沙盒外复测

在有 night-tools、配套 Wine 构建目录和 rt 的一次性验收副本根运行。dll.sh 从头重放补丁并更新 rt。用正常卷和字体复测，再验跨进程续装。
沙盒内报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，没有测跨进程、真实桌面和第三方安装器。

~~~bash
set -eu
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/links.XXXXXX")
trap 'rm -rf "$work"' EXIT
export KEAINIE_HOME="$work" TMPDIR="$work" KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_LANG=en-US
export KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_TRASH_TEST="$work/trash"
bash night-tools/dll.sh shell32
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
bash base/tests/installs.sh --links
bash base/tests/installs.sh --quick
bash base/tests/installs.sh --process
~~~
