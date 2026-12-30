# 0293 键盘布局（美式）和按线程号等提醒

- 状态：已采纳
- 日期：2026-12-15
- 相关：[0258](0258-dispatch-and-translate.md)（TranslateMessage 换字）、[0268](0268-precise-timed-waits.md)（每条线程一个 kqueue 等）、
  [0272](0272-mac-events-into-the-input-pipeline.md)（Mac 的真键盘鼠标）、[0291](0291-first-real-game-displays-and-masked-dibs.md)、
  [0292](0292-waitable-timers.md)（真游戏甲的前两轮）

## 背景

这一组第三轮，真游戏甲（SDL3 的小游戏合集）的窗口模式。上一轮以后甲还说「还没做」的里有两块成片的：

- **键盘布局**：甲开头问一遍 `NtUserMapVirtualKeyEx`、`NtUserToUnicodeEx`（30 秒 506 次、457 次，SDL 拿它们把每个扫描码和虚拟键对一遍、给键起名字），
  之后每帧问 `NtUserGetKeyboardLayout`。底座都答还没做（C0000002）；`MapVirtualKeyEx` 答的是个数，程序把 C0000002 当成一个虚拟键用，按键会对不上。
- **按线程号等提醒**：`NtWaitForAlertByThreadId`、`NtAlertThreadByThreadId`。借来的 ntdll（Wine 的 PE 那一半）的 `RtlWaitOnAddress` 用这两个，
  SRW 锁、条件变量、`WaitOnAddress` 争用时都走它；底座没做时等的一方马上回来，锁争用变成空转。

题库里这两类都还没有。

## 先出题

- `tools/nt-answers/w_keyboard.h`（窗口题，键 `kb_`）推了两版：第一版 109 道，第二版 125 道。第一版把键名原样打，名字里的 Tab 把一行拆开、
  Esc 被转成 `^[`；第二版 0x20 以下、0x7E 以上的字打成 `\uXXXX`，再补不分左右的位（几个键）、Ctrl+Shift 的几个、有消息队列的别的线程的布局。
  两版各两遍，Server 2022、2025 四份一字不差。跑题的两台都是英语（美国）布局，只在这一种布局下比。
- `tools/nt-answers/q_alert.h`（整卷，前缀 `AlertByThreadId/`、`WaitOnAddress/`、`SrwCondition/`，`probe.exe only Alert` 单问）22 道，
  两版各两遍，2022、2025 和 64 位、32 位八份一字不差。第一版「没提醒等 10 毫秒」量的时间下限在 2022 上一次不到 5 毫秒（时钟精度跟着机器走），
  第二版只看没等太久。这两个调用没有公开文档，参数照 Wine 的 winternl.h 当线索，答什么照真 Windows。

看出来的规矩：

- **布局**：`GetKeyboardLayout(0)` 和按自己的线程号问都是 0x04090409；别的线程有消息队列的（`PeekMessage` 过）也是，没有的答 0，没有这条线程答 0。
  `GetKeyboardLayoutNameW` 答 `00000409`；列表只有一个。
- **MapVirtualKeyEx** 五种换法：0 虚拟键到扫描码（去掉 E0；暂停键答 0）、1 扫描码到虚拟键（Shift、Ctrl、Alt 不分左右；小键盘答 Num Lock 关着时的开头、上、翻页……；
  0x80 以上没有）、2 虚拟键到字（字母大写，VK_CANCEL 是 3）、3 扫描码到分左右的虚拟键、4 虚拟键到带前缀的扫描码（Win 键、小键盘的 `/`、右 Ctrl、右 Alt、
  浏览器和媒体键带 E0，暂停键 E11D；**翻页、方向、插入、删除、截屏不带 E0**，答小键盘上那个和 Sys Req）。别的换法、不认识的布局答 0，布局给 0 是这条线程的。
  这里的扫描码表和真按键消息里带的（方向键是扩展键）不是一张。
- **ToUnicodeEx**：看的是不分左右的 VK_SHIFT 这些（只按着 VK_LSHIFT 不算）；Shift 和 Caps Lock 只有一个时字母大写；Alt 不改什么字，Ctrl+Alt 不出字；
  Ctrl 出控制字符：字母按不按 Shift 都是 1～26，别的键 Ctrl 和 Ctrl+Shift 是两套（Ctrl：`[` `\` `]`、回车 10、退格 127、空格 32；Ctrl+Shift：2 是 NUL、
  6 是 30、`-` 是 31）；小键盘的数字键出数字。扫描码最高位（松开）不出字。出字的写字、地方够再写一个 0、答 1；不出字的写一个 0、答 0，
  缓冲区是 0 个字时也写这一个 0；只放得下一个字时不写 0。
- **GetKeyNameTextW**：普通的和扩展的各一张名字表（`Esc`、`Num 7`、`Right Shift`、`Num Enter`、`Right Ctrl`、`Prnt Scrn`、扩展的 0x54 是 `<00>`……），
  表里没有的，名字是这个扫描码（不看扩展位）的键出的字（字母大写；扩展的 0x01 是 Esc 的字 0x1B、0x0F 是 Tab）。不分左右的位只把右 Shift 当左 Shift、
  右 Ctrl、右 Alt 当左边的，Home、Num Enter、Num / 不变。名字截到放得下的字数减一再写 0；一个字的名字只放得下一个字时不写 0；放 0 个字什么也不写。
- **VkKeyScanExW**：先找不用按别的键的，再 Shift、Ctrl、Ctrl+Shift；回车先于 Ctrl+J（`\n` 是 Ctrl+回车）、NUL 是 Ctrl+Shift+2；小键盘的键不算（`+` 是 Shift+=）。
- **按线程号等提醒**：每条线程一个标志。提醒自己再等马上答 STATUS_ALERTED（0x101）；提醒两次只记一次；没提醒到时间答超时；地址只是个记号（空的、别的都行）；
  线程号不对、0、线程结束了答 STATUS_INVALID_CID；超时读不了 C0000005；别的线程一直等，提醒它就醒；等以前就提醒了的马上回来；
  可提醒的 `SleepEx` 不收这种提醒，标志留着。`WaitOnAddress`、SRW 锁两条线程抢 20 万次、条件变量都照文档。

## 决定

- 纯算法 `base_nt::layout`：五种换法的表、按着哪些键出什么字、键名、`VkKeyScan`，每一项照真 Windows 的答案。`TranslateMessage` 换字也改用同一张表
  （以前自己一张，小键盘数字不出字、Ctrl+空格不出字，和 ToUnicodeEx 不一样）。现在只有美式布局；别的布局以后照布局换表。
- 宿主新文件 `calls/layout.rs` 接 `NtUserGetKeyboardLayout`、`NtUserGetKeyboardLayoutList`、`NtUserGetKeyboardLayoutName`、`NtUserMapVirtualKeyEx`、
  `NtUserToUnicodeEx`、`NtUserGetKeyNameText`、`NtUserVkKeyScanEx`。别的线程有没有消息队列看底座的队列表（取过消息、建过窗口的才有）。
- 纯算法 `base_nt::alert`：每条线程（`Thread`）一个提醒标志。提醒只叫醒被提醒的那一条（它自己的 kqueue，ADR 0268），不像触发事件那样叫醒所有等着的，
  锁争用很密时省下别的线程的空醒；等的一方先登记自己的睡法再看标志，提醒的一方先立标志再看登记了没有，中间各一道 SeqCst 栅栏。
  线程建好时登记进按线程号找的表（弱引用），结束了的找不到。宿主新文件 `calls/alert.rs` 接三个调用（另加 `NtAlertMultipleThreadByThreadId`，
  借来的 ntdll 的 `WakeByAddressAll` 用它，没出题，照单个的答）。

## 检查

- 先写测试：`base_nt::layout` 9 个（五种换法、两张表彼此对得上、按着的键、写缓冲区、键名、VkKeyScan），`base_nt::alert` 2 个；
  宿主 `tests/keyboard_layouts.rs` 3 个、`tests/alerts.rs` 3 个（装上底座真用的 kqueue 睡法，两条路都测）。
  故意让布局句柄什么都认、提醒不放倒标志、提醒不叫醒，测试都抓到了（第一次不叫醒时测试等到 5 秒超时也算过了，加了「2 秒内醒」）。
- 甲（带 `--features trace` 编，不开窗口 20 秒）：键盘、提醒这几个不再说还没做，`GetKeyboardLayout` 约 960 次、`ToUnicodeEx` 457 次，每秒 58 帧不变。
  开 Mac 窗口、照 Mac 输入题的做法放 3 个假按键（空格、上、Z）：6 条按键消息都到了甲的消息循环，`TranslateMessage` 答 1；窗口模式每秒约 58 帧。
- 分数、性能见下面「结果」。

## 结果

- 整卷 2141 / 2203 → 2163 / 2225（新对 22 道，没有新错），按调用 66 / 78 → 69 / 81。整卷的记分脚本 `compare.awk` 只认登记过的前缀，
  这三个前缀（`AlertByThreadId/`、`WaitOnAddress/`、`SrwCondition/`）这一轮登记上（第一次跑整轮检查时漏了：新对 22 道，总数却没变）。
- 窗口 753 / 874 → 878 / 999（新对 125 道，没有新错）；三角形 12 / 12、小游戏 47 / 47、Mac 输入 81 / 81、管道 20 / 20、真程序 46 / 47、
  经运行时 ntdll 的测试 7 / 7 不变；棘轮过；底座测试、clippy 两种架构都过。
- 性能（`pair.py` 成对 16 轮，对上一轮最终版）：默认编法下编号不存在 1.014、等已触发的事件 1.057（新的快 1 轮）、触发事件 1.021、读性能计数器 0.961。
  等已触发的事件这条路上的代码一行没动；排布对照（上一轮的代码在名字表里多一项空名字）1.017，新的重量 1.047、1.059。
  把 `wait_for_change` 里换成调 `this_sleeper` 的那一处恢复原样再量，还是 1.059，不是它。
  再编一对新旧都「所有函数按 64 字节对齐」（`-C llvm-args=-align-all-functions=6`）的：等已触发的事件 0.988（新的快 11 轮）、触发事件 0.973、
  编号不存在 1.016、读性能计数器 1.077（默认编法下它是 0.961）。差别跟着函数位置翻来翻去，判为排布，不退回。

## 没做的

- 别的键盘布局（法式、德式这些）、死键、右 Alt 上的字；`ActivateKeyboardLayout`、`LoadKeyboardLayout`。Mac 那边按用户的输入源换布局（`UCKeyTranslate`）。
- `NtAlertMultipleThreadByThreadId` 没出题（照单个的答）；提醒只在本进程里找线程号。
- 甲剩的「还没做」：显示设备（`EnumDisplayDevices`、`QueryDisplayConfig`）、原始输入设备、图案画刷、剪贴板序号、`NtSetThreadExecutionState`、默认区域设置。

## 后来

- 2026-12-15：提交以后 main 上的 answers 运行 49636740342 第一次失败：Server 2025 的 64 位出题程序第一遍答完，第二遍退出码 C0000005；
  2022、32 位没事，重跑那个作业通过。以前 main 上每次都过，答题分支上同样的题跑了十几遍也没崩，最像是这一轮的 `q_alert.h` 偶尔出事，
  可工作流只打第一遍的答案，看不到第二遍停在哪。改了 `.github/workflows/answers.yml`：哪一遍崩了（或超时），把那一遍的最后 8 行也打出来。
  记进困难地图，再碰上先看停在哪道题。
