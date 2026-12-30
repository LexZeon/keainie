# GDI+ 录制图元文件（B236）

导出桩表（用 `tools/wine-checks/stubs.py` 生成）中 GdipRecordMetafileFileNameI 一直答 NotImplemented。录制题还复现了三件事。自动取框时返回的图有内容，保存成文件再读却是空白。说明文字后的数据也进了图元文件。流少写一字节，甚至没有写入，仍答成功。
[枚举题](gdipenum.md)只录到内存，没问这条路径。

## 依据和改动

- 微软 [Metafile](https://learn.microsoft.com/windows/win32/api/gdiplusheaders/nl-gdiplusheaders-metafile) 的录制构造函数接受整数或浮点矩形、框的单位、可选说明。[0742](../../base/wine-patches/0742-gdiplus-record.patch) 把整数矩形交给原有的浮点入口，空指针原样传下去。
- [CreateEnhMetaFileW](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-createenhmetafilew) 的说明有应用名、标题两段，最后再加一个零。GDI+ 只给一条字符串。现在只读到第一个零，应用名留空，标题用这条说明。真机题保留长度，尚未比过两段的布局。
- [ENHMETAHEADER](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-enhmetaheader) 的 rclFrame 以 0.01 毫米计。原先 CloseEnhMetaFile 已把 GDI 的框写到文件，GDI+ 随后才根据自己的图形扩框。现在先录内存，创建时用 GDI+ 现有的文件流打开目标，结束时把最终的记录交给文件或调用方的流。沿用原来的框计算和单位换算。
- 据 [GetEnhMetaFileBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getenhmetafilebits)、[ISequentialStream::Write](https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-isequentialstream-write)，两次都核对实际长度。改框的缓冲区直接拿来写。GdiComment 若失败就记住，不能交付缺记录的文件。出错不回滚已写入的内容。打开已有目标仍会截短原文件。
- 据 [MS-EMF]、[MS-EMFPLUS] 的头尾记录，文件即使没取画布也要封尾，不能换了文件流后留下空文件。调用方提供的流仍按原来的方法释放。写出前摘下流引用，画布标为忙，外部回调后不再读图元文件。即使写失败，退出时仍清理画布。

## 同题前后对照

[gdiprecord.c](../../tools/nt-answers/gdiprecord.c) 的主卷有普通 EMF、EMF+ Only、Dual 三种格式，整数和浮点两组，每组按自动取框和六种显式单位录到三种目标，共 126 项。另有 18 次写故障和 6 次不取画布即释放流的检查。主卷的普通 EMF 用 PatBlt，Rectangle 另问。
两种位数各自用相同的题跑改前和改后。每轮 32、64 位输出用 cmp 核过，主卷输出末行如下。

~~~text
cases=150 unsupported=21 mismatched=2 extra=15 false_ok=12 points=13824 failures=50
cases=150 unsupported=0 mismatched=0 extra=0 false_ok=0 points=18432 failures=0
~~~

| 检查 | 旧 | 新 |
| --- | --- | --- |
| 整数矩形文件入口 | 21 次答 6 | 21 次成功 |
| 自动框文件与返回的图不同 | 2 张 | 0 张 |
| 说明后面的 outside 被带进去 | 15 次 | 0 次 |
| 少一字节或只写零字节，结束仍答成功 | 12 次 | 0 次 |
| 流直接报 STG_E_MEDIUMFULL | 6 次都报错 | 6 次都报错 |
| --edges 独占文件、非法单位、无画布封尾 | 6 组中 5 组失败 | 6 组通过 |
| --reenter 写流时再关同一画布 | 未跑 | 24 次内层均答 4，外层无误 |

对照内存录制得到的框，再逐字节比较目标内容和同次返回的 HENHMETAFILE。重载 EMF+ 两种格式的自动框和像素框，逐点核 32×24 的双色图，24 张共 18432 点。
旧版 Only 的自动框文件长度也对，回读时 768 点全错。以下是同一项改前和改后。pixels 是错误点数。

~~~text
dst=1 i=0 type=4 unit=0 mode=0 status=0/0/0 bounds=0,0,-1,-1 frame=0,0,847,635 desc=0 extra=0 bytes=320/320 same=0 pixels=768 writes=0 counts=0 nested=0 refs=1 bad=1
dst=1 i=0 type=4 unit=0 mode=0 status=0/0/0 bounds=0,0,-1,-1 frame=0,0,847,635 desc=0 extra=0 bytes=320/320 same=1 pixels=0 writes=0 counts=0 nested=0 refs=1 bad=0
~~~

--edges 中无画布的 Only 和 Dual 文件从 172 字节缺 EMF+ 尾记录到 200 字节两层头尾齐全。普通 EMF 为 128 字节。
--bounds 单测 GetDC 后用 Rectangle 画普通 EMF，改前改后均为 6 项失败，整数文件入口从不支持到与其他入口同样得到空边界。GDI 记录 Rectangle 时没有像 PatBlt 那样更新范围。
画笔宽度与右下角的精确取法[另问真机](questions-for-windows.md#self-b-034b236)，本轮未改。上述数字是底座自验，未核 Windows 的错误码、描述字段排列、空图和舍入。未测实际磁盘写满、并发关闭或大文件。

## 复跑

本树只用已有的 Wine 源码。四文件涉及的补丁 0159、0581、0597、0599、0644 用 patch -F 0 逆序撤再顺序重打，同旧版逐字节一致。加 0742 后同新版一致。
分别用 make -j3 重编两种位数，替换 rt 里的 gdiplus.dll。旧卷 gdipenum 各 failed=0，gdipalpha 各 23/29，wic.c 各 349、350 行。底座双架构各 9 个 GDI 对象表和 EMF 相关单测通过。
沙盒拒绝跨进程放句柄，只验同进程。以下在有空间的干净夜跑树根运行，重打全套补丁。--bounds 的 failures 单独看，不计入主卷。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/record.XXXXXXXX")
    trap 'rm -rf "${work:?}"' EXIT
    export TMPDIR="$work" KEAINIE_HOME="$work/home"
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "$work/"
    for f in ntdll.so win32u.so winemac.so fixture.so webview.so; do
        cp "$(find "$b/build/base-host" -name "$f" -exec ls -t {} + | head -1)" "$work/"
    done
    for a in x86_64 i686; do
        for t in gdiprecord gdipenum; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -o "$work/$a-$t.exe"
            opts=(--check)
            if [ "$t" = gdiprecord ]; then opts+=(--edges --reenter --bounds); fi
            for opt in "${opts[@]}"; do
                (cd "$work" && timeout --foreground 45 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a-$t.exe" "$opt") > "$work/$a-$t$opt.txt"
                tail -1 "$work/$a-$t$opt.txt"
                if [ "$a" = i686 ]; then cmp "$work/x86_64-$t$opt.txt" "$work/$a-$t$opt.txt"; fi
            done
        done
    done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c
)
~~~
