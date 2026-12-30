# 0327 访达拖进来的文件在收件窗口的线程交给程序

- 日期：2026-12-27
- 状态：已采纳
- 相关：[0320](0320-one-home-per-environment.md)、[0325](0325-tray-in-menu-bar.md)、[实测](../research/drop.md)

## 依据

[NSDraggingDestination](https://developer.apple.com/documentation/appkit/nsdraggingdestination) 要在拖过时答操作，
[NSDraggingInfo](https://developer.apple.com/documentation/appkit/nsdragginginfo) 给窗口、点、来源允许的操作和这一回的拖放板。
[RegisterDragDrop](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop) 要登记线程取消息。
[IDropTarget](https://learn.microsoft.com/en-us/windows/win32/api/oleidl/nn-oleidl-idroptarget) 用屏幕点，
[DROPFILES](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/ns-shlobj_core-dropfiles) 在客户区里用客户区点。
[真 Windows](../../tools/nt-answers/droptarget/windows-2025.tsv) 已答过登记、封送和撤销能成，没答过这两条路谁先。

## 决定

1. 内容视图登记 NSPasteboardTypeFileURL。Mac 主线程只取这一次的点、文件和修饰键，等光标时照样接主线程队列里的工作。
   和台子共用一个入口。借来的 user32 每进程只存一个拖放数据对象，单独一条线程按次序转给窗口线程，
   换目标先请原线程做完离开。取消息时先取走编号对应的工作，放锁再开用户态回调。两秒没答，Mac 拒收。已经进了程序的回调不能强停。
2. 从点下最里面的子窗口往上查 Wine ole32 的 WineMarshalledDropTarget。只看登记，封送、IDataObject、全局内存留给 user32。
   按这次需求，沿路任一 OLE 登记优先于 WS_EX_ACCEPTFILES，OLE 拒收也不再给第二遍。只有文件消息的用最近那扇。
   复用 win32u/clipboard.c 的五个用户态回调。底座专用的 [0070](../../base/wine-patches/0070-user32-file-drop.patch)
   让 user32 按已选的收件人送，取当时的修饰键，松手后不再调 DragLeave。旧运行时差异见实测。
3. 复用底座的活动盘符表和剪贴板的宽字符 CF_HDROP。和 open --with 一样，未共享的文件要把所在目录
   映射成可读写的盘符，拖文件夹只映射它自己。主目录及上级、管理目录及上下级不新共享。Y 到 G，断链也不覆盖。
   拖过先报候选名，不给目录访问权。实际松手、目标允许后才建链接，重查整批路径再交。映射和 open 一样保留，
   包括收件程序最后在 Drop 里拒收的情况。并发占号不抢，部分链接已经建成后失败也不擅自删共享。
   代价是有的程序会在 DragEnter 就试开文件，这时新盘符还不能用。

### 后来（2026-12-28）拖入普通文件时认原件

真机 [dragreal](../../tools/nt-answers/dragreal/windows-2025.tsv) 在 Enter 就能取文件表。Apple 的
NSDraggingInfo.draggingSequenceNumber 区分每次拖入，fstatat(2) 配 AT_SYMLINK_NOFOLLOW_ANY 能在解析之前查原名。
[复查](../research/drop-selection.md)发现，先解开链接再找盘符，会把目标所在的目录也长期共享出去。

原路径中有符号链接就整批拒收，请直接拖原件。每次使用同一份拖放内容时，比对首次查到的名字、设备号、文件号和拟建的盘符。
回调以后、建盘以前再查一次，另查要新共享的目录。原地改写仍交，移走换同名的、把原件硬链接进另一个同名目录的都不交。
沿用已有的盘符和挂载顺查。交出的是名字，最后核对后仍可能被换掉。

### 后来（2026-12-28）建盘前重查盘符

真机 drives/removed_*、Apple openat(2) 和 symlinkat(2)。[复查](../research/drive-changes.md)发现准备后撤盘仍可能交出旧名。
准备和提交时刷新盘符，先查整批空位和已有名字。需要新盘时开住 dosdevices，比较目录号，只在原句柄下建链接。
沿路有符号链接不新建盘符。核对后再占号或写入失败，已建共享仍按第 3 条保留。

### 后来（2026-12-28）同批选到上级目录

依据真机 dragreal、微软 DROPFILES 和第 3 条，[拖入和面板](../research/drop-nested.md)先看整批要共享的目录。
子目录在本批另一个盘里能表示，就复用那个盘。只选相邻两处不共享公共上级。交付前仍逐项核对原件和父目录。
