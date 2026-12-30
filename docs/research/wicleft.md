# 图片编解码第三轮（B154，wicleft）

## 第一卷最后一行

依据 [Server 2025 的 64 位答案](../../tools/nt-answers/wic/windows-2025.tsv) 和 [32 位答案](../../tools/nt-answers/small32/wic.windows-2025.txt)，
`Wic/encoder_wmp` 应该能从工厂和类标识两条路建编码器。两边修改前后逐行比较，只有这一行改变。

```text
-Wic/encoder_wmp	88982f50 class=80040111
+Wic/encoder_wmp	0 container=wmp class=0
```

按[上轮](wic.md)的 wic.py 口径，去掉位图行末不稳定的 first 字段，两边各 348 → **349/349**。含 first 的 Wic 行整行交集分别为
317 → 318、323 → 324。保留新位图清零。32 位文件末尾另有 END，small.txt 连它计入。第二卷两种位数都与原输出逐字相同，303/362。
没动原卷、真答案和判分程序。用 night-tools/dll.sh 重新打完补丁、重编两个 DLL，两个模块的源码目录与测试版逐文件相同。新门槛重跑如下。

```text
wic.c	349	349
wic.c	350	350
wic2.c	303	303
wic2.c	303	303
```

## 编码和帧属性

- **0572** 依据 [IWICBitmapFrameEncode](https://learn.microsoft.com/en-us/windows/win32/api/wincodec/nn-wincodec-iwicbitmapframeencode)、
  ITU-T T.832 和上面答案的 WMPhoto Encoder 项。在 Wine 的 wmphoto 包装层接已有 JPEG XR 库，登记 8 位灰、24 位 BGR、24 位 RGB。
  没读微软源码，没带入第三方文件。单帧无损，收齐行后写流，展开预算 128 MiB。读时先查首目录范围，内部整帧缓冲用自己的行距。
  [补题](../../tools/nt-answers/wicleft.c)用 17×19 的图，灰和 BGR 分两次送行，RGB 走 WriteSource，读回用多三字节的行距，每个像素和行尾都核对。
  还没接更多位深、透明通道、质量选项和配置文件。没有用外部 JPEG XR 解码器交叉验证。
- **0573** 依据 [WIC 原生元数据查询表](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-native-image-format-metadata-queries)、
  GIF89a 第 18、23 节、PNG 第 11 节、TIFF 6.0、TIFF Technical Note 1、CIPA Exif 和 libjpeg 的 CMYK 约定。
  每帧独立存值，允许多个查询对象取值、覆盖、删除。只接下表的命名查询，最多 32 项，字符串合计 60000 字节。写像素前设置，写流在锁外。
  文件头已经输出后不接受修改，真机行为[留题](questions-for-windows.md#wicleft)。没做任意块的复制、独立 SaveEx、XMP 写入或原文件就地更新。

| 格式 | 可写的字段 | 本地读回检查 |
|---|---|---|
| GIF | grctlext 的 Disposal、Delay、TransparencyFlag、TransparentColorIndex、UserInputFlag，imgdesc 的 Left、Top | 逆序读四帧，处置 0～3，延时 300～303 个百分之一秒，位置和原始索引。WIC 返回各帧矩形，由调用者按处置合成 |
| PNG | /tEXt/{str=键}、/gAMA/ImageGamma | 先删再写 Title，伽马 45455 |
| JPEG、TIFF | /app1/ifd 或 /ifd 下的 270、271、272、274、305、306、315、33432，另有 exif 子目录的 36867、36868 | 作者、方向 6、DateTimeOriginal。TIFF 库写出的 Exif 指针类型是 13，原来当字节块，现按四字节偏移读 |

JPEG 编码库带 Adobe APP14 时写反相的 CMYK，解码端已有对应处理。17×19 的纯色图原来四个通道都相反，改后逐字节一致。
这里只核对设备色原样往返。没有据此推断 Windows 默认 ICC 配置或 YCCK 的颜色换算。两种位数输出节选如下。

```text
png frames=1 metadata=ok
jpeg frames=1 metadata=ok
tiff frames=1 metadata=ok
gif frames=4 metadata=ok
gray bad=0 first=0,11,22,33
bgr bad=0 first=0,11,22,33
rgb bad=0 first=0,11,22,33
cmyk bad=1292 first=235,198,161,124
cmyk bad=0 first=20,57,94,131
```

## 分行取图和图标

**0574** 依据 [CopyPixels 的矩形、行距和缓冲区约定](https://learn.microsoft.com/en-us/windows/win32/api/wincodec/nf-wincodec-iwicbitmapsource-copypixels)、
PNG 逐行滤波和 T.81 顺序扫描。非隔行且每像素至少 8 位的 PNG、单扫描顺序 JPEG 展开超过 16 MiB 时只留一行输出和库状态，
向前继续解，向后从头读并核对布局。记下流位置，避免取元数据后从错误位置续读。同一解码器读流时防重入：同一条线程从流的回调里再来要像素、取帧，答 WRONGSTATE 或 FRAMEMISSING；别的线程等前一个读完再照常答（2026-12-29 验收时改，原来也当场答错，两条线程共用一个解码器的程序会偶尔少图，[wicrough.c](../../tools/nt-answers/wicrough.c) 的 share 有十四题）。展开上限 1 GiB，
单行上限 128 MiB。隔行、低位深和多扫描仍走原路径。未量进程内存峰值。

逐行倒着取（上下翻）、按批取不同的列（旋转后存成位图或做调色板）原来每批都从头解，2560×2400 的图读流超过文件的八倍还没完，再大就像卡死。
2026-12-29 验收时改：往回要到第二次，就把解过的行留在内存里，后面只拷。只重读一遍的程序不多占内存；整图放不下时留靠近请求的一截。
[wicrough.c](../../tools/nt-answers/wicrough.c) 的 turn 十六题都读不过三倍，内容和先复制成位图再翻一致，64 位最慢 375 毫秒。超过 128 MiB 的隔行 PNG 仍每 16 MiB 重解一次。

8192×5504 的 BGR 图展开 129 MiB。计时从打开内存流到取完五个 5×8 矩形，纵坐标 0、8、5496、120、128，逐行核对内容和填充，
每次先给少一个字节的缓冲区。改前两种位数两种格式都在打开时报 8007000e，没法计完整用时。改后一次实测如下，单位毫秒。

| 格式 | 64 位 | 32 位 |
|---|---:|---:|
| PNG | 391 | 469 |
| JPEG | 188 | 359 |

**0575** 依据 ICO 目录、PNG IHDR 和 CopyPixels。原来已会解内嵌 PNG。现在先核对目录范围、加法和实际尺寸，
失败释放临时位图。2026-12-29 验收时去掉了内嵌 PNG 不得超过 256×256 的限制：目录里只有一个字节记宽高，尺寸以 PNG 自己的为准，512、1024 的图标以前打得开，加了限制反而打不开。现在和别的图一样只受展开上限约束，[wicrough.c](../../tools/nt-answers/wicrough.c) 的 icon 有三题，真机答案还没问。目录宽高都填零，读右下两点和尾部哨兵，两位数均为 `ico 256x256 BGRA=ok`。

## 坏图和复测

[原坏图题](../../tools/nt-answers/wicfuzz.c)加 ICO，原图都要能读，每种各 1000 次截断、改长度或随机改字节。
[补题](../../tools/nt-answers/wicleft.c)再对上面八份编码产物各随机改 64 次，两个大图各 12 次取最后一行。JPEG XR 只改头八字节，
未覆盖库内全部码流。坏图允许失败，检查写入哨兵。按调用计每个位数 6536 次，可能重复。两个位数各自的结果相同。

```text
png done=1000 frames=151 items=89
ico done=1000 frames=61 items=0
gif done=1000 frames=318 items=6297
tiff done=1000 frames=186 items=629
jpeg done=1000 frames=344 items=3119
bmp done=1000 frames=269 items=0
```

从仓库根目录使用本轮运行时和底座。脚本将各份输出及错误留在 target-cx 下，自动删除它创建的测试家。

```bash
bash night-tools/dll.sh windowscodecs wmphoto
bash night-tools/small.sh wic.c wic2.c
bash tools/nt-answers/wicleft.sh rt target-cx/bin/keainie-base
```

测试时沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，未尝试跨进程验证。
两种架构都跑了 base 的 clippy 和 base-nt 的 wic::tests，另跑 base 格式、脚本 shellcheck。没跑全仓或真 Windows。
