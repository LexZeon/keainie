# 0334 底座用打印 DC 记下的 EMF 出 PDF

- 状态：试做（2026-12-27）
- 相关：[0119](0119-own-base.md)、[0277](0277-paint-into-the-mac-window.md)、[实测和待问的题](../research/print.md)

## 依据

微软「Printing and Print Spooler Functions」、DEVMODEW、GetDeviceCaps、[MS-EMFSPOOL]、[MS-EMF] 规定了程序能问的设备信息、绘图记录和假脱机格式。
借来的 Wine 11.0 在 `gdi32/dc.c` 的 StartDocW 先试 NT EMF 1.003，`emfdc.c` 在每页结束时把完整的 EMF 写给 WritePrinter。
原来的 winprint 会把它再放到驱动上画。苹果从 macOS 14 起撤掉了系统的 PostScript 支持，不能指望收到 PostScript 就能印。

Apple Quartz 2D 的 PDF Document Creation、Core Text、NSSavePanel，CUPS Programming Manual 的 Destination API 和 Submitting a Job，
分别给了出 PDF、画字、选文件和交作业的公开接口。

## 决定

1. 底座借的 winspool.drv 自己导出 Wine 的驱动入口（补丁 0330、0331）。非显示器的 DC 从这里进。
   首次问清单才从 libcups 取队列，按进程保留名字和顺序，问某台的能力才取 IPP。虚拟设备常在第 0 项，名字取底座的语言文件。
   两种位数共用一份调用表，参数块是六个 64 位数，跨调用只传编号，程序内存由底座读写。
2. IPP 的尺寸和四边留白用百分之一毫米保存。DEVMODE 用十分之一毫米，GetDeviceCaps 用设备像素和毫米，PDF 用每英寸 72 点。
   每次 StartPage 留下这一页的设置，ResetDC 换纸只影响后面的页。屏幕绘图不录制，不分配打印画布。
3. 用 gdi32 已经写好的 EMF。底座在 EndDocPrinter 验记录边界，按页重放到 CGPDFContext。常用形状和渐变用 Quartz，
   Unicode 文字用 Core Text，位图按源矩形嵌入。不发 PostScript，也无需装 wineps.so。RAW 字节不进 EMF 解释器。
4. DOCINFO 给的输出文件优先。虚拟设备没给文件时在 Mac 主线程问一次。选文件、调系统、交作业前放掉作业表的锁。
   取消、AbortDoc、关掉未完成的句柄都不交作业。只有整份做好而且没有文件去处的实体队列作业才交给 CUPS。
5. 没有打印调用时不装打印库。保留主线程原来的 CoreFoundation 检查，另查 libcups、CoreGraphics、CoreText。
   测试设 `KEAINIE_BASE_PRINT_TEST=1`，清单不调用 CUPS，提交入口也拒绝真队列。真实队列的选项和字节用假函数验。
   `KEAINIE_BASE_HEADLESS=1` 单独管窗口，不能拿它当禁印开关。

## 取舍

一份作业先收在内存里，至多 256 MiB、65536 页，省下对假脱机文件和后台服务的依赖。大作业、尚未支持的绘图记录和
应用自己给的字形编号有局限，见[实测](../research/print.md)。真 Windows 的错误顺序、取消返回值待对答。
