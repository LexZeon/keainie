# 夜间合树后怎么验（B251）

依据 fixtree 的 116 组未过项、[小题登记表](../../tools/nt-answers/small.txt)和合树到 a7a7959ec 为止的 181 份夜报。另有一份 [Windows 问题单](questions-for-windows.md)。表中编号指夜报文件名，重收的以最后一份为准。程序只执行[清单中的命令](../../tools/night-verify.py)，不会执行 Markdown、删除旧目录或重打补丁。

## 跑法

在短路径、配好本轮 **rt/** 的 Apple 芯片 Mac 验收副本根目录依次跑。需要两套 MinGW、项目的 Rust 双目标和本地依赖、timeout、Python 3.9 以上。服务同进程题、回环解码、打印预览另用配套的 wine/src 和 wine/build。网页另备 Node 和公开 SDK 的 cx-things/WebView2.idl、同目录 WebView2.h。整套检查还用 Swift、ShellCheck、actionlint、cargo-deny 和本地公告库。缺件会报错，脚本不补装。

~~~sh
tools/night-verify.sh cross
tools/night-verify.sh gpu
tools/night-verify.sh web
tools/night-verify.sh check
~~~

也可把参数写成跨进程、真显卡、网页真引擎、整套检查。各组独立，组内两路，240 秒含编译。跨进程和显卡组中小题最多同时两份，跑完帮另一路跑专项。检查组串行编 Rust 和 Swift，另一路跑脚本。单项失败继续，整组到时余项报未运行。只打印失败项和汇总。当前 cross 71、gpu 25、web 5、check 34 项。总数按表中的脚本、批次或专项计，同一项内有一份不合格就算这项未过。全过退出 0，未过退出 1，参数不对退出 2。可先跑 `tools/night-verify.sh --self-test`。

每次在 target-cx 新建临时目录。测试用无窗口单屏、虚拟打印、自己的回收目录和打开替身。命名板另起名字。服务和续装沿用本项的短临时目录，网页的测试家也放在本项内。只清本轮目录，保留 Cargo 缓存。网络题用本机回环和临时证书。Unix 套接字路径受 103 字节限制，过深可能开不了进程间服务。预备种子要另复制 rt/lib，按 target-cx 和库目录合计小于 1600 MiB 预留临时盘与并行题空间，放不下就把这项报未过，不清旧缓存。旧 rt 的 DLL 不随 Rust 构建更新，尤其注意 ws2_32、msi、shell32、taskschd、d2d1、prntvpt、windowscodecs 和 wmphoto。

## 改动与验收命令

下表命令栏省去共同的 `tools/night-verify.sh`。a002 表示 self-a-002，重 d027 表示 re-self-d-027。小题按源文件展开登记表里的全部位数、编法和参数，按题名及门槛核对份数，非零退出、编译或收尾失败、缺卷和低分都报错。原卷有少数已知差异，达底不能推断已与 Windows 完全相同。

| 夜报和改动 | 命令 | 判什么 |
|---|---|---|
| fixtree，docsync，d065 合树 | cross、gpu、check | fixtree 的 62 个源文件中显卡 7 个，跨进程等 54 个，watched 另跑双位数。xgone 各 22 行。显卡组另验 check-base 的 Metal 三题，没设备算未过。交接、索引、兼容表随 Rust 测试 |
| hands、cursor、multi，a001、003、011、012、015、017、019、020，salvage-a-3 | cross、check | hands.py、keydrag、captionmore、placement、dailyplace、edit/caret、光标子进程、multi.py 模拟混合屏和恢复，窗口相关单测 |
| hangs、msgspeed，a002、005～008、010、013、014、018、022、023、027 | cross、check | hangs --far 分禁用和直接销毁，查无响应、醒来后销毁及 END，events、hidpi、postdrop、msgall、taskpaint，farchild 底为 0 改逐行核对，键鼠 33 行，计时器和消息队列单测 |
| a004、009、016、024～026，keys，salvage-a-4 | cross、check | ctlbytes 另对 MDIClient，ansimap、menuedge、layouts 只读默认布局，langtype、langfmt、XAML 类和边界两种位数，菜单和控件单测。补题不据此判真机结果 |
| firsthour4、salvage-a-1、salvage-b-1～3 及两次重收 b1、salvage-c-1 及重收，d066、067、070、071、077 | cross、check | panels-pe.py 用选择替身，drag-receipt、drag-formats 用 Foundation 替身，剪贴板、固定盘符、盘根冲突、RTF 走宿主回归。named_board 另跑两架构 |
| webmore、salvage-a-1、salvage-b-1、salvage-c-1 及重收 | web | webview.py --real 先核 SDK、启动成本和替身，再验两个 WKWebView 本地页及子窗截图。再问设置项、每一样请求和静态加载器（webview-more.py，两种位数）。另跑接口分档、JS 消息和保存状态 |
| d2dgeom、fxthree | gpu | 64、32 位各验 d2daa、dash、geomdraw、draw、round2、props。沿用 d2dscore，geomdraw 须 19 行。另核三卷像素容差。range 和 round3 暂只验硬件上下文和 END |
| printlast、anim | gpu | print2d 各 163 行，print-preview.sh 比状态和 PDF，uianim.sh 比稳定字段、计时器事件和第二卷次序 |
| wicleft，b006、009、017、025、026 | cross、gpu | wic、wic2 登记分数，wicleft.sh 双位数测隔行、错误流、大图和随机输入 |
| gdispeed，b001、002、004、005、007、008、010～016、018～024、027，salvage-a-3 | cross、gpu、check | chromium/xdraw、shape、ncclip、updateclip、reshape、gdipalpha。另验 GDI+ 像素和透明度、画刷 35 行及裁剪路径 54 行。[缩图](blt-shrink.md)逐字节对两份 345600 字节图。位图、字体和 GDI 走 Rust 回归 |
| net、d090 | cross、check | net-loop.py --loop --tls、fixtree 网络卷、notconn，entry 两种位数各收 48 行、比有依据的 12 行。adapters、net 走宿主回归 |
| services、c009 | cross | services.sh 同进程题与 --process 分开，验任务写入、登记触发、服务依赖和重启。service、service_many 另计分 |
| installs、c004、008、012 | cross | installs.sh 对照 M10 的修复、回滚、范围、条件和快捷方式，--process 比续装、首开、再开 |
| c007、011、013、015 和重收，d079、083 和重收、087，salvage-a-1、b-1、c-1 | cross、check | restart.c 两种位数，登记失败、旧表硬链接、缺盘、换根、重新登记、进度本占名和并发接手。[留底重名](reboot-aside.md)先撤盘表再跨位数接手。登记失败另跑通知单测 |
| files、c002、005、010、016、017、023，d001、004、015、017、028、030、031、033 和重收、034、035、043、061、063、064、068、069、072、073、080、081、085、089 | cross、check | fclasses、deleting、linkroot、rename、swap、posix、random、race。Share 46 行、ShareMore 20 行、Dispose 18 行、Eof 与 Capacity 48 行。[目录续读](listing-raw.md)各比 15 行，find 七组各七轮，files verify 三档各万件，normalized 查名与收尾，imagedel 两份各 63 行互比 |
| salvage-a-2、b-1～3、c-1、c-3 及重收，d022、重 d060 | cross、check | keep-close 同进程对继承、corners、handed、save 原卷和 --many、--moved。replace.py 的同进程 92 行、跨进程增加 48 题，另查万件替换。[预备种子](prepare-seed.md)正常、重复、截短、修复和拼包五盘比内容和进程数。trash.mk batch 只验临时回收目录 |
| d009、075、076、082、084、088，salvage-a-3、b-2、c-4 | cross、check | watched 两种位数逐行比同一份 27 行答卷。watchlink 各四轮收尾。FSEvents、改名配对、重建、通知和队列单测 |
| c001、003、006、014、018、019、021、022，d007、011、重 d012、013、020、024、026、重 d027、038、041、045、047、049、053、055、058、重 d060、091、092 及重收 | cross、check | regshare 两份各 48 行。q_registry 67 行含查键与列举 18 行，32 位仅放行原有 class_7 差异。另验 reglink、wowreg、wowmark、hkcr、dupkey。dupview 九个父子视图比名字，keycreate 三处比权限，controlset 九行互比。[最长值](value-max.md)按写、缩、删核对四行，[短缓冲](regsize.md)查两份 END。运行时登记、键监看、账本重开和视图单测 |
| c020、d018、062 及重收，salvage-c-4 | cross、check | pipes 登记分数和配额 6 行、pipes.sh，pipemode、coninherit、conopen、stdgui、stdinherit，控制台和管道单测 |
| d074、078、086，salvage-a-2 | cross、check | leave-states 的存盘帮手、晚开窗各两格，核对 DONE。[env stop](env-stop.md) 拒绝退出后写满 40 行再停，[发送中退出](leave-send.md) 两位数各五种收尾。进程表替身、download 和 addons 回环同包与续传 |
| askpack、sysmsg、fixtree、docsync | check | 题包自测、界面文字、交接链接与兼容表。不开 Windows 答题机，未审 HRESULT 含义 |

## 不能靠这四条命令验的部分

- **没有自动判据**。salvage-b-4 和各夜报指向的[待答题](questions-for-windows.md)要真 Windows。包括 dupview、映像占用、目录共享、硬链接、注册表视图、控制台、键盘、菜单时序、XAML、D2D 新效果和 270 个 HRESULT。重 d012 原索引缺件。双位数互比只能发现差异。
- **要人或专用设备**。访达拖入和面板、输入法和键盘布局切换、实屏多屏与唤醒、真实浏览器下载、真实打印、回收与恢复、声音、代理、网络卷、外接盘、断电、真实软件启动和桌面卡顿均不自动验。Web 组不会访问外站。也不运行桌面终端下载、旧报告的清理或重打补丁命令。
- **有独立复测，尚未纳入**。冷启动 coldstart、gdispeed 和各 self 的新旧版计时、内存比较，用原研究页的两版产物另测。[跨卷](cross-volume.md)仅跑单卷替身，网络卷、挂载盘、沙盒外强停和真实掉电另验。表中相应行只覆盖所列回归。
- **整套检查的范围**。check 按 fixtree 分包，跑双架构两个工作区的格式、Clippy、默认单测和集成、命名板、离线依赖审查、脚本自测、Swift、语言与工具检查。用 scripts/check.sh --static 跑全库脚本和 ADR 检查。排除真窗口 mac_window、400 线程、挂载映像、用 pgrep 找号的假游戏和空闲自测。忽略项只取登记失败通知和 runtime_registry。文档测试、底座外部库构建和媒体部分仍要在独立验收机按项目流程检查。

## 本次工作树的离线结果

- 两套工作区 fmt、双架构 clippy 全部过。交接初报 `{"B139": [49, 50]}`，去掉前行，留下多一笔 region-pair 的后行。交接与兼容表各架构 9+2 过，base-pe 各 5+7+3 过、2 忽略。登记失败通知每架构 1 过，runtime_registry 忽略项分别过 2、3。Swift 自测整批退出 0。
- `tools/night-verify.sh --self-test` 对照 62 个源文件和 198 组小题，检查少卷、多卷、低分、错码、编译或运行失败、错误收尾、异常退出、调度和目录清理。另做 C 探针编译和判卷自比。新增三题各两种位数编过，目录原卷各 15 行。模拟五轮预备和万件替换输出，未执行底座上的 Windows 程序。本树 target-cx 已有约 1.77 GiB，rt/lib 约 483 MiB，未复制整份库。真实超时杀进程未试。
- `web 共 4 项，过 3，未过 1`。本地缺 WebView2.idl 和 WebView2.h。只验了接口分档、JS 和保存状态。
- 离线初测 18 项，15 过，清理检查 `未清理 []`。原树 tools/milestones/M10-install.sh 在第 554、664 行报 SC2046，在 898～956 行报 SC2178、SC2128。scripts/test-install.sh 读不到预期的芯片结果，报「install.sh 自测有 14 项失败」。均保留为未过，未改旧题和安装器。tools/milestones/idle-test.sh 报「它的孩子也停了：要 ，是 还在」，事后查到 idle.sh 用 pgrep 找子进程，移出验收清单。假游戏自测也有同一问题，未跑。
