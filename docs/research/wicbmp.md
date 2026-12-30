# WIC 分行保存 BMP（B154）

## 从哪里算到哪里

据微软 [WritePixels](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-writepixels)，
调用者给出本批行数、输入行距和可用字节数，多次调用按顺序追加。按
[BITMAPINFOHEADER](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapinfoheader)，
未压缩 BMP 每行向上补齐到四字节，正高度从底向上排。
[BITMAPFILEHEADER](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapfileheader)
的总长只有一个 DWORD，还得算上两个头、掩码和颜色表。

- 输入每行有用的字节数是 ⌈宽 × 位深 / 8⌉。和 0573 的通用编码器一样，最后一行只要有用的部分。
  先看本批能不能放进剩下的行，再算（行数 − 1）× 输入行距 ＋ 有用字节数。旧代码只算了目标里能放多少，忽略了输入长度。
- [0746](../../base/wine-patches/0746-wic-bmp-rows.patch) 在分配和拷贝前用 64 位算行宽，按可用文件空间反推行距上限。
  上一批写到哪里由行数决定，末行写完不再计算图外地址。首次传错也不会因为分配过而锁住尺寸。
- 按 [BMP 选项](https://learn.microsoft.com/windows/win32/wic/bmp-format-overview) 和
  [BITMAPV5HEADER](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapv5header)，
  仍只在显式开启 EnableV5Header32bppBGRA 时写透明掩码。旧版直接写出未填全的 V5 头，现在先清零。565 的三项掩码另算 12 字节。
- 据[帧提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapframeencode-commit)
  和[编码器提交](https://learn.microsoft.com/windows/win32/api/wincodec/nf-wincodec-iwicbitmapencoder-commit)，先提交完整帧再完成文件。
  进入流之前把帧标为正在提交，不持锁调用流。成功后封帧，失败沿用可再提交的旧路径，不回滚流。
  调色板也先在外部取完再换，避免回调时改变文件头已经计入的表长。CreateNewFrame 的可选属性包在分配失败时也按是否传入处理。

## 两种位数的内存流

[新题](../../tools/nt-answers/wicbmp.c) 取 12 种宽度、9 种格式和选项、7 种送图方式。包括 1、4、8 位索引，555、565、
24 位 BGR、32 位 BGR 和开关 V5 的 BGRA。逐行对文件字节，跳过末字节不属于像素的位。另核文件长度、偏移、掩码、分辨率、色表和行尾。
正常组有紧排、行尾多五字节和 WriteSource 从第二行开始取图。异常组先送两行，再少报一个字节、给过短的行距、多送一行或送零行。
故意少报时仍留足实际内存。若被拒，补送最后三行，核对整图。

~~~text
改前 x86_64
cases=756 errors=0 invalid=432 accepted=274 saved=274 corrupt=107 recovered=158 v5=84 dirty=84
改前 i686
cases=756 errors=0 invalid=432 accepted=274 saved=274 corrupt=107 recovered=158 v5=84 dirty=12
改后两边各
first rejected=4 retried=4
cases=756 errors=0 invalid=432 accepted=0 saved=0 corrupt=0 recovered=432 v5=84 dirty=0
~~~

errors 只数准备、提交和结构检查失败。accepted、saved 是异常调用获准、两层提交又成功的次数。
corrupt 只数有效像素不同的图。dirty 只看配置偏移、配置长度和保留字段有没有非零值，旧版次数会变。
first 另测首批输入，含两个会让旧的位数乘积绕回的小缓冲区案例。只在改后跑，均可改成两像素重新保存。

[写流题](../../tools/nt-answers/wmpfail.c) 的 --bmp --reenter 在每个非空写回调里再提交同一帧和编码器，内层不再嵌套。
两边改前都多写了一份。改后核对 17×19 全部 BGR 字节。另用 --bmp 分别让三次写入报满、少写一个字节或让定位失败。
每次只改一处，改前后这七个故障点都报错，未再写，引用计数归位。

~~~text
改前
bmp bytes=2084 nested=3
writes=6 seeks=2 hr=00000000
normal cases=1 hit=0 success=1 later=0 refs_bad=0 split=1
改后
bmp bytes=1042 nested=3
writes=3 seeks=1 hr=00000000
normal cases=1 hit=0 success=1 later=0 refs_bad=0 split=0
full cases=3 hit=3 success=0 later=0 refs_bad=0 split=0
short cases=3 hit=3 success=0 later=0 refs_bad=0 split=0
seek cases=1 hit=1 success=0 later=0 refs_bad=0 split=0
~~~

本机在工作树内对 bmpencode.c 反打和重打 0154、0746，patch -F 0 后逐字相同。make -j3 重编两种位数并换入 rt。
同一新家串行跑 wicleft 的 screen、fuzz，wicfuzz 六种各 1000 次，wicjpeg 各 43 项，wmpfail 的 JPEG XR、JPEG、GIF、单页和多页 TIFF、GDI+ 均过。
损坏的 JPEG XR 仍有 Unrecognized WMPTag。按 wic.py --score，第一卷 349、350，第二卷各 303，与原下限一致。
第二卷程序退出 1，矩阵行和真机同为 tested=159 bad=14 skipped=4。跨进程放句柄受沙盒限制，只测同进程。

## 边界和复测

错误码、零行和异常时能否继续用同一帧见[真机题](questions-for-windows.md#self-b-038b154)。
未验证并发改同一帧、实际磁盘满、分配失败和接近 4 GiB 的文件。BMP 仍在内存里攒齐全图。
在有空间的干净夜跑树根执行下段，重打全套，跑含大图的脚本和独立测试家的两卷。

~~~bash
(
    set -eu
    export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
    export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 SMALL_JOBS=1
    mkdir -p "$CARGO_TARGET_DIR"
    test "$(du -sm "$CARGO_TARGET_DIR" | cut -f1)" -lt 1200
    bash night-tools/dll.sh windowscodecs
    bash tools/nt-answers/wicleft.sh rt
    bash night-tools/small.sh wic.c wic2.c
)
~~~
