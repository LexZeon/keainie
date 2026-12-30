# 0372　访达交文件、松手后滚动和粘贴截图

2026-12-27，试做。接 [0340](0340-daily-names.md)、[0353](0353-first-hour.md)。[排序和复测](../research/daily.md#第四遍)。

## 交给程序的文件是哪一份

微软《Naming Files, Paths, and Namespaces》和 DROPFILES 约束的是程序看见的路径。真机 [NtQueryAttributesFile/other_case_sensitive](../../tools/nt-answers/windows/windows-2025.tsv) 也提醒我们，仅凭拼出的名字不能确定最终会打开哪一份。

- 访达粘贴只用已有盘符。沿用拖放的顺查，把每个名字按底座查属性的走法找回来，对上原路径才给 CF_HDROP。文件消失、末项是符号链接、同名挂载挡住原目录，整批不给。检查发生在取数据时，仍挡不住交出以后换文件。
- 拖放和原生面板已找到盘符的，按盘符后的各段查 Win32 限制。Mac 目录名里的问号留在盘根以外就无妨。反斜杠换了以后分不出来自哪一段，仍提前拦。未映射时沿用原来的新共享检查，悬停不建盘。
- Unicode UAX #15 区分 NFC、NFD。粘贴保留来源的拼法，拖入沿用文件系统返回的实际路径。不把整串名字转成某一种写法再去开，卷能否把两种写法认成同一项由该卷决定。

## 惯性跟谁走

Apple NSEvent.phase、momentumPhase 把手指动作和惯性分开。微软 WM_MOUSEWHEEL、WM_MOUSEHWHEEL 和真机 [Window/sd_wheel](../../tools/nt-answers/window/windows-2025.tsv) 给出消息和一般目标规则。松手时怎么衔接是底座的选择。

直接滚动仍按光标找窗口。结束、取消和惯性沿用上次目标，避免离板时一个零位移把目标改掉。取消或丢掉目标时清空余量。新手势、普通滚轮照旧重新找。没有改自然滚动方向、每格点数和翻页门槛。

## 只有 TIFF 的截图

Apple NSPasteboardTypeTIFF、CGImageDestinationAddImageFromSource 和微软 RegisterClipboardFormatW。沿用拖图时登记的 PNG 名字。已有 PNG 就交原字节，只有 TIFF 时在原格式后补 PNG，索取时用 ImageIO 转第一幅，不经过 DIB。保留原有两种 DIB。沿用拖图的 33554432 像素上限，超限或解码失败时可能列得出 PNG 却取不到。复制文件仍只交文件，不能给程序一张图标。
