# 打印预览和作业通知（B177，2026-12-28）

依据微软 CreateEnhMetaFileW、GetObjectType、ENHMETAHEADER、PlayEnhMetaFile、StretchDIBits、
[MS-EMF] 和 [MS-EMFSPOOL]，以及 [64 位](../../tools/nt-answers/print2d/windows-2025.txt)、
[32 位](../../tools/nt-answers/print2d/windows-2025-32.txt) 的真 Windows 答卷。
沿用 [ADR 0334](../adr/0334-base-print.md) 的虚拟 PDF，清单和提交入口都用测试开关，所有输出指定文件或流。

## 两处旧值

在原来的 rt 上跑 `bash night-tools/small.sh print2d.c`，两次都是 `print2d.c 运行失败 163`。
两份实际输出各 16 行，含 END。逐行核对开头，硬件和上下文都从 00000000 变为 80070057，
多一行 device/warp 80070057。没有进入 WIC 和六份作业。设备以外的两处差异如下。

| 行 | 原 rt | 真 Windows | 重编 prntvpt 后 |
|---|---|---|---|
| Print2D/mode | 9 2 3 1 3 | 9 2 3 2 1 | 9 2 3 2 1 |
| Print2D/badPT | 80040003 | 8007000e | 8007000e |

[第四轮](print.md#第四轮b1772026-12-27) 的 0484、0485 已在树里。用指定脚本编好并换入两种位数的 prntvpt.dll，
没有改补丁或降低整卷门槛。独立的[作业测试](../../base/tests/print-status.c)和原卷共用设备核对、GDI、票据和订阅代码。
从 COM 工厂建目标，输出到内存流，用 0481 的内部接口送空白 EMF，检查写出和取消后流的大小。
按原卷各自的 case 收拢通知，不改通知先后。核对从 gdi 到 factory 的 11 行、六份作业的目标、订阅、逐页、取消、结束和通知。
两边各 108 行逐字一样，其中 30 条通知。没有用该子集给整卷打分。仍须有显卡时核对 Direct2D 列表、图块、二次关闭和关闭后加页。

## 从录制到回放

[预览题](../../base/tests/print-preview.c)改前退出 7，报 `底座还没做这个系统调用：NtGdiCreateMetafileDC（0x10b5）`。
现在用独立的 OBJ_ENHMETADC 保存绘图状态，按参考打印 DC 的纸张尺寸和分辨率写属性。gdi32 负责录制和回放。
关闭时交还 DC 和纸张记录。未指定参考设备时按屏幕度量，这次只实测了以虚拟打印机为参考的路径。

600 DPI 的 Letter 纸，先验对象类型和 EMF 头的 5100×6600 设备尺寸。录一份文字和裁过的红块，500 页交替按原尺寸和
平移后的一半尺寸回放到打印 DC。[验图程序](../../base/tests/print-preview.m)逐页检查 612×792 点、能提取 Preview、
红块内外及裁掉的部分。另起作业，用 StretchDIBits 把 2550×3300 的 32 位自绘图铺满一页，验四角颜色和上下方向。
只量一页 300 ppi 图片。整份作业仍有 256 MiB 假脱机上限，未测连续 500 页大图。

| 程序 | 内容 | 毫秒 | 进程峰值 RSS（字节） | PDF 字节 | 验图错误 |
|---|---|---:|---:|---:|---:|
| 64 位 | 500 页回放 | 395.94 | 63717376 | 325952 | 0 |
| 32 位 | 500 页回放 | 406.59 | 63062016 | 325952 | 0 |
| 64 位 | 整页图片 | 1039.70 | 193368064 | 13289506 | 0 |
| 32 位 | 整页图片 | 1047.85 | 222281728 | 13289506 | 0 |

最后一次串行跑的结果。底座用 x86_64 dev 构建。QueryPerformanceCounter 从建好打印 DC 后到 EndDoc 返回，
包括录制或生成像素、写文件。每项新起进程，Apple getrusage 的峰值包含底座启动，不含编译和验图。改前无法录制，没有同口径回放时间。

## 复测

有显卡的 Mac 在夜间工作树根运行。small.sh 把两种位数的完整答卷放在它打印的目录中。要见到两行 163 / 163，
仅看脚本退出码不够。若得 0，用同目录的 print2d.expected 和 print2d.txt 逐行比，32 位的文件名前缀为 print2d-32。

```sh
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
export KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
export KEAINIE_HOME="$(mktemp -d "$CARGO_TARGET_DIR/printlast.XXXXXX")"
bash night-tools/dll.sh prntvpt d2d1
bash night-tools/small.sh print2d.c
bash base/tests/print-preview.sh "$CARGO_TARGET_DIR/bin/keainie-base" "$PWD/rt"
rmdir "$KEAINIE_HOME"
```

[独立测试脚本](../../base/tests/print-preview.sh)需要打好补丁的 wine/src 和已编好的底座，单项超时 55 秒。
沙盒里有 `Operation not permitted (os error 1)`（跨进程放句柄）、`Not a DXMT adapter`，未验跨进程或显卡。
