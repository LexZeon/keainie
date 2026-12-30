# GDI+ 枚举图元文件（B232）

导出桩表（用 `tools/wine-checks/stubs.py` 生成）里 gdiplus 的第 195、196、199、200、202 号都没有实现。用三点显示图元文件、只在指定位置显示其中一块的调用会落到这些桩。
另外，原有的浮点三点入口会答成功，却把用英寸给的选区按像素读，放大了左上角一小块。

## 依据和改动

微软 [Graphics Functions](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-graphics-flat) 列出平面接口的签名。
[三点入口](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-enumeratemetafile%28constmetafile_constpoint_int_constrect__unit_enumeratemetafileproc_void_constimageattributes%29)
用三个点定义目标平行四边形，[单点入口](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-enumeratemetafile%28constmetafile_constpoint__constrect__unit_enumeratemetafileproc_void_constimageattributes%29)
指定左上角。两者都按记录回调，是否调用 PlayRecord 由程序决定。
[Unit](https://learn.microsoft.com/windows/win32/api/gdiplusenums/ne-gdiplusenums-unit) 给出像素、磅、英寸、文档单位和毫米的含义。

[0597](../../base/wine-patches/0597-gdiplus-enumerate.patch) 补 DestPoints、DestPointsI、SrcRectDestPoint、SrcRectDestPointI 和 SrcRectDestPointsI。
整数三点先核点数再读，整图用原有边界。单点沿用整图入口的大小规则，宽高取选区的像素数。十二个入口共用原来的浮点三点回放，回调及上下文原样传下去。
回放矩阵用源像素，所以先按图元文件的横、纵分辨率分别换算起点和宽高。DrawImagePointsRect 早已做过这一步，交给枚举时标明是像素。
不另加锁。沿用原来的容器保存和恢复画布。缺少必要的回调、整数矩形或点数不够，按已有的参数错误出口返回。

## 两种位数离屏实测

[gdipenum.c](../../tools/nt-answers/gdipenum.c) 录一幅 32×24 的 EMF+，外红、中绿、内蓝。取 (4,3) 开始的 16×12，放大两倍。
旧库只跑原有入口，没调用五个桩。改前后 64、32 位各自的输出都用 cmp 核过。以下为旧题输出和加入逐点检查之后的输出节选。
颜色计数依次为透明、红、绿、蓝、其他。calls 为回调总数、EMF+ 记录数和按次序累积的类型、标志及长度摘要。

~~~text
inch s=0 play=0 calls=8/6/95de660c unit=2 rgba=2304,768,0,0,0 pixels=d0000000
inch s=0 play=0 calls=8/6/95de660c restored=1 colors=2304,168,440,160,0 pixels=757bb600 diff=0
stop s=0 play=0 calls=2/1/02d2918c restored=1 colors=3072,0,0,0,0 pixels=00000000 diff=0
again s=0 play=0 calls=8/6/95de660c restored=1 colors=2304,460,260,48,0 pixels=df11dd00 diff=0
emf_src_i s=0 play=0 calls=3/0/879b71a4 restored=1 colors=3072,0,0,0,0 pixels=00000000 diff=0
failed=0
~~~

- 选区以磅、英寸、文档单位、毫米给出时，原三点入口和像素版相符的从 0/4 到 4/4。DrawImagePointsRect 英寸版前后都是 757bb600。
- 每个位数各 29 组 EMF+、6 组普通 EMF。每组读回 64×48 个点，用像素中心反算来源，逐点比较，合计各 107520 点相符。斜放每向下两行向右一格，另测平移后裁剪。
- 停在第二条记录后再用同一个图元文件，重获完整八条。上面 stop 的 s=0 是当时底座自己的输出；真 Windows 答 9（metastop 的 stop_*），补丁 0851 起照它。平移、裁剪边界和页单位恢复。只枚举时画面仍透明。普通 EMF 只核回调和空画布，未核普通 GDI 记录的斜放或局部回放。
- 旧卷 gdipalpha 各 23/29，另跑 --pixels 和 --clip，各答「24 张 GDI+ 图裁剪正确，其中 8 张核过笔画和空白处的透明度」。wic.c 按 wic.py 去掉未初始化的 first，各 349、350。
- --dpi 将目标改到 192×144 DPI，底座的单点仍画 16×12。不同分辨率下的大小、非法点数和中断状态等[已问真机](questions-for-windows.md#self-b-028b232)。自验只检验几何与记录的一致性。未增加 ImageAttributes 调色或未支持的记录类型。

## 集成树复跑

本轮从工作目录的 Wine 源码改、编，按夜跑工具的方式换进 rt。补丁在改前四文件上用 patch -F 0 应用后与编译来源逐字节相同。
未跑从外部干净源码重打全套补丁。沙盒不允许跨进程放句柄，以上只验进程内。外面在带夜跑工具和 rt 的根目录留足编译空间再跑。

~~~bash
(
    set -eu
    unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
    export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt" KEAINIE_BASE_LANG=en-US
    mkdir -p "$CARGO_TARGET_DIR"
    work=$(mktemp -d "$CARGO_TARGET_DIR/enum.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    export KEAINIE_HOME="$work/home" TMPDIR="$work" SMALL_JOBS=1
    mkdir "$KEAINIE_HOME"
    bash night-tools/dll.sh gdiplus
    (cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host)
    b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug"
    so=$(find "$b/build" -name winemac.so -exec ls -t {} + | head -1)
    test -n "$so"
    cp "$b/keainie-base" "$b/libbase_host.dylib" "${so%/*}"/*.so "$work/"
    for a in x86_64 i686; do
        "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipenum.c -lgdiplus -lgdi32 -o "$work/$a.exe"
        for opt in --check --dpi; do
            (cd "$work" && timeout --foreground 40 "$work/keainie-base" --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$work/$a.exe" "$opt") > "$work/$a$opt.txt"
        done
        tail -1 "$work/$a--check.txt"
    done
    for opt in --check --dpi; do cmp "$work/x86_64$opt.txt" "$work/i686$opt.txt"; done
    bash tools/nt-answers/small.sh "$work/keainie-base" "$KEAINIE_BASE_RT" "$work/small" gdipalpha.c wic.c chromium/xdraw.c
)
~~~
