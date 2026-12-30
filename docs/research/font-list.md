# B146 列字体

## 动手以前

依据是 `tools/nt-answers/window/windows-2025.tsv` 的三行老接口和 `fullname/windows-2025.tsv`。
旧的 2302 行原件没找到。先在 a803cdb9 编 release，配随附的 DLL，用新探针另留改前清单。
后来把改前的 gdi32、dwrite 重编再跑，`w_fontlist.h`、`fullname.c`、`tools/font-probe/list.c` 的标准输出和随附的逐字一样。

64 位第 3 趟的标准错误（单位毫秒）。dw0 是新进程头一个工厂，后五次另建独立工厂。
first 是老接口第一次，old 是再列十次的平均，ex 是五次平均，face 是一百次平均。
files 是同样的 370 个文件分别只查属性、只开关、查属性加开关和映射。

```text
dw0=88.959 families=369
dw1=42.738 families=369
dw2=42.860 families=369
dw3=41.993 families=369
dw4=41.957 families=369
dw5=41.453 families=369
first=28.232 old=9.494 n=1268 ex=9.548 nex=1268
face0=0.26005 hr=00000000
face1=0.23925 hr=00000000
face2=0.08880 hr=00000000
files0=8.026 ok=370/370
files1=19.546 ok=370/370
files2=32.771 ok=370/370
```

1. 只开关一个 52.8 微秒。369 个家族和 1933 个字体面，两次清单相差 0 行。它们取决于装了哪些字体，不能和另一台机器逐字比。
2. Window/fontlist_families_all、families_arial、fonts_arial 三行全错。全列重复 810 条，按名字列 Arial 两个接口都是 34 条，真机都是 28。
3. face2 是内存里加的常规体，硬加粗再硬斜。own_made_up、own_file 的 face 两行都错，weight=400 style=0，应该是 700 和 1。found 两行的 simulations=3 已经对。
4. face1 是 Helv。made_helv 的四行里错了 otm、face，还多一行 found。真机 face 答 88985000。face0 是平常的 Arial。
5. 另一个④长家族名和印地文后来有了[答案和复测](window-font-print.md)，点阵各档的度量还待问。

## 改了哪几处

1. ADR 0254、0320。底座自己摆进 Fonts 的链接，读链接时已经认出来了，查属性不用先查两遍它是不是链接。
   打开时已经逐段禁止跟链接，就拿刚打开的目标记账，省掉再从 Fonts 解一遍。共享、只读照旧，遇到改名还拿给的路重查。
   测了独占再开和换成指到盘外的链接。没有把 DirectWrite 清单存到磁盘上。
2. Window 的三行和文档 EnumFontFamiliesW。补丁 0373 把老接口和 Ex 分开，全列每个家族一条。
   按名字列 Arial 时，每个样式后面跟真机列的六个别名。程序加、撤字体，按修改次数让全列的两份结果过期。
   只在进程里留老接口和 Ex 各一份默认字符集的全列结果，回调时锁已放开。替换表的名字只转一次小写，全角也转。
3. FullName 的两行和 DWRITE_FONT_SIMULATIONS。补丁 0374 让字体面算上硬加粗、硬斜，文件里的常规体不动。
4. FullName/made_helv 和 Wine 的 ntgdi.h。点阵按点阵报，补丁 0375 在找轮廓文件以前答 DWRITE_E_FILEFORMAT。
   Helv 的 GetTextFace 和度量里用的名字分开。

## 同机前后各十趟

两套 release 分别配改前、改后重编的 DLL，轮流先跑，32、64 位各开十对新进程。沿用同一份已经建好的测试目录。
下表单位毫秒，取十次的中位数。DirectWrite 量 GetSystemFontCollection，头一遍指新进程，磁盘缓存没清。
热的每趟先取 dw1 到 dw5 的中位数。Ex 五遍里包括头一遍。三项文件时间各自独立，不能相加。

| 量什么 | 64 位改前 | 改后 | 32 位改前 | 改后 |
| --- | ---: | ---: | ---: | ---: |
| DirectWrite 头一遍 | 105.12 | 94.702 | 110.13 | 96.282 |
| DirectWrite 热的 | 49.300 | 41.252 | 57.415 | 45.681 |
| 370 个只查属性 | 8.263 | 6.173 | 8.968 | 6.549 |
| 370 个只开关 | 22.578 | 14.476 | 22.811 | 12.617 |
| 370 个查属性、开、取大小、映射、放掉 | 36.424 | 24.416 | 38.384 | 25.492 |
| 老接口头一遍 | 32.526 | 26.358 | 34.136 | 24.460 |
| 老接口再列 | 9.8435 | 0.0395 | 9.9255 | 0.031 |
| Ex | 9.866 | 0.6485 | 9.9415 | 0.711 |
| Arial 拿字体面 | 0.25458 | 0.20554 | 0.27722 | 0.22179 |
| Helv 拿字体面 | 0.25706 | 0.00050 | 0.27102 | 0.000535 |
| 内存常规体硬粗斜 | 0.10751 | 0.10723 | 0.12266 | 0.12443 |
| 普通临时文件开关 1000 次 | 23.506 | 23.305 | 25.118 | 24.090 |

只开关一个字体文件，64 位从 61.0 微秒到 39.1，32 位从 61.7 到 34.1。普通文件和 Arial 没量到变慢。
32 位内存字体硬粗斜的中位数多了 1.77 微秒。Helv 现在直接答错码，前后做的事情不同。

64 位改后第 4 趟的原输出节选。

```text
dw0=92.924 families=369
dw1=40.441 families=369
dw2=40.720 families=369
dw3=41.578 families=369
dw4=42.412 families=369
dw5=39.675 families=369
first=22.131 old=0.039 n=458 ex=0.616 nex=1268
face0=0.18742 hr=00000000
face1=0.00046 hr=88985000
face2=0.10647 hr=00000000
files0=5.747 ok=370/370
files1=11.778 ok=370/370
files2=23.231 ok=370/370
plain=22.903 ok=1000/1000
```

## 和答案比

每趟用 cmp 比标准输出，四十份全同。369 个家族、1933 个面，列出各种语言的名字、粗细、宽窄、样式和模拟位。
这次 2302 行带 CRLF 的 SHA-256 是 `b0ff70ab41a13ba389d4c9f4be208ea519ac20212ebda68c6619c3db66ca71c8`。
没有拿不同机器的字体总数当对错的标准。

另外两份按制表符前的题名对，缺行也算。两种位数变的都是下面八项，变后都和现有真机答案一样。

- Window/fontlist 的 56 行，和真机不同的从 18 到 15。变了 families_all、families_arial、fonts_arial。
  Ex 仍列 1268 条。老接口全列从 1268 到 458，重复从 810 到 0。点名列 Arial 从 34 到 28。
- FullName 从 155 行到 154 行，和真机不同的从 20 到 15。变了 own_made_up/face、own_file/face、
  made_helv/otm、made_helv/face，去掉多出的 made_helv/found。其余差别包括字体度量、点阵字号和本机缺的字体，没改。

```text
Window/fontlist_families_all	ret=1 twice=0 | Regular:0,
FullName/made_helv/text_face	5 Helv
FullName/made_helv/otm	MS Sans Serif | MS Sans Serif |  | weight=400 italic=0
FullName/made_helv/face	88985000
FullName/own_made_up/face	00000000 weight=700 stretch=5 style=1 | 0 1 KQone | 0 1 KQone | 0 1 KQone
FullName/own_file/face	00000000 weight=700 stretch=5 style=1 | 0 1 KQone | 0 1 KQone | 0 1 KQone
```

老接口在 ANSI 回调里再列宽字版，外层叫停，内层走完。另跑了 firefox/dwface.c 的八线程题，改前改后两种位数都做完了。
底座工作区的 fmt、base-host 库的 Clippy 和字体、文件相关的单元测试通过，后者只跑了选中的 32 项。

```text
nested0 ret=0 outer=1 inner=28 ansi=28
nested1 ret=0 outer=1 inner=28 ansi=28
答 DF/threads wait=0 made=24000 failed=0 different=0 measured=1
test result: ok. 32 passed; 0 failed; 0 ignored; 0 measured; 673 filtered out; finished in 1.38s
```

还差的 Window/fontlist 项是 all、round_trip、info_names、arial_regular、arial_bold、arial_italic、
courier_new_numbers、times_numbers，还有 name 下的 MS_Sans_Serif、MS_Serif、Helv、Small_Fonts、Tms_Rmn、Terminal、Courier。
FullName 剩下的都在 segoe，五行内容不同，另外十行本机没列出来。

## 长家族名和印地文，初测

`fonts.rs` 的 Wanted 和 families_are_told_apart_by_what_fits_in_a_logfont 已记过 Server 2025 的答案。
有正好 31 个字的家族和更长的同前缀家族时，一起挑粗细。这回再问只有长名时怎么列、逐个加进来顺序有没有影响，
同样粗细时挑谁。用自己的 KQone 换名字和校验和，只给本进程装，按 39、32、31、30 个字的顺序加。
同时问别的家族有没有老别名、单独模拟粗或斜、其他点阵字体拿字体面，以及印地文回退。

改前改后在本机都只找到一个第一种语言的家族名超过 31 个 UTF-16 单元，截短后按名字能列出来，找不回的 0 个。
以 Segoe UI 起头向 DirectWrite 问「क्ष」，两种语言都一次接了三个字。另逐家用 GDI 查，有七个能拿到这三个字形，
其中六个的 GSUB、GPOS 都有 deva 或 dev2。探针看表不能证明排得对。没有开 Qt 5 的窗口，没量到警告次数和用时。
没有据此藏字体或指定另一种回退。

```text
edge/add39	1
edge/add32	1
edge/add31	1
edge/add30	1
edge/remove0	1 1
edge/remove1	1 1
edge/remove2	1 1
edge/remove3	1 1
edge/map/hi-IN/0	00000000 n=3 Noto Sans Devanagari
edge/map/en-US/0	00000000 n=3 Noto Sans Devanagari
edge/long150	Noto Sans Inscriptional Parthian n=1
edge/coverage	369/369 long=1 missing=0 hindi=7 both=6
```

## 怎么再跑

只需把新题 [fontedge.c](../../tools/nt-answers/fontedge.c) 编出的两个 exe 交给真 Windows。编译时保留同目录的
`kqone.h` 和 `glyphs/analysis-source.h`。在仓库根目录用 MinGW 编，两个 exe 分别在 Windows 的命令提示符里不带参数跑，
各把标准输出存成一份 TSV。先看四个 add 和四个 remove 都成功，再看每次列出的名字、按名字找回几条、选中了谁。
覆盖检查在二十秒后停止，coverage 的分子小于分母时这段没查完。

```sh
nice x86_64-w64-mingw32-gcc -O2 -Wall -Werror -static tools/nt-answers/fontedge.c -o fontedge64.exe -ldwrite -lgdi32
nice i686-w64-mingw32-gcc -O2 -Wall -Werror -static tools/nt-answers/fontedge.c -o fontedge32.exe -ldwrite -lgdi32
```

```bat
fontedge64.exe > fontedge64.tsv
fontedge32.exe > fontedge32.tsv
```

在 Mac 上复测，给两套底座分别配套对应的运行时，保留前几件的补丁。用同一批字体，设好
`KEAINIE_BASE_HEADLESS=1`、工作目录内新的 `KEAINIE_HOME` 和各自的 `KEAINIE_BASE_RT`。
用 `keainie-base --ntdll-start "$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll" "$exe"`。
以下探针同样用上面两种编译器，不带参数，输出和计时分开存。

| 源文件 | 链接 | 对什么 |
| --- | --- | --- |
| [list.c](../../tools/font-probe/list.c) | `-ldwrite -lgdi32 -ladvapi32` | 标准输出用 cmp 和改前比，标准错误看时间和成功数 |
| [gdi.c](../../tools/font-probe/gdi.c) | `-lgdi32` | window/windows-2025.tsv 里 Window/fontlist 开头的行，标准错误看嵌套回调 |
| [fullname.c](../../tools/nt-answers/fullname.c) | `-ldwrite -lgdi32` | fullname/windows-2025.tsv |
| [dwface.c](../../tools/nt-answers/firefox/dwface.c) | `-ldwrite` | failed 和 different 都为 0 |

三份补丁用 `patch --fuzz=0 -p1` 在改前文件的副本上试贴，和改后文件逐字比过。gdi32 沿用上一轮打印的对象和资源，
重编 text.c，dwrite 用借来的源文件和生成的接口编，两种位数都在临时运行时里换 DLL。没重编整套 Wine，没装应用，
没跑会读工作目录外运行时的全库检查，也没在真 Windows 跑新题。

沙盒不许调低优先级，nice 报错后仍启动了编译器。底座也报告不能接收别的进程送来的句柄。
这两步都停在报错处，没提权，没验证跨进程送句柄。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

## 跨进程重用系统集合资料（ADR 0348，2026-12-27）

依据、取舍和格式见 [0348](../adr/0348-dwrite-catalog.md)。这次用目录里的 Wine 源码编探针要用的 DLL，
补齐 0373、0374、0375、0394，配同一个最小运行时。没装完整 Wine，没清 Mac 的文件缓存。
用目录内的测试 HOME、KEAINIE_HOME，KEAINIE_BASE_HEADLESS=1，语言 en-US。没有打开窗口。

### 先量原路

在底座用 Instant 包住扫描、File::open、read_exact_at，dwrite 用 QueryPerformanceCounter 分段。
以下是同一趟 list.c 的头两个独立工厂，单位毫秒。映射以后取表是找目录、拿字节范围，缺页算在第一次碰它的地方。
解析扣掉取表。底座认名那行也含扫目录、去重和关闭文件。余项含 Analyze、建字体集和计时开销。
分段本身有开销，不能拿几次独立的 files0、files1、files2 相加。

| 步骤 | 64 头次 | 第二次 | 32 头次 | 第二次 |
|---|---:|---:|---:|---:|
| 底座开文件 | 7.324 | 0 | 3.981 | 0 |
| 底座读表 | 2.893 | 0 | 3.985 | 0 |
| 底座认名等 | 25.362 | 0 | 25.896 | 0 |
| 填登记键、取时间 | 3.906 | 0.010 | 3.892 | 0.021 |
| 列路径 | 0.852 | 0.488 | 0.955 | 0.576 |
| 路径排序 | 0.378 | 0.158 | 0.460 | 0.210 |
| dwrite 查属性、建文件引用 | 8.980 | 6.286 | 9.481 | 7.118 |
| 打开、映射、释放 | 17.194 | 16.678 | 18.380 | 18.268 |
| 取表 | 1.351 | 1.250 | 2.440 | 2.389 |
| 解析名字、属性、度量 | 8.109 | 5.734 | 10.736 | 8.474 |
| 归家族 | 3.762 | 3.814 | 6.254 | 6.182 |
| 模拟粗斜、换名 | 2.137 | 1.394 | 2.999 | 2.101 |
| 余项 | 2.522 | 0.801 | 2.967 | 0.947 |
| 合计 | 84.770 | 36.613 | 92.426 | 46.286 |

原路的下限取同一台机器同样的串行步骤，假定表和名字不用解析、家族不用建，第二遍光查属性建引用加开关映射就要
22.964、25.386 毫秒。若连这些都省掉，保留原来分家族、模拟和换名的下限仍是 5.208、8.283 毫秒。
因此还改了家族查找。新路最少要读完校验覆盖的 413182 字节，按面数和名字字节数做线性还原。
这不是跨机器的绝对时间下限。

计时原输出节选，十栏是登记键、路径、排序、取表、开关映射、含取表的解析、引用、家族、模拟、换名，单位微秒。
老 GDI 在六次 DirectWrite 后列。头一次底座做条目 20.261、21.005 毫秒，其中读表 1.800、1.989 毫秒。
第二次用本进程留的条目，old 是随后十次平均。

```text
fn scan( total=35579 open=7324 read=2893
39485 852 378 1351 17194 9460 8980 3762 606 1531
dw0=84.770 families=369
10 488 158 1250 16678 6984 6286 3814 417 977
dw1=36.613 families=369
first=20.542 old=0.043 n=458 ex=0.580 nex=1268
fn scan( total=33862 open=3981 read=3985
37754 955 460 2440 18380 13176 9481 6254 807 2192
dw0=92.426 families=369
21 576 210 2389 18268 10863 7118 6182 530 1571
dw1=46.286 families=369
first=21.311 old=0.030 n=458 ex=0.663 nex=1268
```

两种一次性试验各跑三趟、两种位数，末趟 dw1 到 dw5 的中位数。第一种给映射的流多拿一次引用，进程退出才回收，
16.788、20.886 毫秒。第二种在进程里留第一次解析的面和名字，用副本建集合，4.846、8.259 毫秒。
清单全部与改前相同。这两种都要每个进程先做一遍，所以最后存第二种用到的值，取消进程里那份原件。

单量 GDI，CreateCompatibleDC 之后直接两次 EnumFontFamiliesW，没先开 DirectWrite。scan 在 list_now 里面，
open 只在认文件那一处计，read 是 read_exact_at，内层报完把计数清零。列条目和分样式等占其余部分，没走 dwrite 的路径排序。
下面先 64 位再 32 位，前两行微秒，后两行是序号、条数、毫秒。

```text
fn scan( total=38866 open=8218 read=3040
fn list_now( total=67144 open=30 read=2024
0 458 67.5710
1 458 0.0797
fn scan( total=34294 open=4465 read=3001
fn list_now( total=59146 open=21 read=2065
0 458 59.5294
1 458 0.0732
```

### 最后一轮，两份 release 各配对应的 DLL

[起步探针](../../tools/font-probe/start.c) 用 MinGW -O2 -static -ldwrite。每次新进程，先各预跑两次。
one、two 给一个、两个参数，量一次、两次独立工厂。noop 同一 exe 不给参数。empty 只编一个直接返回 0 的 main。
父进程在启动前到 wait4 返回量实耗，用 ru_maxrss 除 1048576 得到峰值 MiB。取九个进程的中位数。
十进程是连开十个再等，全批从第一个起到最后一个结束，单项先取十个进程的中位数，再取五批中位数。
没有清文件缓存。每进程增量是 one 减 noop 的峰值差，含分配器和共享页，不是私有脏页。

| 项目（毫秒，另标的除外） | 64 改前 | 64 改后 | 32 改前 | 32 改后 |
|---|---:|---:|---:|---:|
| 新进程第一次，已有目录 | 89.980 | 5.514 | 93.217 | 6.205 |
| 同进程第二个工厂 | 38.546 | 2.586 | 43.174 | 3.308 |
| 十进程同时，单个第一次 | 186.485 | 6.508 | 194.684 | 7.463 |
| 十进程整批实耗 | 542.495 | 375.032 | 591.709 | 363.284 |
| 每进程峰值增量（MiB） | 4.953 | 1.426 | 4.515 | 0.949 |
| 不用字体的空程序实耗 | 138.992 | 123.604 | 142.680 | 136.838 |
| 单独 GDI 初列，五次中位数 | 59.229 | 59.344 | 58.998 | 59.115 |
| 单独 GDI 再列 | 0.071 | 0.069 | 0.068 | 0.071 |
| DirectWrite 之后才初列 GDI | 24.020 | 59.903 | 23.350 | 60.885 |

空程序两次有波动，不能归功于字体改动。先用 DirectWrite 再调 GDI 的程序，原来第一趟已把 GDI 的表认完，
现在推迟到 GDI 自己用到才认。这条路不能把 DirectWrite 省的时间全算作程序节省的时间。

父进程输出。末两列或三列依次是整批毫秒、单进程峰值 MiB，后面有列集合的再跟每次的毫秒。

```text
baseline 64 empty 1 9 138.992 17.012
baseline 64 noop 1 9 136.524 17.02
baseline 64 one 1 9 252.505 21.973 89.98
baseline 64 two 1 9 268.604 21.84 86.689 38.546
baseline 64 one 10 5 542.495 22.344 186.485
baseline 32 empty 1 9 142.68 18.57
baseline 32 noop 1 9 150.273 18.559
baseline 32 one 1 9 247.857 23.074 93.217
baseline 32 two 1 9 289.335 22.895 92.064 43.174
baseline 32 one 10 5 591.709 23.514 194.684
final 64 empty 1 9 123.604 16.98
final 64 noop 1 9 135.71 17.133
final 64 one 1 9 141.099 18.559 5.514
final 64 two 1 9 147.052 18.922 5.477 2.586
final 64 one 10 5 375.032 19.037 6.508
final 32 empty 1 9 136.838 18.469
final 32 noop 1 9 148.267 18.473
final 32 one 1 9 155.203 19.422 6.205
final 32 two 1 9 159.517 19.965 6.145 3.308
final 32 one 10 5 363.284 20.029 7.463
```

### 没有目录和出错时

每次先把目录移开，list.c 各跑三趟。头次包含扫描、建集合和发表，64 位 100.332、32 位 89.004 毫秒，
这一步没到个位数。十进程一起从零做三批，64、32 位单进程第一次分别 191.389、200.858 毫秒，
整批 538.752、577.596 毫秒。没有串行等待，可能重复做。以下是每次都 cmp 过清单的另一组输出。
race 是 64 和 32 位同时头一回，source 改来源，damage 改正文，cut 截短，后三项都核对了重写的字节与原来一致。
cannot replace 用同名目录让原子替换失败，没实际挂只读卷。

```text
cold 64 [100.332, 2.793, 2.552, 2.621, 2.515, 2.683]
cold 32 [89.004, 3.079, 3.256, 3.321, 3.044, 3.295]
race [94.83, 2.869] [98.111, 3.3]
size 413182
source [92.185, 3.283]
damage [90.627, 3.373]
cut [90.763, 3.106]
cannot replace 64 [85.861, 36.305]
cannot replace 32 [117.386, 43.49]
recovered [5.758, 2.717]
```

每份 list.c 标准输出 2302 行，含 CRLF，SHA-256 仍是
`b0ff70ab41a13ba389d4c9f4be208ea519ac20212ebda68c6619c3db66ca71c8`。
两种位数的 gdi.c、fullname.c、fontedge.c 也逐字比过，四次私有文件添加和移除都成功。
用目录内的 HOME，在同一工厂保留旧集合，往 Library/Fonts 加入和撤走 KQone，再用 TRUE 查更新。
没有改 Mac 系统卷或实际用户目录。GDI 原有的进程内安装表仍不热换，私有和内存字体沿用原来的增删规则。
[乱改探针](../../tools/font-probe/catalog.c) 同起步探针编，必须在独立测试环境给 --scratch 跑。
截断、改坏个数或长度、随机翻位，再通过底座写入口重算校验。每边 128 轮，其中 90 次还原原件，
其余 38 次结构仍可读，不保证能识别蓄意改成另一个有效值的资料。Rust 还单测了重新盖章的换名单。

```text
64 b'step=0 count=369 found=0\r\n'
64 b'step=1 count=370 found=1\r\n'
64 b'step=2 count=369 found=0\r\n'
exit 0
32 b'step=0 count=369 found=0\r\n'
32 b'step=1 count=370 found=1\r\n'
32 b'step=2 count=369 found=0\r\n'
exit 0
result=0 bytes=407018 rounds=128 rebuilt=90 families=369
result=0 bytes=407018 rounds=128 rebuilt=90 families=369
答 DF/threads wait=0 made=24000 failed=0 different=0 measured=0
答 DF/threads wait=0 made=24000 failed=0 different=0 measured=1
test result: ok. 32 passed; 0 failed; 0 ignored; 0 measured; 738 filtered out; finished in 1.32s
```

底座 fmt、x86_64 的 base-host 库 Clippy 和 fonts:: 测试通过。0415 用 patch --fuzz=0 贴到原件，逐个 cmp。
全库检查会读目录外的运行时，没跑。沙盒不许调低优先级，nice 仍启动了编译器。跨进程送句柄不可用。
这次只编了用得到的 DLL，没编 FreeType 的 unix 一侧。dwface 的 measured 在 64 位改前改后都是 0，
32 位都是 1，不能拿这个结果证明两边度量和绘制都对。没有在真 Windows 上复测。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
底座不认得这个 unix 库：0x0（第一次是 3 号调用）
```

本地暂存时沙盒拒绝创建索引锁，停在这一步，未提交。错误末段如下。

```text
.git/index.lock': Operation not permitted
```
