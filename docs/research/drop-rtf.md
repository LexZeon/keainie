# 跨系统拖放富文本（B162，2026-12-28）

> 下文为原分支 3f792b0d 的记录。第 3 批复核另列现树的取舍和实测。

[Apple NSPasteboard](https://developer.apple.com/documentation/appkit/nspasteboard) 的 `NSPasteboardTypeRTF` 对应 `public.rtf`。
微软 Rich Edit 的 CF_RTF 用 [RegisterClipboardFormatW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerclipboardformatw) 登记 `Rich Text Format`。
[原剪贴板实测](macfeel.md)已经对过一段 17 字节的正文，[拖放](drop.md)只接了纯文字和网页。
这次沿用 [ADR 0327](../adr/0327-file-drop.md) 的目标选择和线程约定。跨系统怎么排列、给访达什么文件名是底座的选择。

## 两个方向

- [从 Mac 拖入](../../base/crates/host/src/cocoa/incoming.rs)只读这次拖放板。访达的已有文件仍只交文件。RTF 可单独交给 OLE，按原字节写进 [format_entry](../../base/crates/host/src/calls/file_drop/content.rs)，长度不含对齐填充。同时给了纯文字、HTML、图片和网址时也保留。文件承诺兑现后保留附带的 RTF。单独的 RTF 不建盘、不造临时文件，只收 WM_DROPFILES 的窗口拿不到。
- [从 Windows 拖出](../../base/wine-patches/0576-ole32-drag-rtf.patch)在 0078 的源线程上用 [IDataObject::GetData](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-idataobject-getdata) 取 TYMED_HGLOBAL。真实文件和虚拟文件仍优先。没有文件时，[宿主](../../base/crates/host/src/calls/file_drop/outgoing.rs)和复制共用注册名和转换。[Mac 端](../../base/crates/host/src/cocoa/drag.m)给出的图文按 PNG、TIFF、RTF、纯文字、HTML 排序，访达取第一种作文件。只带富文本或另带纯文字时得到 `Text.rtf`。原来含纯文字时会给 `Text.txt`。
- 微软《Rich Text Format Specification 1.9.1》中的组、控制符和 `\binN`，以及 [GlobalSize](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-globalsize)。分配大小可以超过正文长度，内嵌图片也可能含零。[转换](../../base/crates/nt/src/clipboard/convert.rs)从 `{\rtf1` 开始计组，跳过转义和指定长度的二进制，到最外层右括号即止。复制和拖出都用它，不把分配尾部交给 Mac。缺尾、长度溢出或二进制以外遇到零时放弃这一种，其他格式仍可用。

只识别边界，不排版，不校验嵌入对象。没有实现 RTFD 附件、只给流的 RTF，或从单独一份 RTF 另造纯文字。非标准开头、未转义的双字节文字包含括号或反斜杠时可能误判，真实编辑器留给桌面验证。

## 测过的范围

ARM 改前，单独拖入报 `Error: "不收单独的 RTF"`，拖出报 `assertion failed: calls.drag_format(&mut offer, id, &data)`。含四字节二进制的例子在第一个零处截断，只剩 17 字节。改后两架构各得以下结果。

```text
test calls::clipboard::matrix::rtf_drag_and_copy_keep_binary ... ok
test calls::file_drop::content::tests::rtf_drag_in ... ok
test calls::file_drop::outgoing::tests::rtf_drag_out ... ok
test result: ok. 42 passed; 0 failed; 1 ignored
test result: ok. 44 passed; 0 failed; 2 ignored
```

前一行汇总是 NT，后一行是宿主。含逐字节截短、64 KiB 二进制、4096 层嵌套、混合格式、登记失败、重复交付和文件承诺。忽略项为手量耗时。另有一次宿主 ARM 运行含 `other_programs_hear_what_is_said`，得 `44 passed; 1 failed; 2 ignored`。在 `pasteboard.rs:665:32` 向 notifyd 登记失败，报「notifyd 一直在」。此项停下，两架构的隔离回归均排除它。根和底座格式、底座双架构全目标和 named-board 特性 Clippy 禁警告通过。

[Foundation 小测](../../base/tests/drag-formats.m)给文件承诺用替身，两架构各 `32/32`，检查五种图文任意组合的顺序、承诺名和字节。没有打开窗口或系统剪贴板。
在本目录已带 0078 的 wine/src 副本上以 `patch -F0` 贴 0576。按 wine/build 的 `make -j3 -n -W` 给出的命令，改用副本和独立输出目录，编译并链接完整的 PE32 和 PE32+ 两份 ole32.dll。未换进 rt，未跑全补丁重建。

[源端小测](../../base/tests/drag-offer.c)把贴好补丁的三个函数编进测试程序，用 [macfeel.c](../../base/tests/macfeel.c) 的 IDataObject，宿主请求用替身。两个位数分别在无窗口底座输出下列两行。测试入库后又编了一遍，预处理结果和运行版逐字节一致。

```text
1:1 2:4 3:8 FileGroupDescriptorW
4:16 5:2 6:3 OK
```

每组为模式号和格式合计，纯文字 1、富文本 2、位图 4、文件 8、承诺 16。验证源端取数和 RTF 内容，未在真实会话中加载新 DLL。沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，跨进程未验。

## 复跑

从仓库根执行。无参数跑隔离单测和 Foundation，`source` 另测两个位数的取数，需带 0078 的本地 wine/src 和 rt。沙盒外的 `outside` 另查 notifyd，`desktop` 会开窗口，仅供人在专用测试机手动验收。桌面测试要事先给 rt 配上 0576 和新宿主。夜间构建机可在单独的测试树运行 `bash night-tools/dll.sh ole32` 更新 rt。

```bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_BASE_STAGE
mkdir -p "$CARGO_TARGET_DIR"
w=$(mktemp -d "$CARGO_TARGET_DIR/rtf.XXXXXX")
trap 'rm -rf "${w:?}"' EXIT
export TMPDIR="$w" KEAINIE_HOME="$w/home" KEAINIE_BASE_PASTEBOARD="rtf-${w##*/}"
mkdir "$KEAINIE_HOME"
mode=${1:-local}
if [[ $mode == local || $mode == outside ]]; then
    for a in arm64 x86_64; do
        clang -arch "$a" -Wall -Werror -fobjc-arc -fblocks -framework Foundation base/tests/drag-formats.m -o "$w/check"
        "$w/check"
    done
    extra=(--test-threads=1)
    if [[ $mode == local ]]; then extra+=(--skip other_programs_hear_what_is_said); fi
    for a in aarch64 x86_64; do
        args=(--manifest-path base/Cargo.toml --offline --locked -j 3 --target "$a-apple-darwin" --lib)
        cargo test "${args[@]}" -p base-nt -- clipboard:: dib:: --test-threads=1
        cargo test "${args[@]}" -p base-host -- calls::clipboard:: calls::file_drop:: cocoa::pasteboard:: "${extra[@]}"
    done
    exit
fi
if [[ $mode == source ]]; then
    mkdir -p "$w/dlls/ole32"
    cp wine/src/dlls/ole32/ole2.c "$w/dlls/ole32/"
    src="$w/dlls/ole32/ole2.c"
    if ! grep -q 'host_drag_offer.*L"Rich Text Format"' "$src"; then
        patch -d "$w" -p1 -f -F0 < base/wine-patches/0576-ole32-drag-rtf.patch
    fi
    sed -n '/^static BOOL host_drag_offer(/,/^static BOOL host_drag( /p; /^static BOOL host_drag( /,/^}/ { /^static BOOL host_drag( /!p; }' "$src" > "$w/drag.inc"
    probe=base/tests/drag-offer.c
elif [[ $mode == desktop ]]; then
    probe=base/tests/macfeel.c
else
    exit 2
fi
cargo build --manifest-path base/Cargo.toml --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
bin="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | head -1)
test -n "$out"
mkdir "$w/bin"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$w/bin/"
ntdll="$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll"
for a in x86_64 i686; do
    export KEAINIE_BASE_HOME="$w/$a"
    c="$KEAINIE_BASE_HOME/drive_c"
    mkdir -p "$c" "$KEAINIE_BASE_HOME/dosdevices"
    "$a-w64-mingw32-gcc" -I"$w" -Wall -Werror -O1 -static "$probe" -o "$c/test.exe" -lole32 -lshell32 -luuid -lgdi32 -ladvapi32
    if [[ $mode == desktop ]]; then
        unset KEAINIE_BASE_HEADLESS
    fi
    (cd "$c" && "$w/bin/keainie-base" --ntdll-start "$ntdll" "$c/test.exe")
done
```

桌面测试在两个窗口依次试。用 Mac 编辑器拖一段加粗中文进测试窗口，检查 `Drop Rich Text Format bytes=`。按 5 从窗口拖到富文本编辑器，应得到加粗的「字」和普通的「 plain」。按 6 另拖到纯文字编辑器，检查「字 plain」。分别拖到两个空测试目录，检查 `Text.rtf` 可打开且保留加粗。文件有重名时单独测试，确认旧稿未被覆盖。取消拖动时检查没有交付。未实际执行上述桌面步骤。
