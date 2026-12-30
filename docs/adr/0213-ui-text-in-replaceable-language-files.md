# ADR 0213：界面文字放进可替换的语言文件

- 状态：已采用（文件格式见「后来」）
- 日期：2026-12-13
- 靠的是：用户的话「界面记得多语言可替换。」（2026-12-13）

## 背景
- 现在界面上的字都直接写在代码里，而且只有中文：Mac App（`apps/macos/*.swift`）约 94 处，
  CLI 给人看的输出（`crates/keainie/src/*.rs`，`open.rs`、`main.rs`、`mcp.rs`、`diagnose.rs`、`doctor.rs` 几个文件就有 500 多处）。
- 长期目标是给普通用户用的「有界面的 Windows 系统」，用户不只说中文。字写死在代码里越久越难搬。

## 决定
1. **范围**：给用户看的字。包括 Mac App、CLI 给人读的输出、以后的「Windows 桌面」界面。
   不包括开发用的日志（`KEAINIE_BASE_VERBOSE` 这类）、文档、ADR、提交说明、测试。
   Windows 程序自己显示什么语言，是环境的设置（Wine 的语言和区域），不归这条管。
2. **字和代码分开**：每种语言一个文件，里面是「键 → 这句话」，代码里只写键。中文是原文，也是找不到时的退路；第一个别的语言是英文。
3. **可替换**：语言文件是纯文本、格式公开，不用重新编译就能改、能加新语言。
   - App 用苹果公开的本地化做法（包里的 `<语言>.lproj`），macOS 按系统的首选语言挑；
   - 另外认一个用户自己的语言文件夹（App 包签了名，不能改包里的东西）：放进去的文件覆盖或者新加一种语言；
   - CLI 和 App 尽量共用同一套语言文件，免得一句话翻两遍。具体格式在第一轮做的时候定，写进本篇「后来」。
4. **给机器读的不靠字**：App 读 CLI 的结果只走 `--json` 里的字段和代号，不去认中文句子。这样换语言不会把 App 弄坏。
5. **怎么搬**：从现在起，新写或者改到的界面文字都走语言文件（这一层建好以后）。旧的分批搬：先 App（字少），再按命令搬 CLI。
   搬完一块，就在 `scripts/check.sh` 里加一步检查，那块代码里再出现写死的中文句子就不通过，免得退回去。

## 后果
- 第一轮（主线轮）：在 App 里把这一层建出来、定好格式，把 App 的字搬过去，加上英文。BACKLOG B116。
- 翻译质量：英文先由开发这边写，用户或者别人以后可以直接改语言文件；不用机器翻译直接上线。
- 以后有「Windows 桌面」界面时，从第一天起就用同一套语言文件。

## 后来
- 2026-12-13 第一轮（主线轮）定了格式，建好了 App 这一层（`apps/macos/Texts.swift`）：
  - **格式**：苹果公开的 `.strings`（`"键" = "这句话";`，能写注释，`plutil -lint` 能查）。仓库里放在 `locales/<语言>.lproj/Localizable.strings`，
    构建时整个复制进 `Keainie.app/Contents/Resources/`。以后 CLI 读同一份（Rust 里解析这种格式的一小部分就够）。
  - **用户自己的**：`~/.keainie/languages/<语言>.strings`，同一个键盖过包里的，也能新加一种语言，不用重新编译、不碰签了名的 App 包。
    只认中文原文里有的键；占位符和原文对不上（多了、少了、用了 `%d` 这种）的那句不用、退回包里的，坏文件不会把界面弄崩。
  - **占位符**只有 `%@` 和带编号的 `%1$@`（译文可以换顺序），`%%` 是一个百分号；参数都是字。替换是自己写的，不经 `String(format:)`。
  - **挑语言**：照系统的首选语言（系统设置里也能给 Keainie 单独选，Info.plist 写了 `CFBundleLocalizations`），去掉地区、文字再找（`en-GB` → `en`）；
    中文的（包括繁体，还没有繁体文件）都退到简体；一个都对不上时用英文（比中文更多人看得懂），没有英文才用中文。
    某一句这种语言没有，退回中文；中文也没有就显示键本身。
  - **测试和改翻译**：`KEAINIE_LOCALES=<文件夹>` 只读那个文件夹（不读用户的），`KEAINIE_LANGUAGE=<语言>` 不看系统。
  - **防退回**：没有单独加 check.sh 的一步，放在 Swift 测试 `language-files` 里（check.sh 会跑）：英文和中文的键、占位符要一样，
    代码里 `tr("…")` 用到的键中文文件里要有，搬过的文件（测试里的 `moved` 名单）里不能再有写死的中文字串。
  - 第一批搬了 `DiagnoseReport.swift`、`LauncherScale.swift`、`OpenWith.swift`（7 个键）；`main.swift` 的 83 处下一个主线轮搬，
    之后是 Info.plist 里的文件类型名（`InfoPlist.strings`）和 CLI。
- 2026-12-13 第二轮（主线轮）：
  - **收了 Codex T-235 审出来的 7 处**（C-036 定的，代码自己写，先加的 9 道检查先失败）：
    占位符按编号和**次数**比（原文用一次的参数，译文多用一次也不用）；编号只认紧跟的十进制数字（`%+1$@` 不认）；
    语言名不分大小写、`_` 和 `-` 一样，同一种语言的几张表按原名排好再合，用户的盖过包里的（`EN.strings` 只盖它有的那几句，`en_GB` 对得上 `en-GB`）；
    全是空白的译文不用；过滤完一句都不剩的语言不参加挑语言（坏的 `en-GB` 不再挡住英文）。
  - **搬了 `main.swift` 的一批**：常用按钮（好、取消、打开、生成诊断报告…）、装好以后的提示、诊断报告、说明窗口、用 Windows 程序打开文件那几步，24 个键加英文。
    英文按钮挑了短的写法，放得进原来按钮的宽度。`main.swift` 里写死的中文从 83 处剩 52 处（启动设置窗口、导入注册表、跑程序的输出），下一个主线轮搬完。
  - 先记着：确认框里程序名、环境名这些关键事实不跟着语言文件走（BACKLOG B118）。
- 2026-12-13 第三轮（主线轮）：**`main.swift` 搬完了**。剩下的 52 处（跑程序窗口的输出、启动设置窗口、打开下载来的程序、导入 .reg 文件）
  搬成 54 个键，都配了英文；中文和原来一字不差（预览对过）。`main.swift` 进了测试的「搬过的文件」，再写死中文就拦住（故意写回一句试过）。
  唯一留下的「错误：」是认 keainie 命令行报错的开头，用户看不到，行尾写明「// 不是界面文字」，测试认这个记号。
  确认框里的程序名、环境名都是占位符带进去的（B118 的「关键事实」不靠译文）。`job-output` 测试现在连 `Texts.swift` 一起编。
  下一个主线轮：Info.plist 里的文件类型名（`InfoPlist.strings`），再是 CLI 的输出。
- 2026-12-13 第四轮（主线轮）：**访达里文件类型的名字能换语言了**。`Info.plist` 里 8 个 `CFBundleTypeName` 改写英文、同时当键，
  译文放 `locales/<语言>.lproj/InfoPlist.strings`（打包时 `cp -R locales/*.lproj` 一起带进去，打包脚本不用改）。
  这一份只有包里的算：访达直接读 App 包，`~/.keainie/languages` 里的管不到，文件头写明了。
  Swift 测试 `language-files` 多查三件：类型名不重复；每种语言都有 `InfoPlist.strings`，键正好是这些类型名、译文不空；
  `Info.plist` 里除了注释没有中文（先失败；故意改错一个键也拦住了）。照打包的样子拼了个小包，用 `Bundle` 读：
  简体中文和以前的名字一字不差，英文是英文，日文退到英文（和 `Texts` 一个都对不上时用英文的规矩一致）。
  没有往系统里登记这个小包，不碰「打开方式」；用户下次装新版时访达才换上。下一个主线轮：CLI 的输出。
- 2026-12-13 第五轮（主线轮）：**CLI 这一层建好了**（`crates/keainie/src/texts.rs`，Rust 照 `Texts.swift` 写一份，规矩一样）。
  - **同一份文件**：CLI 的键也放在 `locales/<语言>.lproj/Localizable.strings` 里（`cli.*` 是 CLI 通用的，`disc.*` 是光盘的），一句话不翻两遍。
    编译时用 `include_str!` 放进程序，CLI 单独拿出来也有中英文；`KEAINIE_LOCALES` 只读那个文件夹；用户的 `~/.keainie/languages/<语言>.strings`
    跟着 `KEAINIE_HOME` 走。`.strings` 只认带引号的键和话、几种常见转义，别的写法整个文件不要；测试拿 `plutil` 读的结果对过仓库里的两份，一字不差。
  - **挑语言跟着 App 走**：`KEAINIE_LANGUAGE` 有就只看它；没有就读系统设置里给 Keainie（`io.github.lexzeon.keainie`）单独选的语言、
    再是系统的首选语言（CoreFoundation 的公开接口 `CFPreferencesCopyAppValue`、`CFLocaleCopyPreferredLanguages`），最后才是 `LC_ALL`、`LC_MESSAGES`、`LANG`。
    这样 App 和它调的 CLI 说同一种话。第一次要字时才挑、才读文件，`--json` 不花这个时间。单元测试一律中文原文，不看系统和用户的文件。
  - **用法**：`tr!("键", 参数…)`，参数能 `to_string` 就行。搬了 `disc.rs`（光盘映像）15 处成 14 个键，配了英文；中文和原来一字不差。
  - **防退回**：Rust 测试 `keys_exist_and_moved_files_stay_moved`：`tr!` 用到的键中文原文里要有；搬过的文件（`MOVED` 名单，现在是 `texts.rs`、`disc.rs`）
    测试以外不能有写死的中文字串（先失败，拦住了 `disc.rs` 的 15 处）。
  - 实测：一个假的 `.iso` 交给 `keainie open`，`KEAINIE_LANGUAGE=zh-Hans` 是原来的中文，`en`、`ja` 是英文，什么都不设时跟着这台机器的首选语言（en-US）是英文；
    用户文件里改的一句用上了，用了 `%d` 的那句被忽略。
  - 还没动：`main.rs` 开头的「错误：」——App 靠它认 CLI 报错（第三轮记过），要先让 App 只看退出码和 `--json` 再搬。下一个主线轮接着按命令搬 CLI。
- 2026-12-13 第六轮（主线轮）：**CLI 和 App 挑语言、读文件的规矩对齐了**（照 Codex T-245 的对照：39 组合成例里 20 组两边说的话不一样）。先写测试再改，两边都改：
  - **空的当没设**：`KEAINIE_LOCALES` 是空串，以前 App 读了当前文件夹（空路径），现在两边都当没设；非空的照原样，不修剪。`KEAINIE_LANGUAGE` 全是空白，以前 App 照样用（什么都配不上，回英文），现在两边都当没设、看系统。
  - **用户文件夹跟着 `KEAINIE_HOME` 走**：以前 App 写死 `~/.keainie/languages`，CLI 跟着 `KEAINIE_HOME`。现在 App 也跟（`Texts.keainieHome`，只认绝对路径，和 `OpenWith.envsFolder` 共用同一个；CLI 还认相对路径，App 没有像样的「当前文件夹」）。
  - **Mac 上不看 `LANG` 这些**：CLI 以前在系统首选语言后面还加 `LC_ALL`、`LC_MESSAGES`、`LANG`，系统首选只有配不上的语言时 CLI 说中文、App 说英文。现在 Mac 上两边都只看 Keainie 单独选的和系统的首选；不是 Mac 的时候 CLI 照旧最后看它们（那里没有系统首选）。
  - **没有语言名的文件不算一种语言**：`.strings`、`.lproj` 以前 App 读成空名字的语言，现在两边都跳过。
  - **CLI 的解析**：`\U` 后面要正好 4 位十六进制数字（以前 `\U+041` 读成 A，plutil 整个文件不要）；高低两半的代理对接成一个字（`\UD83D\UDE00` 是 😀，以前整个文件丢掉），单独半个、顺序反了的不要；小写 `\u` 也认（plutil 认）；`//` 注释到 CR、U+2028、U+2029 也算完（以前只认 LF，CR 结尾的文件整份被当成注释、回英文）。每种都拿 plutil 对过。
  - 测试：Rust 新 4 道（转义、注释换行、没有语言名、候选）先编译不过，改完 125 / 125；Swift `language-files` 新加 10 处检查先编译不过，改完全过。
  - 实测：用户的法文文件用 CR 换行、里面写 `\U00e9`，假的 `.iso` 交给 `keainie open`：改以前整份当注释、说英文；改以后说 `Montage impossible é …`。
  - 没改（T-245 列了、记着）：App 用 Foundation 读，还认 UTF-16、不带引号的键、XML 这些 CLI 不认的写法（CLI 有意只认一小部分，文件头写着）；`%@` 后面跟组合记号、键的 Unicode 归一化两边判法不同（仓库的键都是 ASCII，只在合成例里出现）；CF 转语言名时 128 字节以上的整项丢掉。
- 2026-12-13 第七轮（主线轮）：**按命令搬 CLI，第一批是安装后建 Mac 启动器**（`post_install.rs`，B60）。先把它加进「搬过的文件」清单，
  测试列出 12 处写死的中文、失败；搬进 `install.*` 12 个键（中文原文照旧，英文新写），改完 CLI 125 / 125、Swift 的语言文件检查（键、占位符两边一样）都过。
  报错的话改用 `with_context(|| tr!(…))`，成功时不取字。App 认这几句靠的是 `--events` 的 `launcher_created`（ADR 0103），不看文字，搬了不影响。
  CLI 还剩写死中文的（按行数）：archive 32、steam 32、launcher 37、doctor 72、diagnose 78、mcp 107、main 130、open 143；下一个主线轮先搬 archive、steam。
- 2026-12-14 第八轮（主线轮）：**搬了压缩包（`archive.rs`）和 Steam 启动器（`steam.rs`）**，照 Codex T-252 的表（键名、英文是它起草的，逐条看过）。
  - **检查以前漏了一大段**：`keys_exist_and_moved_files_stay_moved` 扫到第一个 `#[cfg(test)]` 就停，`steam.rs` 第 147 行是一个只在测试里用的函数，
    后面 380 多行生产代码都没扫（T-252 指出）。现在扫到「`#[cfg(test)]` 下一行是 `mod`」（真的测试模块）为止，单拿出来成 `hardcoded`；
    新测试 `a_lone_test_item_does_not_end_the_scan` 拿旧规则跑是失败的（一处都找不出），新规则找得出。
  - 两个文件加进 `MOVED` 名单，测试列出 51 行写死的中文、失败；搬进 48 个键（`archive.*` 20、`steam.*` 28），改完 CLI 127 / 127、Swift 测试全过，
    两份语言文件 plutil 都认、键一一对上、占位符一样。中文原文一字不差，只有下面一处改了话。
  - **不搬的**：解压出来的默认文件夹名「解压」（是文件名，标了 `// 不是界面文字`）；重名时的「（Steam）」后缀（建 .app 和查重用，不能跟着语言变）。
  - **库的标签换了做法**：读不全的库以前直接记中文（「未映射的库」「Steam 主库」…），它们还参与排序、去重和签名（`signature`，库接上拔掉也算变化）。
    现在内部记固定的英文标识，只在显示「这一轮不删启动器」那句时换成用户的语言（`library_labels`），盘符和 `libraryfolders.vdf` 照原样，重复的只说一次（以前会重复）。
  - **改了一句话**：自动同步跳过用户删过的启动器时说「要的话运行 keainie steam sync」，少了环境名，照着打会报错。现在带上环境名（T-252 问的，环境名只有字母数字和 `-_.`，不用加引号）。
  - 「会」「已」两个字以前单独拼进句子，现在预览和完成各一整句（`steam.will_create` / `steam.created`、`steam.will_remove` / `steam.removed`），别的语言好翻。
  - `tr!` 改成先把参数放进数组再借：只有一个 `String` 参数时 `&[x.to_string()]` 被 clippy 当成该用 `slice::from_ref`。
  - `tests/cli_options.rs` 跑真的程序、按中文原文查报错，程序的语言跟着这台机器的系统语言（英文），`steam sync` 的报错搬了以后就对不上了；测试里定成 `KEAINIE_LANGUAGE=zh-Hans`。
  - 实测：没有的环境 `steam sync`、坏的 `.zip` 交给 `open`，`zh-Hans` 是原来的中文，`en` 是英文；外层的「错误：」和下层 `keainie_core` 的话还是中文（没搬）。
  - CLI 还剩写死中文的（按新的扫法，按行数）：launcher 25、diagnose 42、doctor 63、mcp 85、open 113、main 116；`keainie_core` 里的还没算。下一个主线轮搬 launcher、diagnose。
- 2026-12-14 第九轮（主线轮）：**搬了启动器（`launcher.rs`）和诊断报告（`diagnose.rs`）**，照 Codex T-253 的表（键名、英文是它起草的，逐条看过，改了两句英文：
  日志标题改成「last N lines」，「字节」写 bytes）。
  - **检查又补了一处**：以前只看双引号中间，`r#"…"#` 跨行的字串（生成的 Info.plist、启动脚本）里的中文看不见，访达「显示简介」里的说明、
    启动失败弹窗里的「日志：」漏了（T-253 指出）。现在跨行的原样字串里的行也扫，生成出来的文件里的注释（`#`、`<!--` 开头）不算。
    新测试 `raw_strings_are_scanned_but_generated_comments_are_not` 拿旧规则跑找不出那一行。已经搬过的 5 个文件按新规则没有新发现。
  - 两个文件加进 `MOVED`，测试列出 69 行（launcher 27、diagnose 42）、失败；搬进 62 个键（`launcher.*` 24、`diagnose.*` 38），改完 CLI 9 组测试全过、
    clippy 过、Swift 测试全过，两份语言文件各 221 个键、plutil 都认、占位符一样。实测 zh-Hans 的报告和原来一字不差，en 的报错和报告标题、各节都是英文。
  - **生成的启动器**：访达里的说明、弹窗的字在生成或更新时用当时的语言写进去，换语言不重写已有的。弹窗的每句话单独用单引号包好再放进脚本，
    日志路径那句拆成路径前、后两段、中间接 `"$log"`，译文里有什么字都不会被 sh 当成别的；新测试把弹窗换成写文件，跑一次失败的启动核对。
    启动器的默认名「Windows 程序」是文件名，不搬。生成的脚本和 Info.plist 里的注释不搬。
  - **诊断报告**：抹掉以后留的记号（`<用户名>`、`<电脑名>`、`<Steam 账号>`、`<已隐藏>`）各种语言一样，收成常量；环境变量之间的顿号照旧。
    自检、日志读不出时的提示、「可能的原因」里的线索还是中文（在 doctor、keainie_core、explain 里，没搬）。
  - CLI 还剩写死中文的（按新的扫法，按行数）：doctor 63、mcp 85、open 113、main 116；`keainie_core` 里的还没算。下一个主线轮搬 doctor。
- 2026-12-14 第十轮（主线轮）：**搬了自检（`doctor.rs`）**，`keainie doctor` 打的、诊断报告里放的自检那一段，加上 `--json` 里每项的 summary、修法的 note。
  这一轮没派 Codex 起草（它在审窗口类的题），键名、英文自己写的。
  - `doctor.rs` 加进 `MOVED`，测试列出 63 行、失败；搬进 68 个键（`doctor.*`）。扫法只认汉字，全角括号、逗号也是界面文字：
    `macOS 版本（构建号）`、显卡后面的「，30 核」这些一起搬了；几个名字、几条提示连起来用的顿号、分号也进语言文件（`doctor.list_separator`、`doctor.separator`，
    和 archive、steam 一样各管各的）。默认运行时那一项以前在句子里拼「；环境……」，改成几段分开取、再用分隔符连。
  - `--json` 里的 summary、note 现在跟着语言走。第 4 条说的是机器只认字段和代号（id、ok、level、by、command），这些没变；App 不读这两句，
    给 AI 助手看的 MCP 也只是多一种语言。`--json` 也要第一次取字时读语言文件，多花一点点时间。
  - 改完 CLI 9 组测试全过（文件里的测试照旧用中文原文断言）、clippy 过、Swift 测试全过，两份语言文件各 289 个键、plutil 都认、占位符一样。
    用改之前的版本对照实测（临时 HOME、KEAINIE_HOME）：zh-Hans 的自检和原来一字不差，en 每一行都是英文；英文里避开单复数（「required checks failed: 1」）。
  - 不搬：✓ ✗ ! 和 → 这几个记号、项目的代号（`apple-silicon` 这些）、命令本身。
  - CLI 还剩写死中文的（按行数）：mcp 85、open 113、main 116；`keainie_core` 里的还没算。下一个主线轮搬 mcp。
- 2026-12-14 第十一轮（主线轮）：**搬了 MCP 服务端（`mcp.rs`）**：服务端的错误、JSON-RPC 的 message、工具在客户端里显示的名字（title），
  和给 AI 助手看的说明（初始化指引、工具和参数的描述、导入注册表前要先给用户看预览、程序输出不可信的提醒）。键名、中文模板和英文草稿照 Codex T-258 的表，
  英文改了几处（说行为的句子不写成命令，比如「同名环境已经存在时不改动」）。
  - **给助手看的说明只用随包的那份**：`mcp.agent.`、`mcp.desc.`、`mcp.param.` 开头的 38 个键，用户的语言文件里有也不用（`texts.rs` 的 `BUNDLED_ONLY`），
    用户自己新加的语言退回包里的原文。这些话决定助手选哪个工具、怎么填参数、要不要先问用户，外部文件能改就等于能改助手的行为。工具的 title 只是显示名，照旧能换。
    App 不读这些键。新测试 `assistant_guidance_comes_only_from_the_bundle` 先失败（被用户文件盖过）、做完过。
  - **扫法改成逐字跟着引号走**（Codex T-258 指出的漏洞）：以前只看一行里两个引号中间，字串用 `\` 续行时后几行的中文在第一个引号前面，扫不到，
    给助手的那一整段指引（10 行）就漏了。现在普通字串跨行、字串里的 `//`、`'"'` 这种字符字面量都照字串的规矩走；新测试 `continued_strings_are_scanned_line_by_line`。
    已经搬过的 8 个文件按新扫法没有新发现。
  - `mcp.rs` 加进 `MOVED`，测试列出 106 行（跨行的字串每行算一次）、失败；搬进 83 个键（界面 45、给助手 38），工具列表那 46 处换的时候逐句核对 Rust 原文和语言文件里的中文
    （去掉转义以后一字不差）。改完 CLI 9 组测试全过（文件里的测试照旧用中文原文断言）、clippy 过、Swift 测试全过，两份语言文件各 373 个键、plutil 都认、占位符一样。
  - 用改之前的程序对照实测（临时 HOME、KEAINIE_HOME，24 条请求：initialize、tools/list、20 种出错的请求）：zh-Hans 的回答和原来一字不差；
    en 里 mcp.rs 自己的话全是英文。还有两处中文从别的文件来：环境名不合法的提示（`keainie_core::paths`）、诊断报告里「管理目录还没有创建」（`diagnose/mcp_report.rs`，
    在子文件夹里，`MOVED` 按文件名列，盖不到它）。
  - 不搬：协议版本、方法名、工具名、字段名、枚举值、错误码、`confirm: true`、`open.registry.sha256` 这些代号；子命令给的 JSON、程序的输出、日志、路径原样。
  - CLI 还剩写死中文的（按行数）：open 113、main 116，加上 `keainie_core` 和子文件夹里的。下一个主线轮先把 `MOVED` 改成按路径列、盖到子文件夹，再搬 open。
- 2026-12-14 第十二轮（主线轮）：**`MOVED` 按路径列，搬了打开文件（`open.rs`）**。
  - **`MOVED` 改成写从 src 起的路径**（`diagnose/mcp_report.rs` 这种子文件夹里的也认得出），以前按文件名比，子文件夹里的写进去也对不上、悄悄不查。
    新测试 `moved_files_exist`：名单里每一个都要真有这个文件，写错了、改了名就失败（临时写成 `diagnose/mcp.rs` 时失败，改回来过）。
  - `open.rs` 加进 `MOVED`，测试列出 120 行（和 Codex T-262 数的一样，包括 7 个续行）、失败；照 T-262 的表搬进 116 个键，64 处换成 `tr!`：
    - 不能打开的文件类型和原因、打开前的提醒、`--with` 打开文件、换算路径和快捷方式的错误、压缩包里定不下来运行哪个、装运行时和 DXMT 的进度、
      `open --dry-run` 打出来的计划（程序、环境、注册表预览）、`describe` 的一句话说明（`inspect` 也用）、拒绝运行的原因、光盘防拷贝的提示。
    - 两处以前在句子后面拼一段的，按 T-262 改成整句：快捷方式不在环境里时有没有目标（`open.plan.shortcut_outside`、`…_target`）、
      D3D12 的提醒带不带「也能用 D3D11」（`open.plan.d3d12`、`…_alternative`）。连名字用的顿号进语言文件（`open.list_separator`，英文是逗号加空格）。
    - 每个 `tr!` 带的参数个数逐个和中英文模板核对过（脚本数的，换行写的 3 处手看）。
  - 改完 CLI 测试全过、clippy 过、Swift 测试全过，两份语言文件都多了 116 个键、plutil 都认。
  - 用改之前的程序对照实测（临时 KEAINIE_HOME，27 种文件各跑 `open --dry-run` 和加 `--json`，另跑 `--with`、`--env` 用错的两种）：zh-Hans 一字不差；
    en 里 open.rs 的话全是英文，剩下的中文是 main.rs 的「错误：」前缀和注册表预览的「键」（`keainie_core::regfile`）。
  - 不搬：扩展名、命令（`msiexec`、`wscript`、`/usr/bin/open`）、`--json` 的字段和代号（`inside-env`、`create` 这些）、`unreachable!` 里的内部说明（行尾标了不是界面文字）。
  - T-262 另外提醒的两件留着：只有 D3D12 和 D3D10、没有 D3D11 的程序，提醒里还是说「也能用 D3D11」（条件照旧，要不要改另说）；
    `keainie_core` 的路径错误要在显示时取字（`paths.rs` 在语言表初始化时也会被调到，直接在里面取字可能重入），搬 core 那一轮照这样做。
  - CLI 还剩写死中文的：main.rs 116 行、`diagnose/` 两个文件，`keainie_core` 108 行（T-262 的表已经有了）。下一个主线轮搬 main.rs。
- 2026-12-14 第十三轮（主线轮）：**搬了命令行的主文件（`main.rs`）**，照 Codex T-264 的表。
  - `main.rs` 加进 `MOVED`，测试列出 196 行写死的中文、失败；照表加了 157 个新键（`cli.help.*` 41 段、`cli.cmd.*`、`cli.action.*`），
    警告复用已有的 `cli.warning`（表里写的 `cli.cmd.warning` 不另加），172 处换成 `tr!`。
    - 帮助：以前是一整段常量，现在按表的次序把 41 段拼起来（`help()`），译文每段可以自己换行；`keainie diagnose` 那一行和 `[--explain]` 的测试照旧查到。
    - 以前在句子里拼几段的（`env set` 改完的一句、`env list` 的每一行、没有能用的运行时的原因），都改成带编号占位符的整句，英文可以换顺序。
      连名字、进程号的顿号用一个键（`cli.cmd.list_separator`，英文是逗号加空格），原因之间的分号另一个键。
    - 运行日志结尾那句（退出码几、wineserver 意外退出、等待失败）也跟着语言走：查过没有代码回头读这句，诊断报告照原样带出去。
    - 报错的开头「错误：」进了语言文件（`cli.cmd.error`）。App 以前只认中文的开头去掉它，现在 `Texts.withoutErrorPrefix` 用每种语言的这句的开头去，
      两边说的语言不一样时（用户的语言文件夹、`KEAINIE_LANGUAGE`）也去得掉；Swift 测试先失败（没有这个方法）后过，查了中文、英文、没有开头的、少空格的。
    - 每个 `tr!` 的参数个数和中英文模板的占位符个数用脚本逐个对过：172 处全对。
  - 用改之前的程序对照 41 条命令（临时 KEAINIE_HOME 的帮助、各种用错的参数、建环境失败、删不存在的、`.reg` 预览和导入的几种拒绝、
    `inspect`；真 `~/.keainie` 只读的 `runtime list`、`available`、`env list`、`launcher list`）：zh-Hans 的输出和退出码一字不差。
    en 里 main.rs 的话全是英文；剩下的中文来自别的地方：运行时和组件的说明（`keainie_wine::pins`）、共享盘符的检查和读配置的错误（`keainie_core`）、
    注册表预览的「键」「默认值」（`keainie_core::regfile`）。
  - `env_list` 的集成测试按中文查「还没有环境」没出现，以前没固定语言，加了 `KEAINIE_LANGUAGE=zh-Hans`（和 `cli_options` 一样），不随这台机器的系统语言变。
  - 不搬：`--json` 的字段、代号、确认时认的 y/Y/yes、命令本身（`keainie run`、`/usr/bin/trash`），表里标「保留」的那几行。
  - CLI 还剩写死中文的：`diagnose/` 两个文件（T-264 的表有）、`keainie_core`（T-262 的表有）、`keainie_wine` 的运行时说明。下一个主线轮搬 `diagnose/`。
- 2026-12-14 第十四轮（主线轮）：**搬了诊断的两个子文件（`diagnose/explain.rs`、`diagnose/mcp_report.rs`）**，命令行这个 crate 的 13 个源文件全搬完了。
  - 两个文件加进 `MOVED`，测试列出 16 行写死的中文、失败；加了 15 个键，键名照 Codex T-264 的 `diagnose.tsv`，前缀用文件里已有的 `diagnose.`（表里写的是 `cli.diagnose.`）：
    `diagnose.hint.*` 11 句（`--explain` 认得的 Wine 报错说明）、`diagnose.mcp.*` 4 句（MCP 诊断的报错和「管理目录还没有创建」）。英文自己写的，和表里的意思对过。
  - `explain::hint` 以前回 `&'static str`，现在回 `String`；报告里按整句去重的地方先取字再放进去重的表，次序和以前一样。
  - 用改之前的程序对照：临时 KEAINIE_HOME 里放一个含 11 种报错的日志跑 `diagnose --explain`，再经 `keainie mcp` 调 diagnose 三次
    （管理目录不在、管理目录是个文件、日志文件夹读不了）：zh-Hans 的输出一字不差；en 里报告和 MCP 的回答一个中文字都没有了（以前这 15 句全是中文）。
    剩下没对照的一句是「读取诊断目录条目失败」（列文件夹列到一半出错，造不出来）。
  - MCP 回答里 `status` 的说明跟着语言走：查过没有代码回头读这句（Codex T-264 也查过），字段名、三个空数组不变。
  - 命令行还剩写死中文的：`keainie_core`（Codex T-270 的表：519 处，搬 100、拆 7、留 412）、`keainie_wine` 的运行时说明。下一个主线轮搬 `keainie_core`，
    先换运行日志的最后一行（T-270：没有代码按最后一行解析），旧日志照样读得出来；路径的错误在显示的地方取字。
- 2026-12-14 第十五轮（主线轮）：**搬了运行日志的最后一行**（`keainie_core::runlog::footer`），英文系统里不再是「==== 程序结束：Exit code 0，运行 2.0 秒 ====」这样半中半英。
  - `keainie_core` 拿不到语言文件（`tr!` 在命令行这个 crate 里），照 Codex T-270 的建议在显示的一边取字：命令行用新键 `cli.action.log.footer`
    （「程序结束：%1$@，运行 %2$@ 秒」，和别的 `cli.action.log.*` 放在一起；T-270 的表里叫 `core.runlog.footer`）取好整句，`footer` 只加两头的「==== 」「 ====」。
  - 先写测试：两种语言各取一次，中文和以前一字不差、英文是「Program ended (Exit code 0), elapsed time 2.0 s」；改之前编不过（`footer` 还是两个参数）。
  - 实际跑一遍：在 k7probe 环境里各用 zh-Hans、en 跑一个马上退出的程序，日志最后一行是「==== 程序结束：退出码 0，运行 1.1 秒 ====」和「==== Program ended (Exit code 0), elapsed time 0.1 s ====」。
    没有代码按最后一行解析（T-270 查过；诊断只读日志的尾巴给人看），旧日志照样读得出来。
  - 顺带（Codex T-275 查到的）：输入法的测试脚本 `tools/ime-probe/run-modes.sh` 以前按「日志：」这几个字取日志路径，英文下取不到；
    改成 `run --events`，从 `launched` 那一行 JSON 的 `log` 字段取（MCP 也是这样认的）。
  - 日志开头的启动记录（时间、程序、参数、工作目录、设置、环境变量、WINEDEBUG 这几个标签）这一轮没动：诊断会把它们读回来，
    要先写「旧的中文头、新的英文头都读得出来」的测试再搬。下一个主线轮做它，再往后是注册表预览（T-270：警告按整句去重，要先改成按类别去重）。
- 2026-12-14 第十六轮（主线轮）：**搬了运行日志开头的启动记录**，英文系统里不再是「时间：…」「设置：运行时 …，图形 dxmt（设置是 auto）…」这样中文的标签和中文的设置行。
  - 两头的框「==== Keainie 启动记录 ====」「==== 下面是程序的输出 ====」不翻（Codex T-270 的建议）：诊断按这两行整行找出这一段，
    哪种语言都写这两行，新旧日志不用另外认就都读得出来；它们是给机器认的记号，和 `WINEDEBUG` 这个名字一样。
  - 搬了 7 个标签（`core.runlog.time`、`program`、`args`、`cwd`、`settings`、`vars`、`winedebug`，名字照 T-270）、拿不到本地时间时的
    「Unix 时间 %@」（`core.runlog.unix_time`），还有 T-270 没管到的设置那一行（它在 keainie-wine 里拼）：`core.runlog.settings_line`
    九个值、`core.runlog.graphics_chosen`（「%1$@（设置是 %2$@）」）；开关、AVX 声明不声明、手柄原样和诊断报告的环境设置用同一些键
    （`diagnose.on`、`diagnose.off`、`diagnose.avx_*`、`diagnose.controller_raw`，中文本来就一字不差）。共 10 个新键。
  - keainie_core 和运行时拿不到语言文件：`keainie_core::runlog::Words` 装这些字，命令行按用户的语言取好（`texts::log_words`，取没换占位符的原样），
    放进启动请求（`LaunchRequest::log_words`）交给运行时；别的地方（运行时自己的测试）用默认，默认是中文原文。
    `runlog::fill` 填 `%@`、`%1$@`，写法和语言文件一样，译文能不能用（占位符对不对）命令行读文件时已经查过。值先抹掉凭证，整段再抹邮箱、用户名，和以前一样。
  - 先写测试：中文的启动记录和以前一字不差（新加的 `header_in_chinese_is_unchanged`，改之前就过、改之后也过）；命令行从中文语言文件取的字和默认一字不差，
    英文的整段逐字对（除了两头的框没有中文），诊断读得出 10 行。改之前编不过。
  - 实际跑一遍：在 k7probe 环境里各用 zh-Hans、en 跑 `cmd /c exit 0`，中文日志开头和以前一样；英文是「Time: …」「Program: cmd」「Arguments: /c exit 0」
    「Settings: Runtime keainie-wine-cx26.3.0-k7, environment k7probe, graphics dxmt (setting: auto), sync auto, AVX not reported to applications, Retina on, DPI 192, Windows shell off, controller XInput」，
    整个日志只有两头的框是中文。`diagnose` 同一份报告里两份日志的启动记录都读出来了。
  - 下一个主线轮：注册表预览（T-270：警告按整句去重，要先改成按类别去重），再往后是 keainie_core 里别的文字（T-270 的表）。
- 2026-12-14 第十七轮（主线轮）：**注册表预览先按类别去重，再搬字**。英文系统里打开 .reg，提醒、逐条说明以前都是中文（「！开机自动运行：…」「键 HKEY_…」「42（DWORD 0x0000002a）」）。
  - 先改去重（Codex T-270 指出的）：以前按整句判断提醒有没有了，两类译成同一句就会少一条。改成 `keainie_core::regfile::Risk` 十四类，
    一类只提醒一次，按第一次碰到的次序；`Preview` 多一个 `risks`（给程序看的类别名，比如 `autorun`，不随语言变），`warnings` 还是给人看的句子，
    次序不变：看不懂的行排第一，删除键排最后。Keainie.app 和 MCP 读的 `warnings` 照旧是字符串。
  - 搬了 30 个键（`core.regfile.*`，名字照 T-270 的表）：十四类提醒、看不懂的行（行号的分隔和多于 10 个时的省略也是字）、要删的键、不导入的原因、
    逐条说明（键、删除键、删除值、默认值）和值的样子（可展开字符串、多字符串和它的分隔、DWORD、QWORD、二进制、别的类型）。
    行首的缩进、值名两边的引号、字符串截断的「…」不算字，留在代码里。读文件出错的那几句（不是注册表文件、太大、UTF-16 不完整）下一轮再搬，
    照 T-270 改成在显示的一边取字。
  - keainie_core 拿不到语言文件：`regfile::Words` 装这些字，默认是中文原文；命令行用 `texts::reg_words()` 取好交给 `preview_with`，
    `refusal` 也带上它。模板用 `runlog::fill`。
  - 先写测试：同一类的两处（Run、RunOnce）只提醒一次；两类换成同一句时各留一条（改之前的写法过不了）；换了字以后行号、省略、逐条说明都照字；
    命令行从中文语言文件取的字和默认一字不差，英文整段没有中文、几句逐字对。实际跑一遍 `open x.reg --dry-run`：中文和以前一样，英文是
    「! Runs a program automatically every time the environment starts」「Key HKEY_CURRENT_USER\…\Run」「"y" = 1 (DWORD 0x00000001)」，`--json` 里 `risks` 是 `["autorun"]`。
  - 下一个主线轮：regfile 读文件出错的那几句、再往后是 keainie_core 里别的文字（T-270 的表：env、lnk、paths、pe、share、winpath）。
- 2026-12-14 第十八轮（主线轮）：**注册表文件读不了、认不出的那几句也搬了**。英文系统里打开坏的 .reg，以前报中文（「不是注册表文件：第一行应该是……」）。
  - 搬了 6 个键（`core.regfile.error.*`）：不是普通文件、文件超过 16 MiB（带路径）、读到的超过 16 MiB、第一行不对、值和重复的键名太多、UTF-16 不完整。
  - 还是上一轮的办法：`regfile::Words` 多 6 个字，默认是中文原文；读文件、解析各多一个带字的版本（`read_file_with`、`parse_with`），
    `preview_with` 解析时也用传进来的字；不带字的 `read_file`、`parse` 照旧是中文。命令行导入前预览（`open.rs`）、核对后再读一次（`main.rs`）都用 `texts::reg_words()`。
  - 先写测试：换了字以后 6 种出错都照字说（不是文件的用文件夹，太大的用 16 MiB 多 1 个字节的稀疏文件，值太多的把限额调成 1）；默认的字和以前写死的一字不差；
    命令行从英文语言文件取的 6 句没有中文，第一行不对那句逐字对。实际跑 `open 坏文件.reg --dry-run`：中文和以前一样，英文是
    「Error: Not a registry file: the first line should be Windows Registry Editor Version 5.00 or REGEDIT4」「Error: The registry file’s UTF-16 encoding is incomplete」。
  - regfile.rs 里除了 `Words` 的默认原文，给人看的中文都搬完了。下一个主线轮：keainie_core 里别的文字（T-270 的表：env、lnk、paths、pe、share、winpath），
    或者回到「k7 验证、中文候选窗口、Chromium 黑窗口」那条线，看哪个不用 Wine 也能往前走。
- 2026-12-14 第十九轮（主线轮）：**共享盘出错的 14 句搬了**。英文系统里 `env share`、`env unshare`、`open --with` 共享文件所在的文件夹出错，以前报中文
  （「共享盘符可选 G 到 Y，例如 S:」「不能共享整个用户主目录或它的上级目录」）。
  - 照 T-270 的表搬了 14 个键（`core.share.*`）：盘符不对、找不到文件夹、选了磁盘本身、主目录和 Keainie 根目录找不到、不能共享主目录和数据目录、
    找不到环境的配置（带名字）、等不到锁、还没有盘符目录（带名字）、没有空盘符、清理和建盘符失败、别人管的盘符（带盘符）。
  - 还是注册表那几轮的办法：`share::Words` 默认是中文原文，`share_with`、`unshare_with`、`shareable_with` 照传进来的字说，不带字的照旧；
    命令行（`main.rs` 的 env share、env unshare，`open.rs` 的文档共享）都用 `texts::share_words()`。英文的环境名照已有的写法加弯引号，主目录那句和命令行原有的一致。
  - 先写测试：基础库里换一套字以后，能做出来的 11 种出错都照字说（等不到锁、清理和建盘符失败做不出来，没测），不带字的和以前一字不差；
    语言文件里中文和默认的字一字不差，英文没有中文、占位符个数一样；命令行在英文、中文下各跑 3 种出错。把命令行的取消共享改回不带字的，英文那道被抓住。
  - 下一个主线轮：T-270 表里剩下的 env.rs（14 句：留几秒、DPI、用户名、读写配置出错），再是 paths、winpath、lnk、pe。

- 2026-12-14 第二十轮（主线轮）：**环境配置出错的 14 句搬了**。英文系统里 `env create`、`env set` 给错留几秒、DPI、用户名，`env list`
  读到坏的、更新版本写的配置，读写 `keainie.json` 出错，以前报中文。照 Codex T-270 的表（`core-env.tsv`）搬 11 个 `core.env.*` 和 3 个共用的
  `core.io.*`（读、格式不对、创建文件夹；runtime.rs、paths.rs 以后搬的时候直接用）。还是共享盘那一轮的办法：`env::Words` 默认是中文原文，
  `parse_linger_with`、`parse_dpi_with`、`parse_username_with`、`EnvConfig::load_with`、`save_with`、`list_with` 照传进来的字说，不带字的照旧；
  命令行（`main.rs`、`steam.rs`、`launcher.rs`、`diagnose.rs`、`doctor.rs`、`open.rs`）都用 `texts::env_words()`。
  - 先写测试：基础库里换一套字，能做出来的 12 种出错都照字说（读条目、读属性失败做不出来，没测），不带字的和以前一字不差；
    语言文件里中文和默认的字一字不差，英文没有中文、`%@` 和 `%n$@` 个数一样；命令行在英文、中文下各跑 3 种出错（DPI、用户名、更新版本写的配置）。
    把命令行的 `--dpi` 改回不带字的，英文那道被抓住。
  - 实际跑：`Error: Enter a whole number for DPI. You entered abc: invalid digit found in string`（后半句是 Rust 解析数字的原话，以前中文也带）。
  - 新工具 `tools/locale-move/move.py`：读 T-270 表，列出还剩几句、打出两份语言文件的块和 `Words` 字段，`--write` 接进去再 `plutil -lint`。
    现在还剩 35 个键：pe.rs 8、winpath.rs 8、paths.rs 8、regfile.rs 6、lnk.rs 4、runlog.rs 1。下一个主线轮搬 paths.rs。
- 2026-12-14 第二十一轮（主线轮）：**目录布局出错的 8 句搬了**（`core.paths.*`，加上共用的 `core.io.create_dir`）。这几个函数在别处被调用
  一百多处，没再加 `_with`：出错带类型（`paths::PathError`），命令行打印出错的 9 处用 `texts::error_text` 照用户的语言说
  （新办法写在 [ADR 0260](0260-typed-errors-translated-where-printed.md)）。实际跑：`Error: KEAINIE_HOME is empty. Set it to the Keainie folder or unset it.`
  `move.py` 列键时也数源文件的 `pub fn` 在别处被调用几处。还剩 27 个键，下一个主线轮搬 winpath.rs（调用 18 处，照 ADR 0260 的办法）。
- 2026-12-14 第二十二轮（主线轮）：**盘符和数据文件夹出错的 8 句搬了**（`core.winpath.*`）。`winpath.rs` 的函数在别处被调用 18 处、
  一路传到启动程序和打开文件，照 [ADR 0260](0260-typed-errors-translated-where-printed.md) 让出错带类型（`winpath::WinpathError`，8 种，
  Mac 说的原因放在 `source`），`texts::error_text` 认得它，照用户的语言说。英文那句盘符用完的补了句号。
  - 先写测试：核心库里 8 种出错都真的造出来（文件夹设成只读拿到删不掉、建不了），拿得到类型，中文和以前一字不差，给了字就照字说，
    和 Mac 有关的 6 种出错链里跟着原因；命令行这一头 `error_text_in` 拿一份英文的语言表，外面再套一层别的出错也换成英文、原因照留，
    中文和 `{:#}` 一字不差。把 `error_text` 认盘符出错那一支去掉，测试抓得住。命令行要真启动运行时才走得到这几个函数，所以没从命令行进去测。
  - `move.py` 对调用 10 处以上的源文件，顺带打出核心库里 `Words::default()` 那一块的中文原文。
    还剩 12 个键：pe.rs 8（调用 92 处）、lnk.rs 4（140 处），都照 ADR 0260 的办法，下一个主线轮搬 lnk.rs。
- 2026-12-14 第二十三轮（主线轮）：**读快捷方式出错的 4 句搬了**（`core.lnk.*`）。`lnk.rs` 的 `read`、`parse` 在别处被调用 140 处，
  照 [ADR 0260](0260-typed-errors-translated-where-printed.md) 让出错带类型（`lnk::LnkError`：读不了、文件太大、内存里的太大、不是快捷方式），
  `texts::error_text` 认得它。读不了的两处（打开、读）共用一个键；查文件大小出错以前只有 Mac 的原因，现在也说是哪个文件。
  - 先写测试：核心库里 4 种出错都真的造出来（不在的文件、超过 1 MB 的文件、内存里的、坏的），拿得到类型，中文和以前一字不差，
    给了字就照字说、两个占位符换了次序也填对；命令行这一头英文里没有中文、`%@`、`%1$@`、`%2$@` 个数和中文一样，套一层别的出错也换成英文、
    原因照留，中文和 `{:#}` 一字不差。把 `error_text` 认快捷方式那一支去掉，测试抓得住。
  - 从命令行实际跑：`KEAINIE_LANGUAGE=en keainie open bad.lnk --dry-run` 报 `Error: This file is either damaged or not a Windows shortcut`，
    中文报「错误：不是 Windows 快捷方式，或者文件损坏了」（临时的 `KEAINIE_HOME`，不碰用户的环境）。
  - `move.py` 也认完整路径（`crates/keainie-core/src/lnk.rs`）；表里压根没有的说「表里没有」，不再说「没有要搬的了」。
    T-270 还剩 8 个键：pe.rs（调用 92 处），下一个主线轮搬。
- 2026-12-14 第二十四轮（主线轮）：**读程序头出错的 8 句搬了**（`core.pe.*`），T-270 的表到这里都搬完了。`pe.rs` 的函数在别处被调用 97 处，
  照 [ADR 0260](0260-typed-errors-translated-where-printed.md) 让出错带类型（`pe::PeError`：打不开、认不出，和认不出的 6 种原因：
  文件太短、开头不是 MZ、PE 头不完整、可选头不完整、可选头的类型不认识、节表不完整），`texts::error_text` 认得它。
  认不出的一层带路径、`source` 是里面哪一处不对；打不开的 `source` 是 Mac 说的原因。读文件大小出错以前只有 Mac 的原因，现在也说是哪个文件。
  - 先写测试：核心库里 8 种都真的造出来（不在的文件、全是 0 的文件、只有 MZ 两个字节、PE 头被截断、可选头比文件长、可选头类型不对、节表比文件长），
    拿得到类型，`{:#}` 和以前的 `with_context` 一字不差，给了字照字说；命令行这一头英文里没有中文、`%@` 个数一样，套一层别的出错两层都换成英文，
    中文和 `{:#}` 一字不差，打不开时 Mac 的原因照留。把 `error_text` 认程序头那一支去掉，测试抓得住。
  - 从命令行实际跑：`KEAINIE_LANGUAGE=en keainie inspect zero.exe` 报
    `Error: Keainie can’t recognize …/zero.exe as a Windows program: The file doesn’t start with MZ`，中文和以前一样（临时的 `KEAINIE_HOME`）。
  - `move.py` 只给源文件时自己去桥上找列了它的表（以前把 .rs 当表读、什么都不说就退出 0）；表里一行「搬」都没有时说出来；
    数还剩几句时，中文已经在语言文件里、只是换了键名的单独列出来（`regfile.rs` 的 6 句是 `core.regfile.error.*`，运行日志的结尾是 `cli.action.log.footer`），
    这样才看得出 T-270 真的搬完了——第二十三轮记的「只剩 pe.rs」碰巧是对的，但以前的数法会说 regfile.rs 还剩 6 个、runlog.rs 还剩 1 个。
- 2026-12-15 第二十五轮（主线轮）：**运行时给用户看的说明和启动时的提示搬了**（`wine.version.*`、`wine.notice.*`、`wine.note.<id>`，23 句）。
  T-270 的表管的是 `keainie_core`，`keainie_wine` 一直没人数；这一轮先搬平常用的时候就看得到的，不是出错的那些：
  - `runtime available`、`component available` 每一项的说明（9 个运行时、3 个组件）：键是 `wine.note.<id>`，命令行打印时照用户的语言取
    （`texts::pin_note`），语言文件里还没有的（新加了一个运行时、还没翻）用代码里的中文。`--json` 里的 `note` 照旧是代码里的中文（给机器读的不走语言文件，第 4 条）。
  - 运行时的版本说明（「未运行验证：缺 Rosetta 2」「没有运行它查」「未知（…）」5 句），`runtime list` 和 App 读的 `--json` 里都是这一栏，人看的，跟着语言走；
    App 只读 `features`，不解析版本。启动时的提示（手柄设置下次生效、把文件夹映射成盘、收回盘符、认出 Chromium 程序加参数 6 句）。
  - 怎么交进去：`keainie_wine::Words`（默认中文原文），命令行用 `discover_with`、`find_with` 交进去，运行时带着它（调用处只有 4 个，照 env.rs 那样传字，
    不用 ADR 0260 的带类型出错）。
  - 先写测试：两份语言文件里每个运行时、组件都有说明，中文和代码里的一字不差（新加一个忘了写进语言文件抓得住），英文里没有中文；
    运行时的字中文和 `Words::default()` 一样、英文占位符个数一样；`find_with` 给英文的字，版本说明就是英文。
  - 从命令行实际跑：`KEAINIE_LANGUAGE=en keainie component available` 说 `DXMT: translates D3D10/11 straight to Metal …`，中文和以前一字不差（临时的 `KEAINIE_HOME`）。
  - 新工具 `tools/locale-move/left.py`：数 `crates/` 里还写死的中文（不数测试、注释、`Words` 的中文原文、运行时表的 `note`，定好了各种语言一样的记号单独列），
    以后每个主线轮先跑它。现在还剩 95 句：装运行时和组件出错（`install.rs` 37、`components.rs` 14、`gstreamer.rs` 10）、准备环境和启动出错（`lib.rs` 32）、
    `keainie_core::runtime` 2。下一个主线轮搬装运行时和组件那一块，调用的地方多的照 ADR 0260 让出错带类型。
- 2026-12-15 第二十六轮（主线轮）：**装组件、找 DXMT 出错的话搬了**（`wine.install.*`，21 个键、25 句）。屏幕还锁着，B119 实测还是做不了。
  - 搬的：`components.rs` 14 句（组件文件夹已存在认不出版本、改名失败、建插件索引的进度、tar 解压失败、没有 x86_64-windows、缺 d3d11.dll、
    插件索引清不掉、没建全、清单提交不了、KEAINIE_DXMT 不对、读写 winemetal.dll 失败）、`gstreamer.rs` 10 句（pkgutil、ditto、gst-inspect 运行失败和退出码、
    缺子包、解开后缺文件、建索引超时）、`lib.rs` 的「还没装 DXMT」。同一句话几处用的只占一个键（「运行 %@ 失败」「把 %1$@ 改名为 %2$@ 失败」）。
  - 怎么交进去：加进第二十五轮的 `keainie_wine::Words`。装组件的调用只有命令行两处（`component install`、启动时自动装），加 `components::install_with`，
    `install` 照旧用中文原文；找 DXMT、放 winemetal.dll 在运行时里，用运行时带着的字。调用的地方少，照旧传字，不用 ADR 0260 的带类型出错。
  - 先写测试：组件这边给一份英文的字，KEAINIE_DXMT 不对、插件索引没建全说英文，默认是中文原文；语言文件这边新的 21 个键中文和 `Words::default()` 一字不差、
    英文里没有中文、占位符个数一样。从命令行实际跑：`KEAINIE_LANGUAGE=en KEAINIE_DXMT=/nonexistent/dxmt keainie run k7probe notepad.exe`
    说 `KEAINIE_DXMT=/nonexistent/dxmt has no x86_64-windows/d3d11.dll`，中文和以前一字不差。
  - `left.py`：95 → 70 句，还剩装运行时出错（`install.rs` 37）、准备环境和启动出错（`lib.rs` 31）、`keainie_core::runtime` 2。`install.rs` 里一样的话
    （运行 tar、解压、改名、读取）这一轮的键能直接用。
- 2026-12-15 第二十七轮（主线轮）：**准备环境、启动出错的话搬了**（`wine.start.*` 23 个键、`wine.setting.<版本>` 4 个：`lib.rs` 30 句，加 4 版环境设置的说明，`left.py` 原来只数到第 1 版那一句）。屏幕还锁着，B119 实测还是做不了。
  - 搬的：找不到 Wine 程序、读不了、还没装 DXMT、图形后端还没实现、打开或建日志失败、写入环境设置第几版失败、注册表写入不能合并、导入注册表失败、
    写显示外壳输入设置失败、WINEPREFIX 和所选环境不一致、wineboot 失败、换用户文件夹失败、等手柄设置生效失败、等程序退出失败和超时、启动失败、改不了权限、
    `wine --version` 没给版本、退出码、超时已停止。和第二十六轮一样的话（读取、写入、运行 %@ 失败）用那几个键。
  - 环境设置表（`PREFIX_SETTINGS`）每一版的 `what` 会出现在「写入环境设置第几版（…）失败」里，照运行时表的 `note` 那样办：键是 `wine.setting.<版本>`，
    语言文件里没有的（新加了一版、还没翻）用代码里的中文；`left.py` 不数 `what:`（`what:` 单独一行、字串在下一行的也认）。
  - 顺手：找运行时时哪一个出了问题那一行（`<文件夹>：<错>`）以前写死中文的冒号，英文里也是「：」，加一个 `wine.start.problem_at`。
    退出码以前打 Rust 的 `exit status: 1`，改成只打数字（被信号停掉的照旧打样子）。
  - 怎么交进去：还是运行时带着的 `keainie_wine::Words`；`lock_data`、`unlock_data` 各加 `_with`（`install.rs` 下一轮改用），不带字的照旧用中文原文；
    私有的 `run_to_end`、`probe_version`、找运行时的几处直接多传一个 `&Words`。
  - 先写测试：运行时给英文的字，WINEPREFIX 不一致报英文，默认是中文原文；`run_to_end` 退出码不是 0、超时照交进来的字说；语言文件这边新的键中文和
    `Words::default()` 一字不差、英文里没有中文、占位符个数一样，每一版设置的说明两份语言文件里都有、中文和代码一字不差。故意把一处改回写死的中文，测试抓到了。
  - 从命令行实际跑（临时的 `KEAINIE_HOME`，里面放一个 Wine 程序不在的运行时、一个读不了的 runtimes）：`KEAINIE_LANGUAGE=en keainie runtime list` 说
    `! …/runtimes/broken: Cannot find the Wine program …/bin/wine`、`! Could not read …/runtimes: Not a directory (os error 20)`，中文和以前一字不差。
  - `left.py`：70 → 39 句，还剩装运行时出错（`install.rs` 37）、`keainie_core::runtime` 2。下一个主线轮搬 `install.rs`：`lock_data_with`、`unlock_data_with`
    和第二十六轮的读取、写入、运行、改名、解压几个键都能直接用。
- 2026-12-15 第二十八轮（主线轮）：**运行时说明文件读不了、格式不对的话搬了**（`keainie_core::runtime` 2 句）。屏幕还锁着，B119 实测还是做不了。
  - 不加新键：和环境配置一样的话，用已经有的 `core.io.read`、`core.io.invalid_format`。`RuntimeManifest::load_with(文件夹, 读不了的字, 格式不对的字)`，
    不带字的 `load` 用 `keainie_core::env::Words` 的中文原文；`keainie_wine::Words` 加 `manifest_read`、`manifest_format`，找运行时时交进去。
  - `install.rs` 里的三处 `RuntimeManifest::load` 留给 Astra 搬 `install.rs`（T-304）时一起换成 `load_with`，这一轮只改了它测试里的一处调用，免得撞车。
  - 先写测试：`runtimes` 里一个说明文件坏了，给英文的字报英文，默认是中文原文；语言文件这边新的两个字段中文和 `Words::default()` 一字不差、英文里没有中文。
    故意把找运行时那一处改回不带字的 `load`，测试抓到了。从命令行实际跑（临时的 `KEAINIE_HOME`，`runtimes/broken` 里的说明文件只有一个 `{`）：
    `KEAINIE_LANGUAGE=en keainie runtime list` 说 `! …/runtimes/broken: …/keainie-runtime.json has an invalid format: EOF while parsing …`，中文和以前一字不差。
  - `left.py`：39 → 37 句，只剩装运行时出错（`install.rs` 37），已经交给 Astra（T-304，交补丁，我审了合）。
- 2026-12-18 第二十九轮（主线轮）：**装运行时、下载出错的话搬了**（`install.rs` 37 句，`wine.install.*` 新加 28 个键），**写死的中文清零**，
  `check.sh` 从这一轮起拦新的。T-304 原来派给 Codex（Astra），现在没有 Codex，自己做。
  - 搬的：等不到安装目录的锁、不是安装预备目录、已存在但和钉死的版本对不上、依赖的运行时没有钉死版本、解压出的文件里没有 wine 程序、没找到依赖库、
    改名时目标已经存在、运行时里有程序在运行、改写 manifest 失败、删除、复制、清理失败、运行时名字不对、没有装这个运行时、环境配置读不了、
    默认运行时要加 --force、还有环境在用、移到废纸篓失败、下载失败、下载地址里没有文件名、没通过校验、发布下载缓存失败、大小和 sha256 不对、
    shasum 算不出、看不懂。和第二十六轮一样的话（运行 tar、curl、shasum、trash，解压，改名，读取）用那几个键；连几条出的错、几个环境名的
    「；」「、」英文里是 `; `、`, `（`install_separator`、`install_list_separator`）。退出码和第二十七轮一样只打数字。
  - 怎么交进去：`install_with`、`remove_with`、`clean_cache_with` 带 `keainie_wine::Words`，不带的照旧用中文原文；`components.rs` 用的
    `install_lock`、`Staging::create`、`fetch`、`cache_path` 多传一个字（它本来就有）。第二十八轮留下的两处 `RuntimeManifest::load` 换成 `load_with`
    （`bundled_runtimes` 那处出错就跳过，不出话，照旧）。
  - 先写测试：给一份英文的字，名字不对、没装、大小不对、下载没通过校验都照它说（校验那句带着下一层的原因），默认的中文和以前一字不差；
    语言文件这边新的 28 个键中文和 `Words::default()` 一字不差、英文里没有中文、占位符个数一样。故意弄坏两处：英文的大小那句少一个占位符、
    把「运行时名字必须是单个文件名」写回代码里，都抓到了。从命令行实际跑（临时的 `KEAINIE_HOME`）：`KEAINIE_LANGUAGE=en keainie runtime remove nope`
    说 `No runtime named nope is installed (see keainie runtime list)`，`a/b` 说 `The runtime name must be a single file name`，中文和以前一字不差。
  - `left.py`：37 → **0** 句（各种语言都一样、留着的 7 个记号不变）。加了 `--check`（还有就退出 1），接进 `scripts/check.sh`：以后新写的界面文字
    直接进语言文件。故意写回一句，`--check` 退出 1。

- 2026-12-27 第三十轮（B116）：**查到 102 处，搬完了**。[分文件的表、测试和没验的地方](../research/ui-text-30.md)。
  - 第二十九轮查的是双引号里单行的中文，漏了跨行的 DXMT 报错、英文错误、标点和单位。App 搬了运行窗口标题和缩放百分比，
    命令行搬了容量、分隔符、运行时和组件列表、着色器缓存出错的说明。沿用 `tr` 和 `Words`。英文的计数用单位符号或把数字放到标签后面，0、1、多个都说得通。
  - 按 ADR 0119，底座和管理器不互相引用。沿用底座自己的 `base/crates/host/locales`，两种语言都编进壳和库，壳打不开库也能报错。
    `texts.rs` 第一次要说话才读设置、语言文件，读完再放进 OnceLock。照第五、六轮挑语言和核对占位符。
    指定 `KEAINIE_LOCALES` 时只从那里读外部文件，底座仍有内置退路。改译文不用重摆程序坞里的壳。
    命令行拿到映像错误后照 ADR 0260 按类型取字，只有 `base_pe` 的静态原因用内置原文查键。给 Windows 的语言设置、退出码和启停协议不变。
  - 按 Unicode UAX #9，混排时用 FSI、PDI 隔开参数。按 AppKit 的 NSMenuItem，用值和位置选菜单项，译成同一个名字也不合并。
    定宽控件放不下可以悬停看全文。虚拟打印机名按微软 DEVMODEW 的 dmDeviceName 留结尾的 0，过长用 PDF。
  - `check.sh` 里的 `left.py --check` 加查中英文输出、Swift 控件、底座报错、Cocoa 菜单和通知、底座缺键，带正反例自测。
    Swift 除了构建图标的小工具都查。没有发现还要搬的界面文字。真机还要看长译文、从右往左的语言和程序坞提示。
