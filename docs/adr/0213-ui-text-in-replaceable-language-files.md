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
