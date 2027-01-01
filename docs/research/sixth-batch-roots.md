# 第六批二十款软件照出来的七类毛病（2027-01-01）

**七类都先把整类问了真 Windows（Server 2022、2025、32 位三台）再写，考题都进了题单。** 软件的名单和结果在[目标清单](targets.md)。
考题都在 `tools/nt-answers/twenty/`，规矩的细处写在代码注释和答案里，这里只记结论和取舍。

## 把设备当文件用（补丁 1036，底座 `files.rs`）
calibre 一开就退：Python 一启动就对 NUL 问当前位置。真机上同步打开的 NUL、管道、邮槽、控制台各有自己的当前位置，只有设位置能改它；
异步打开的没有。一起照办的还有冲刷、设文件尾、查卷、锁和 C 运行库里那几个函数。考题 devfile.c。

## 播放控制（补丁 1037，底座 `playing.rs`）
Supersonic 一开就崩：要第二代接口。两代接口、歌曲信息、进度条、七种事件都重写；Mac 键盘、耳机、控制中心的播放键交给登记过的播放器，
歌名和歌手放进控制中心的「正在播放」。一个窗口自己处理了播放键（对 `WM_APPCOMMAND` 答「是」）就不再往下传；两个播放器时，
正在放的那个不让位。考题 smtc.cpp，十一段一行不差。

## GDI+ 借来的画面要还（补丁 1038）
Explorer++ 的信息栏整条发黑：程序把自己的画面借给 GDI+ 画一笔，接着自己画，我们把 GDI+ 的变换和剪裁留在了上面。真机头一次真往上画时才存，
借出去或者删画布时还原；冲刷、量字、设剪裁都不算画。顺着补了路径渐变的焦点、伽马、平铺。考题 gsave.cpp、pathgrad.c、pathgrad2.c。

## 系统图标和文件类型（补丁 1039）
程序按次序或编号从 shell32、imageres、user32 取图标。以前次序是错的，imageres 整个没有。现在 335、369、7 张的编号和次序都对，
**图是 Wine 里原有的自由授权的那些，推不出意思的编号给通用的窗口图，不取微软的图**。资源编译器里同一张图只存一份：shell32 从 10.7 MB 到 4.9 MB，
连新加的 imageres 合计 6.8 MB。一百零七种扩展名的类型名和图标、「This PC」「Recycle Bin」这些叫法、快捷方式用目标的图标，都照答案。
没照的：视频、压缩包这些图标真机在 wmploc、zipfldr 里，我们指到 imageres 同类的图；打开命令不登记，交给 Mac 打开（ADR 0349）；
文件名仍显示扩展名（真机默认藏）。考题 iconids.c、iconnames.c、iconwhere.c、iconover.c、iconoem.c、icontypes.c。

## 系统自带的文件放在哪（底座 `start.rs`，补丁 1041）
`C:\Program Files\Internet Explorer\iexplore.exe`、Windows Media Player、写字板、`wbem`、ADO、OLE DB、Speech 放到真机的位置；以前登记表指着它们，
文件却不在。老程序写死全路径开 `iexplore.exe 网址` 时交给 Mac 的浏览器。hosts、services、protocol、networks 四份文本自己写，程序改了会留下。考题 sysfiles.c。

## 编辑框变宽以后（补丁 1040）
右对齐、居中的框放得下整行字时不管滚过多少；左对齐的照旧停在原处。两种控件库都改，考题 editwiden.c 两千一百六十行一行不差。

## 按 LOGFONT 挑字体（补丁 1042）
Sublime Text 的标签字特别细：它没说粗细（0），我们给了最细的一份。真机把 0 和负数当 400；名字是老式的家族名，一家最多常规、斜、粗、粗斜四份，
「Segoe UI Light」「微软雅黑 Light」各算一家，以前一律答没有；字体的全名（「Arial Bold」）也认。要的比有的重 150 以上就描粗，
挑哪一份时描粗的算重了 120，所以 551 到 610 是常规描粗，620 起才换成真的粗体。Qt、Chromium 一类也走这个函数。考题 lfweight.c、lfnames.c、lfsweep.c。

## 顺带
两个程序登记同名的消息、剪贴板格式、窗口类，拿到的号以前可能不一样，改成整个桌面一份（[ADR 0217](../adr/0217-global-atoms.md)「后来」一节）。
