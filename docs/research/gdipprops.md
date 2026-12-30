# GDI+ 读写照片属性（B239）

据微软 [Image::SetPropertyItem](https://learn.microsoft.com/windows/win32/api/gdiplusheaders/nf-gdiplusheaders-image-setpropertyitem)、[RemovePropertyItem](https://learn.microsoft.com/windows/win32/api/gdiplusheaders/nf-gdiplusheaders-image-removepropertyitem)、GetAllPropertyItems、Clone、SelectActiveFrame 和 PropertyItem，属性用编号、类型、字节数和值表示，能按编号改、删，也能整表取出。
按 [WIC 原生元数据查询表](https://learn.microsoft.com/windows/win32/wic/-wic-native-image-format-metadata-queries)、TIFF 6.0 和 CIPA Exif，JPEG 的主目录在 APP1 内，TIFF 的主目录在每一页上，拍摄和数字化时间在 Exif 子目录。

导出桩表（用 `tools/wine-checks/stubs.py` 生成）里 GdipSetPropertyItem 和 GdipRemovePropertyItem 都是部分实现。用 [gdipprops.c](../../tools/nt-answers/gdipprops.c) 在内存里造带作者、方向 6 和拍摄时间的 4×4 图。WIC 按路径能读到三项，旧版 GDI+ 却把 JPEG 的目录对象当成一项，报出 `input rc=0 count=1 n=1 bytes=0`。TIFF 列出了作者和方向，子目录里的时间没列。十次设置都报成功，重新编码后 WIC 十项全查不到。

## 0745 的范围

- 读图时从 WIC 的元数据块找主目录，另读一层 Exif。只把能转成 PropertyItem 的值放进连续表。表头和数据总长按 UINT 检查。改写先建新表再替换，清空后不会从旧读器再读回来。一次整表查询在同一把锁内核容量、拷贝和重定位。
- Image::Clone 复制独立的表。换 TIFF 页时在锁外读流，换入新图和对应属性后在锁外释放旧图。保存也先取副本，解锁后交给 [0573 的帧写入器](wicleft.md)，在写像素前检查每项结果。
- 只给 JPEG、TIFF 来源和内存里的图写入这十项，目标也要是这两种之一，可以互转。方向 274 用 SHORT，值为 1～8。描述、厂商、型号、软件、修改时间、作者、版权（270、271、272、305、306、315、33432）及两种 Exif 时间（36867、36868）用单个以零结尾的 ASCII 串。时间含末尾零共 20 字节。
- **不保证完整保留原文件的元数据。** 其余标签即使能读也没接写回。没有做 GPS、XMP、双串版权、旋转或局部裁图后保留属性、切走再切回仍保留未保存编辑。存文件时跳过这些标签。设置本身照 SetPropertyItem 的文档，新建的图、旋转过的图、GIF、PNG 和没列出的标签都收（2026-12-29 验收时改，以前答 NotImplemented 或 InvalidParameter，缩图、转正时逐项抄属性的程序会抛异常），异常状态等[真机题](questions-for-windows.md#self-b-037b239)。单项超过 16 MiB 或个数写坏、目录读不出来时，图照样打开，只是没有属性。[gdiprough.c](../../tools/nt-answers/gdiprough.c) 有这几题。没有把本机的限额、枚举顺序和错误码当成真机答案。

## 实测

旧版和回放版各用 make -j3 编 gdiplus，两种位数换进 rt。只对涉及 image.c 的 0159、0599、0742～0745 逆序撤回、顺序重打，patch -F 0 前后逐字一致。没在这里重打无关 DLL。底座只跑同进程，沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。

| --check，两种位数结果相同 | 改前 | 改后 |
|---|---:|---:|
| JPEG 失败项 | 139 | 0 |
| TIFF 失败项 | 179 | 0 |
| TIFF 换页失败项 | 13 | 0 |
| 两种格式超限和重试合计失败项 | 4 | 0 |
| 检查总数、失败数 | checks=619 failed=335 | checks=950 failed=0 |

旧版报出的空间连属性头也放不下时跳过整表读取，删项失败也会提前结束该组，所以分母不同。改后先覆盖三项、再添七项，改掉调用方缓冲，核单项、列表、整表及末端哨兵。分别同格式保存和互转，用 WIC 按路径读流，再用 GDI+ 打开。隔项删除、删完、释放原图后保存副本也这样核。64 位 JPEG 编辑后 10 项 349 字节，32 位 269 字节。TIFF 清完十项仍有九项图像结构资料。

另用两串各 31000 字节超过 0573 合计 60000 字节的限制。旧版两种格式均报 save=0，改后两边 save=3，删减后用新流重存成功。--check --nested 在 TIFF 换页的流读取期间再问作者，两种位数各报以下结果。

~~~text
nested=26 bad=0 refs=1
pages failed=0
limit jpeg=1 save=3
retry failed=0
limit jpeg=0 save=3
retry failed=0
checks=951 failed=0
~~~

gdiplock 19602 组、gdipturn 4680 组、gdipenum、gdiprecord 和 wicjpeg 43 项均零失败。wicleft 报 jpeg、tiff 各 frames=1 metadata=ok。wmpfail 的 GDI+ 单页 6111 点、三页 TIFF 18144 点均 bad=0，JPEG 和 TIFF 的故障写入未报成功。gdipalpha 两份各 23，wic 349、350，wic2 两份各 303，均达原底。底座两架构 dib_rows 各 9 过，跳过一项计时。

## 沙盒外复跑

在有空间的干净夜跑树根执行，重打全套补丁。真机另按问题单跑。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/props.XXXXXXXX")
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
    run_case() {
        (cd "$work" && timeout --foreground 45 ./keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$1.exe" "${@:2}")
    }
    for a in x86_64 i686; do
        echo "$a"
        for t in gdipprops gdiplock gdipturn gdipenum gdiprecord wicjpeg; do
            "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$t.c" -lgdiplus -lgdi32 -lole32 -luuid -lwindowscodecs -loleaut32 -o "$work/$a-$t.exe"
            run_case "$a-$t" --check
        done
        run_case "$a-gdipprops" --check --nested
        run_case "$a-gdipprops" > "$work/full-$a.txt"
        run_case "$a-gdipturn" --stream
        for t in wicleft wmpfail; do
            "$a-w64-mingw32-gcc" -O1 -Wall -static "tools/nt-answers/$t.c" -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o "$work/$a-$t.exe"
        done
        run_case "$a-wicleft"
        run_case "$a-wmpfail" --plus
        run_case "$a-wmpfail" --jpeg --retry
        run_case "$a-wmpfail" --tiff --retry --reenter
        du -sk "$CARGO_TARGET_DIR"
    done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c wic2.c
)
~~~
