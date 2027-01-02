# 系统自带的媒体小零件：转采样率、压缩声音、放声音的老接口（2027-01-02，v5-140）

**一句话**：音乐软件 Giada 一开声音就弹警告，往下查，系统自带的「转采样率」组件在我们这里是空壳。把同一类一次问全，照出三样能当场写完的、一样大的。
写完以后常用的 C# 声音库 NAudio 放 MP3、两种转采样率、三种放法全通；**大的那样是系统自己拆媒体文件的那一半，底座里整个没有**，下一版写。

## 真机有的 19 个组件，我们有几个

按公开文档里的类编号逐个建：真机（Server 2022、2025）建得出 18 个。我们原来 3 个：MP3 解码、H.264 解码、AAC 解码。现在加上转采样率是 4 个。
其余的 Wine 实现都在 `winegstreamer` 里，要 GStreamer，我们不带（[gstreamer-media.md](gstreamer-media.md)），建的时候答不出来。

## 转采样率（补丁 1073，`dlls/resampledmo`）

算法是公开的带限插值（加窗的 sinc），两种用法（`IMFTransform`、`IMediaObject`）都做。真机的答案推得出公式，不用猜：

| 问什么 | 真机的规矩 |
|---|---|
| 一批给了多少、能拿多少 | `reach = ceil(半长 × 比例 / 截止) − 1`，比例是 max(1, 入/出)；能拿 `ceil((收到 − 1 − reach) × 出/入)` |
| 收尾一共多少 | `floor((收到 − 1) × 出/入) + 1` |
| 截止在哪 | 半长不到 25 时 `(半长 + 0.25) / (半长 + 1.25)`，以上 `min(0.99, 1 − 1/半长)` |
| 取整 | 正好一半时，64 位的往远离零的那边，32 位的取偶 |
| 混声道 | 只在声道数或者位置不同时才混，系数 2 到 8 声道都问过 |

十一段 259 行，不一样的是：滤波器边上差 0.2 分贝以内；一段带时间、后面接不带时间的，真机的时间会跳一倍，我们接着往下算。

快慢（20 秒立体声，同一台 Mac）：

| | 64 位 | 32 位 |
|---|---:|---:|
| 44100 → 48000，浮点 | 20 毫秒 | 81 毫秒 |
| 同上，滤波器最长 | 32 毫秒 | 94 毫秒 |
| 48000 → 44100，16 位 | 31 毫秒 | 76 毫秒 |

放歌时不到一个核的千分之五。

## 压缩声音的驱动（补丁 1074，`msacm32` 和四个 `.acm`）

- 十八种转换（MP3、ADPCM 两种、电话音两种、GSM）两种位数和真机一字不差。MP3 能直接转成一半采样率和单声道。
- 根在枚举：登记表的名字遇到一个长的，长度没重新给，后面的驱动全没了。
- 有意不照的：四个我们没有的老驱动（`wdmaud.drv` 和三个视频的）不登记；MP3 驱动多认一种标号。

## 放声音的老接口（补丁 1075，`winmm`、`mciwave`）

`mciSendString` 问了 49 句，两种位数一字不差。设备名单真机在 `CurrentVersion\MCI32` 底下、是一串数值；我们以前读另一个键的子键，新环境里一个设备都没有。
`system.ini`、`win.ini` 里那两段在真机上是登记表映射出来的，没做。

## 缺的那一半

Wine 这边是两半：Windows 那半（`winegstreamer.dll`：DirectShow 的拆分、Media Foundation 的文件源、WMV 读取、各种解码器）我们都带着；
Mac 那半要 GStreamer 或者 FFmpeg，底座里装不上。所以这些现在都走不通：

- DirectShow 放 AVI、MPEG、MP3；`mciSendString` 放 MP3 答 277。
- Media Foundation 读 MP4、MP3、WMV（.NET 的 `MediaElement`、Unity 的过场视频、NAudio 的 `MediaFoundationReader`）。
- WMA、WMV 解码，颜色转换，视频处理，H.264、MP3 编码。

定的做法（待办 B348）：Windows 那半照用，自己写 Mac 那半。拆文件自己写（AVI、MP4、MPEG、ASF、MP3、WAV 都有公开规格），解压交给苹果公开的
AudioToolbox、VideoToolbox，和 `base/media` 里已经有的 AAC、H.264 一个样子。

## 怎么测的

测试机和我的工作台都没有声音设备，所以做了一块不出声的假声卡、一个假麦克风（`tools/silentsound`），软件照常录放，数据都对得上，机器不响、不开真麦克风。
Giada 就是先补了组件还在报错，才发现假麦克风没报自己的采样率：软件还报错时，先看是不是测试零件的错。

考题：[resample.c](../../tools/nt-answers/twenty/resample.c)、[acmall.c](../../tools/nt-answers/twenty/acmall.c)、[mcisay.c](../../tools/nt-answers/twenty/mcisay.c)。

## 动手以前先量的：苹果公开的解码器认什么（M2 Max，macOS 27.2）

| | 认 | 不认 |
|---|---|---|
| 画面（VideoToolbox） | MPEG-1、MPEG-2、MPEG-4、H.263、H.264、HEVC、Motion JPEG、ProRes | WMV 各代和 VC-1、微软的 MPEG-4 前身（DIV3、MP43）、Cinepak、Indeo、VP9 和 AV1（这台没有硬件的那份） |
| 声音（AudioToolbox） | MP1、MP2、MP3、AAC 各代、FLAC、Opus、Vorbis、ALAC、AC-3、AMR、几种 ADPCM | WMA |

所以头一步是「自己拆文件、交给苹果解压」，普通的视频和歌都有；WMV、WMA 和几种老游戏片头的格式是第二步，要自己写解码。
