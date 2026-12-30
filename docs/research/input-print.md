# 输入法、键盘布局和打印合测

2026-12-27。依据是 Windows 2025 英文桌面 1024×768 的三份答卷，和 [输入法](ime.md)、[布局](layouts.md)、[打印](print.md) 里的公开接口。每份单独一台机器。这里跑的是合并后的底座，没切 Mac 输入源，没开窗口，打印只用虚拟 PDF。

|题|改前|改后|真机行数|
|---|---:|---:|---:|
|六张布局表，64 位答案|8048|10128|13829|
|无参数 layouts，64、32 位各自|489|513|513|
|无参数 ime，64、32 位各自|9|15|15|
|print，64 位|86|203|275|
|print，32 位|93|201|275|

小题按 small.sh 的办法逐行比，重复的行最多算真机有的次数。另逐行核了输入法消息顺序、两份打印的全部 84 个纸号和尺寸。ime 两份无参数答案相同，合用一份。layouts 只有 64 位答案，32 位暂用同一张表。small.txt 里两种位数都登记了。无参数 layouts.c 只问当前布局，ToUnicodeEx 只预览，不加载、不切换、不清死键。底座无窗口时默认是美式，513 行不含死键组合。

## 六张表

按 KLID 只读枚举，逐个向底座问同一道题。美、德、法、西、俄来自 Mac 表。没有读到日语表，0411 按这份 Windows 答案使用美式字母区，另补 ImeOn、ImeOff、7F 的映射、键名和半角片假名反查。用 [对照程序](../../base/crates/host/examples/layouts.rs) 生成 TSV 后，在仓库根目录运行下面的命令。去掉 --summary 能看到每格的两份值。

```sh
python3 tools/nt-answers/layout_diff.py --summary tools/nt-answers/layouts/windows-2025.tsv.gz target-cx/final.tsv
```

先按题名对齐。缺题、同题不同值、Mac 多出的题分开数。改前末行和改后输出如下。

```text
合计 8048/13829，差 5781 行，额外 6145 行 {'scan': 51, 'key': 409, 'dead缺': 2560, 'dead': 2248, 'load缺': 1, 'key缺': 256, 'scan缺': 256}
00000409 454/513 {'scan': 10, 'key': 49}
00000407 2937/3585 {'scan': 11, 'key': 49, 'dead': 588}
0000040c 2021/3585 {'scan': 9, 'key': 55, 'dead缺': 1024, 'dead': 476}
0000040a 3748/5120 {'scan': 10, 'key': 50, 'dead缺': 512, 'dead': 800}
00000419 455/513 {'scan': 6, 'key': 52}
00000411 513/513 {}
合计 10128/13829，差 3701 行，额外 5121 行 {'scan': 46, 'key': 255, 'dead': 1864, 'dead缺': 1536}
```

按真机修了 OEM 编号、本地化键名、Ctrl 标点、AltGr 的 Ctrl+Alt 表示、死键反查和连按。德法西表的两个 ISO 键按实际位置对调，OEM_102 送 56，快捷键反向找回同一位置。真机的负返回值只见到 -1。两次死键能给出两个占位字符，已出字的组合不能因为 Mac 还留着状态又报死键。多格死键的负数等答案。

保留 Mac 键帽。例如美式 OEM_102 是 §，Windows 是反斜杠。法式 6 是 §，Windows 是减号。俄式斜杠位置在 Windows 出句点。Mac 右 Option 加 A 在美式出 å。法式和西式少的 1536 行来自两边死键位置不同。还有 Option、Caps Lock 和反查差异，未逐格判定都属键帽差异。0411 这张卷不能证明实物 106 键的日元、ろ、转换等键能用。

## 输入和按键开销

依据 ime.c 的无参数卷，补丁 0342 在普通布局先暂存，完成时才公布结果。解锁后发消息，默认窗口过程逐个发 WM_IME_CHAR。取消保留上次结果。宿主已经组字时仍走输入法路径。装了输入法时程序自己设串的语义等答案。两种位数无参数实测节选相同。

```text
set=1 8=0/ 10=0/ 20=0/ 80=0 100=0
msg=010d w=0000 l=00000000
msg=010f w=006e l=00000800 800=4/6e006900
msg=0286 w=006e l=00000001
msg=0286 w=0069 l=00000001
msg=010e w=0000 l=00000000
notify=complete/1 8=0/ 800=4/6e006900
set=1 8=0/ 10=0/ 20=0/ 80=0 100=0
notify=cancel/1 8=0/ 800=4/6e006900
```

普通布局没有标记文字时由布局表处理按键，不再让输入上下文抢走死键的一半。台子指定美式 Mac 表，右 Option 加 E、松开、E，接着输入法、解除关联、禁用、关闭和密码框都只产生一个字符，密码框只查长度。原始输入用收到的 WM_INPUT 自己调 ToUnicodeEx，没有 WM_CHAR。下面是原始输入和另一次在重音中间插入组字提交的输出节选。

```text
input=11/0/0000
input=12/0/0000
input=45/-1/00b4
input=45/1/00e9

msg=0100 w=00e5 l=00000001
msg=010d w=0000 l=00000000
msg=010f w=006e l=000001b8 8=4/6e006900 10=2/0000 20=8/0000000002000000 80=2 100=0
msg=0100 w=00e5 l=00000001
msg=010f w=4f60 l=00001800 800=2/604f 1000=8/0000000001000000
msg=0286 w=4f60 l=00000001
msg=010e w=0000 l=00000000
msg=0102 w=4f60 l=00000001
msg=0100 w=0045 l=00120001
msg=0102 w=00e9 l=00120001
```

两组连续按键逐字核对，分别是 ab 重复 250 次和 éa 重复 100 次。Command+C 再按 A 收到 0003、0061。台子送事件，没走实物键盘和 AppKit 的输入法窗口。

```text
64 plain 500 完整且同序 True
64 mix 200 完整且同序 True
32 plain 500 完整且同序 True
32 mix 200 完整且同序 True
```

用 base-nt 的 release 示例 layout_cost 量 A 键从翻译到取出消息。每轮 200 万次，每个版本各跑 3 组，每组交替跑 8 次，每次 9 轮。第一组有台子同时跑。每组中位数依次为 12.4735 → 12.399、12.515 → 12.546、12.136 → 12.0605 ns。合起来的轮数和中位数如下。波动比前后差值大，未见稳定变慢，没量实物键盘到屏幕的延迟。

```text
改前 216 12.4085
改后 216 12.3845
```

## 打印

依据两份 print.c 的 cap、merge、start、end 和 queryband，补丁 0337、0338 分开两种位数的返回值和错误码。虚拟设备照纸号顺序给尺寸，扩展纸没问到名字，以尺寸标记。以下先 64 位再 32 位。

```text
Print/merge	1 0000007a
Print/start1	1 00000000
Print/end1	1 00000057
Print/cap_02	84 0000007a
Print/merge	1 00000000
Print/start1	1 0000007a
Print/end1	1 00000000
Print/cap_02	84 deadbeef
```

余下 72、74 行可以逐项数清。

- 各 7 行涉及驱动版本、私有区长度和包含它们的结构。Windows 的 driver=1539、extra=5208 不套给自有驱动。
- EnumFormsW 各差 1 行。Windows 有 174 项，底座只有支持的 84 项，原题没有另 90 项的尺寸。
- 各 64 行来自 portrait、62 次 StartDoc 和 abort_calls。Windows 在一组空闲调用后 ResetDC 返回 0，所有样本都没启动。底座返回 1，进入样本，额外答了分带矩形。没查明原因，保留现有打印能力。整页洪泛仍会失败。
- 32 位另差 2 行。Windows 当即读不到单页和双页文件，底座都读得到。

给 print.c 加了 --reuse 和 --fresh，另记错误码、表单尺寸和可印范围，最后再读一次文件。前者沿用 DC，后者在样本开始前换新 DC。底座两种位数、两种参数都跑了，没带参数的输出和加参数前逐字节一致。以下是底座节选。

```text
Print/forms_count	84
Print/portrait_error	deadbeef
Print/portrait	1
Print/abort_calls	62
Print/later_one	pages=1 points=612.0x792.0
Print/later_two	pages=2 points=612.0x792.0
```

## 回归和限制

本目录从借来的源码编了需要的 PE 库，底座用 x86_64 dev。三份普通差异在原始文件副本上用 patch -f -p1 打过，逐个 cmp 与构建输入一致。借来的四份文件已还原。跑过 base 的 fmt、base-nt 和 base-host 的 clippy、x86_64 的 base-host 库 clippy、相关单测、keyboard_layouts 和 main_thread。没有跑会用到目录外资源的全仓检查、整套 small.sh 或整套窗口题。只取窗口题的 w_hook.h 那一组。以下计分后三列依次是相同行数、真机行数、底座输出行数。

```text
ime64 15 15 15
print64 203 275 276
imewindow64 4 4 5
wparams64 278 435 319
hook64 19 22 22
ime32 15 15 15
print32 201 275 276
imewindow32 4 4 5
wparams32 310 496 352
hook32 19 22 22
```

imewindow、wparams、hook 两种位数在同一沙盒中改前改后逐字节相同。wparams 的跨进程部分没送到，低于登记的 284、332，没有调低门槛。沙盒拒绝调优先级和跨进程放句柄，枚举键盘时还报了系统服务连接失败。程序自行继续，没提权或绕过。以下是原始输出节选。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
2026-12-27 13:13:42.584 layouts[12405:124800975] Connection Invalid error for service com.apple.hiservices-xpcservice.
底座：打印读不出 EMF 第 53 种记录
test result: ok. 30 passed; 0 failed; 0 ignored; 0 measured; 580 filtered out; finished in 0.01s
test result: ok. 66 passed; 0 failed; 0 ignored; 0 measured; 934 filtered out; finished in 0.01s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
main_thread：全过
```

ime-stage.py 用底座、ntdll 和对应位数的 ime.exe 作参数，两种位数串行跑。各有 43 条 exit 0，末两条和结束标记如下。

```text
exclude zh-CN 2 4 ime-9ptdg8y5 exit 0
tsf zh-CN 2 4 ime-vua1jlwl exit 0
通过
exclude zh-CN 2 4 ime-p5glx3eu exit 0
tsf zh-CN 2 4 ime-fz44kb11 exit 0
通过
```

## 等答案和真机试法

下表的 `tsf`、`edit`、`--reuse`、`--fresh` 已有[答案和复测](window-font-print.md)。输入法只有标记行，打印另加了分开问取消、空闲调用、RLE4 和回调时机的参数。

以下都在隔离的 Windows 桌面上分开跑 64、32 位，32 位用 i686 编译器，库同表。每次保留完整输出和退出码。

|题|链接库|复问|
|---|---|---|
|ime.c|`-limm32 -lole32 -luuid`|分别运行 `ime.exe tsf`、`ime.exe edit`。原卷都退 139，现已补齐 ITextStoreACP 方法表，编辑框单独移开焦点并销毁。edit 原来没走这张方法表，崩溃原因仍待确认。装好并选中输入法再跑一次无参数，另记输入法开关。|
|layouts.c|`-luser32`|在隔离桌面跑 `layouts.exe --isolated`，补 32 位，另用日语 106 键设置核 0411。若有一次死键返回多格的布局，另记 ToUnicodeEx 的返回值及缓冲区。|
|print.c|`-lwinspool -lgdi32 -lmsimg32 -lcomdlg32 -lole32`|分开跑 `print.exe --reuse`、`print.exe --fresh`，比较 portrait_error、start_error、form、later 和分带。仅虚拟 PDF，显式指定文件。|

Mac 上请在普通输入框用美式布局连打 ab，再按右 Option+E，松开后按 E、A，反复应只见 éa。接上中文输入法，组字、提交、取消后再打字，检查候选窗位置、有没有多字漏字和 Command+C/V。换密码框只核长度。原始输入用测试程序看按下和松开。打印只选存成 PDF，核单页和双页的方向、页数。这里没有实际操作桌面或实体设备。
