# 从早上开机到晚上合盖，底座接得住哪些事

2026-12-27。起点为本地提交 `0e5bb21c`。README「进度」把底座列为试验运行时。这张表只查这个克隆，不推断已发布的包也有。没有开窗口、播放、录音、连网或读系统剪贴板。

## 怎么读

Windows 一栏写的是微软公开接口的约定，括号里是接口、结构或仓库已有的真机题。具体细节没把握的标「等答案」。Mac 一栏是期望。代码从 [host/src](../../base/crates/host/src/) 起算，省略 .rs，`nt/` 从 [nt/src](../../base/crates/nt/src/) 起算，`管理器/` 从 [keainie/src](../../crates/keainie/src/) 起算。Wine 只标借来的模块和入口，便于从 LGPL 源码核对接线。管理器负责的那一步不记成底座能做。

「有」只说代码里有这条路。「部分」写清边界。「缺」指查到空实现或在这条路径上断了。「测」限本次不开窗的测试覆盖的那一段。实物、权限、系统投递都没验。「面」按可能用到它的软件种类估计，5 几乎所有，4 多类桌面程序，3 几个大类，2 一类，1 少数专用程序。「害」是碰上以后的代价，5 可能丢数据或动错文件，4 办不完，3 需重开或绕一步，2 显示或手感不对，1 小麻烦。没有拿抽样软件数冒充装机统计。

## 先补哪几处

按面 × 害 ÷ 改动量排。量 1 是局部规则，2 是接现成队列，3 是一个控件或模块，4 是跨模块，5 是牵涉宿主授权、设备或持久状态。相同代码能一起修的只计一次。已有路径不重复排，其他线负责的只记现状。

| 事（下表编号） | 算式 | 这轮 |
|---|---|---|
| 粘贴时文件名指到别处或变成设备（41、42） | 4×5÷1＝20 | 已补。粘贴、拖放共用一套检查 |
| 地区落错语言号（52、53） | 5×3÷1＝15 | 已补。扩展和私用段不当地区，补 41 个有固定号的地区组合 |
| 改钟以后刷新和重看绝对到期时间（55、56） | 3×4÷2＝6 | 已补到建过 Mac 窗口的进程 |
| 拔电源、电量变化（74、75） | 3×3÷2＝4.5 | 已补到同一范围，估计分钟单独变不催程序 |
| 从拔掉的显示器恢复窗口（28） | 4×4÷4＝4 | 等答案。先分清工作区和屏幕坐标 |
| 进废纸篓失败时可能直接删除（21） | 3×5÷4＝3.75 | 后续见 [ADR 0344](../adr/0344-base-trash.md)，假废纸篓测过，真卷待验 |
| 换音响、拔耳机（65、66） | 4×4÷5＝3.2 | 没接硬件变更，需要同时处理设备列表、默认端点和旧流 |
| 读 Mac 系统代理（61） | 4×4÷5＝3.2 | 没改。要分清显式配置、例外和自动配置 |
| 拖到边缘停住（38） | 4×2÷3≈2.67 | 等答案。没凭感觉设计时器 |
| 只换时区（57） | 3×3÷4＝2.25 | 等答案。不能把每次换区都当成改了系统时间 |
| 打开方式、直接连网络盘、运行中插拔显示器（8、17、27） | 各 2×4÷5＝1.6 | 打开方式后续见 [ADR 0349](../adr/0349-base-open.md)。网络重定向、刷新屏幕和窗口状态没改 |
| 快速切换用户（78） | 2×3÷4＝1.5 | 没有 WTS 会话订阅表 |

**旧版删除要先留副本。** 微软《SHFILEOPSTRUCTW》的 FOF_ALLOWUNDO 是尽量保留撤销机会。借来的 shell32/recyclebin.c 在没有 WINEHOMEDIR 时直接放弃初始化，底座 nt/start::default_environment 没设它。shlfileop.c 的删除分支在没有回收目录时仍可直删，回收失败且调用方不要求确认也可直删。不能把这个标志当成访达里一定能找回的保证。这里没有拿真实文件试删。后续底座和 shell32 一起更新后，静默回收失败会保留原件。

## 一天里逐条查

| 号 | 做什么 | 真 Windows 会怎样（依据） | Mac 用户期待 | 底座现在走哪段 | 行不行 | 面 | 害 |
|---:|---|---|---|---|---|---:|---:|
| 01 | 登录后让工具常驻 | Run 键在登录时执行（Run and RunOnce Registry Keys） | 只启动同意的登录项 | reboot/restart::arrive、Wine wineboot --runonce | 缺。环境重开只接 RunOnce，未接 Mac 登录项 | 2 | 3 |
| 02 | 安装后下次登录收尾 | RunOnce 执行一次（runonce.c） | 不重启 Mac 也能装完 | reboot/restart::arrive、补丁 0080 | 有。按环境重开算 | 3 | 4 |
| 03 | 从 Dock 再开 | 启动程序时有自己的映像和参数（CreateProcessW） | 认得图标，保留在 Dock | shells::shown、pinned | 有。要环境有盘符目录且用过窗口 | 4 | 3 |
| 04 | 同时开两份 | 是否只留一份由程序用命名互斥体等决定（CreateMutexW） | 两份互不抢文件，单例能认出旧进程 | run 中的 calls.share_names、shared、nt/mutant | 有。只核到共用名字 | 4 | 4 |
| 05 | 双击快捷方式 | Shell Link 带目标、参数、工作目录（IShellLinkW） | 从原目录启动 | 管理器/open::shortcut_target、shortcuts | 部分。只解析环境内支持的目标 | 4 | 3 |
| 06 | 把文档交给指定程序 | 可把文件作为参数（CreateProcessW） | 带空格的中文名只有一个参数 | 管理器/open::with_document、nt/start::command_line | 有。须能映射所在目录 | 4 | 4 |
| 07 | 程序按文件关联打开文档 | ShellExecuteExW 按扩展名和动词找程序 | 使用已选的打开程序 | Wine shell32/shlexec.c 的 SHELL_FindExecutable | 测。环境内优先，未关联的白名单文档交 Mac 替身（ADR 0349） | 4 | 3 |
| 08 | 临时选「打开方式」 | SHOpenWithDialog 提供程序选择 | 选另一个，不必改默认 | Wine shell32/dialogs.c、shlexec.c | 测。OAIF_EXEC 与 OpenAs_RunDLL 共用一次性选择，替身测过，系统界面待验（ADR 0349） | 2 | 4 |
| 09 | 点击帮助网页 | ShellExecuteExW 把 URL 交给处理程序 | 用 Mac 默认浏览器打开 | 补丁 0079、cocoa/macfeel::web、open | 有。限通过校验的 HTTP、HTTPS | 4 | 3 |
| 10 | 解压后运行 | 创建进程需要可执行文件路径（CreateProcessW） | 同目录解压，保留下载标记 | 管理器/archive、open::plan_file，之后才进 run | 有。多个候选不代选 | 3 | 4 |
| 11 | 运行普通安装包 | 清单声明所需权限（Application manifests） | 装在本环境，不要 Mac 管理员密码 | nt/installer::wants_administrator、run | 部分。旧安装包只认部分线索 | 4 | 4 |
| 12 | 安装或打补丁 | Windows Installer 用 /i、/p（msiexec） | 补丁进原环境 | 管理器/open、Wine msiexec、services | 有分派。未实装 | 3 | 4 |
| 13 | 卸载后清理图标 | 卸载命令可登记为 UninstallString（Uninstall Registry Key） | 不把卸载器当新程序 | 管理器/shortcuts::uninstall、post_install | 部分。能识别、过滤，未验证完整卸载 | 3 | 4 |
| 14 | 更新时文件被占用 | MoveFileExW 可登记重启后替换 | 下次重开再换 | reboot::settle、remember | 有。盘符已换目标时不动 | 3 | 4 |
| 15 | 打开外接盘上的目录 | 有盘符才能按盘符找（GetLogicalDrives） | 只暴露选过的目录 | dosdevices::read、files::Drives::letters | 有。只列现存目录，非自动共享整盘 | 3 | 4 |
| 16 | 拔下再接外接盘 | 盘符增删可重新枚举（drives 的 added、removed） | 拔掉的盘消失，不抢它的号 | dosdevices::read、files::letters、spots | 部分。链接保留，查盘会验目录，未试热插拔 | 3 | 4 |
| 17 | 直接输入服务器共享名 | UNC 可表示网络共享（Naming Files, Paths, and Namespaces） | 直接访问已有共享 | nt/dos::on_a_drive | 缺。没有 UNC 重定向分支 | 2 | 4 |
| 18 | 访问访达已挂载的网络盘 | GetDriveTypeW 可报 DRIVE_REMOTE | 已共享目录能认成网络卷 | files::drive_root、nt/file::Drive | 有。按 MNT_LOCAL 判断，未连服务器 | 3 | 3 |
| 19 | 看盘名和余量 | GetVolumeInformationW、GetDiskFreeSpaceExW 区分卷名和可用空间 | 认得共享名，写入前知道余量 | files/places::share_label、files::capacity | 有。自定义显示名限固定共享 | 4 | 4 |
| 20 | 删除只读文件 | DeleteFileW 失败报 5（deleting.windows-2025.txt） | 原件留下 | files::open_existing、dispose、winmeta | 有。另有明确忽略只读的扩展操作 | 4 | 5 |
| 21 | 把文档送废纸篓 | FOF_ALLOWUNDO 尽量可撤销（SHFILEOPSTRUCTW） | 能在访达放回 | nt/start::default_environment、Wine shell32/recyclebin.c、shlfileop.c | 测。新底座和补丁 0389～0393 用替身验过，访达放回待验 | 3 | 5 |
| 22 | 另一个程序没准删 | DeleteFileW 报共享冲突 32（deleting.windows-2025.txt） | 提示占用，关掉后重试 | files::Sharing::take_of、nt/share | 有。底座进程共用记录 | 4 | 5 |
| 23 | 覆盖被独占的文件 | 共享冲突不能先截短（q_share.h） | 失败后原内容还在 | files::open_existing 先查共享再 ftruncate | 有 | 4 | 5 |
| 24 | 用临时文件替换原件 | MoveFileExW 受只读、共享和替换标志约束（rename） | 失败别弄丢旧文件 | files::rename、nt/file::LinkHow | 有。区分普通和 POSIX 方式 | 4 | 5 |
| 25 | 另一程序修改目录 | ReadDirectoryChangesW 通知变更 | 列表刷新 | calls/folder_watch、watch、nt/notify | 有。未测网络卷 | 3 | 3 |
| 26 | 在两块屏上找窗口 | MonitorFromRect 先选交叠最多的屏 | 副屏在左边也能认 | display::monitors_at、nt/monitor::pick | 测。合成矩形和枚举，未接屏幕 | 4 | 3 |
| 27 | 程序开着换显示器 | 分辨率变更有 WM_DISPLAYCHANGE，指标可重查 | 工作区及时更新 | calls::screen、pixels 是 OnceLock，calls/odds::change_display_settings 处理程序请求 | 缺。宿主热插拔没刷新这两份缓存 | 2 | 4 |
| 28 | 拔屏后恢复上回位置 | SetWindowPlacement 会调整完全离屏的窗口，位置等答案 | 至少能看见并拖回 | calls::set_window_placement、placement_origin | 部分。写回处未见完整离屏校正，dailyplace.c | 4 | 4 |
| 29 | 关掉重开记住位置 | 程序保存并交回 WINDOWPLACEMENT（placement） | 回到原来的位置 | calls::get_window_placement、set_window_placement | 有。跨启动保存由程序做 | 4 | 3 |
| 30 | 最大化后最小化再还原 | WPF_RESTORETOMAXIMIZED 决定还原方式（w_zoom.h） | 仍是最大化 | calls/zoom::change_state、nt/zoom | 有 | 4 | 2 |
| 31 | 无边框全屏 | 程序可用 SetWindowPos 盖住整屏（w_fullscreen.h） | Dock 和菜单栏让开 | calls::check_covering、cocoa::hide_menu_bar_and_dock | 有。按可见窗口是否盖住整屏判断 | 3 | 3 |
| 32 | 退出全屏 | 程序恢复样式和位置（w_fullscreen.h） | 菜单栏和 Dock 回来 | calls::check_covering、cocoa::hide_menu_bar_and_dock | 有。最后一扇盖屏窗口退出才恢复 | 3 | 3 |
| 33 | 游戏要求切分辨率 | ChangeDisplaySettingsExW 可拒绝不支持的模式 | 切回桌面后分辨率不乱 | calls/odds::change_display_settings | 部分。不同模式拒绝，未改物理屏 | 2 | 4 |
| 34 | 切到另一个程序再回来 | 按键状态可重新查询（GetAsyncKeyState） | 没有卡住的 Command | mac_input/command::leave、calls/held::keyboard_here | 测。按键配对，未真切应用 | 5 | 3 |
| 35 | 用菜单快捷键 | TranslateAcceleratorW 翻成菜单命令 | 常用 Command 组合可用 | mac_input/command::stroke、calls/menu::translate_accelerator | 部分。默认借 Ctrl，系统组合另走 | 5 | 3 |
| 36 | 注册后台热键 | RegisterHotKey 成功后收 WM_HOTKEY | 切走也响应 | calls/hotkey::sync_hotkeys、cocoa/hotkey | 有。系统冲突未验 | 2 | 3 |
| 37 | 按住鼠标拖选 | SetCapture 后窗口继续收移动（WM_MOUSEMOVE） | 越界不丢选区 | cocoa::take_event、calls::under_cursor、Wine user32/edit.c | 有。移动时重算选择 | 4 | 3 |
| 38 | 拖到边缘停住自动滚动 | 标准 EDIT 停住后是否继续、间隔等答案 | 手不动也往下选 | Wine user32/edit.c 的 EDIT_WM_MouseMove、EDIT_EM_ScrollCaret | 部分。未见持续拖选的计时器，dailyedit.c | 4 | 2 |
| 39 | 撤销一次编辑 | EM_UNDO 反转可撤销的修改 | Command-Z 撤回 | mac_input/command、Wine user32/edit.c 的 EM_UNDO、WM_UNDO | 有。自画控件由程序处理 | 4 | 4 |
| 40 | 在两边粘贴中文段落 | CF_UNICODETEXT 用 UTF-16 和 CRLF | 不乱码、不多空行 | calls/clipboard/paste、nt/clipboard/convert::windows_text、mac_text | 有。未碰真实剪贴板 | 5 | 4 |
| 41 | 粘贴名字里带反斜杠的文件 | Win32 用反斜杠分段（Naming Files, Paths, and Namespaces） | 不要打开同名子目录里的东西 | calls/clipboard/paste::windows 映射前检查 | 测。原名不能表示就拒绝这批 | 4 | 5 |
| 42 | 多选粘贴含 NUL.txt、尾点的文件 | 设备名保留，普通 Win32 名不应以点或空格收尾（同上） | 不改名、不漏项 | calls/file_drop/paths::windows_can_open、calls/clipboard/paste | 测。含坏名不给 CF_HDROP，合法多选保持顺序 | 4 | 5 |
| 43 | 粘贴带格式的网页片段 | HTML Clipboard Format 规定片段偏移 | 保留选中段 | nt/clipboard/convert::windows_html、mac_html | 有 | 3 | 2 |
| 44 | 粘贴截图 | Standard Clipboard Formats 支持 CF_DIB、CF_DIBV5 | 能贴图 | calls/clipboard/paste::windows、nt/clipboard/convert | 有。取用时解码 | 4 | 3 |
| 45 | 从访达拖入文件 | IDropTarget 接收拖入、经过、放下 | 松手才共享 | calls/file_drop::route_drag、paths::Plan::commit | 部分。只在放下时建映射，盘符不够会拒绝 | 4 | 4 |
| 46 | 从程序拖出附件 | IDataObject 给文件描述和内容（FILEDESCRIPTORW） | 访达里得到副本 | calls/file_drop/outgoing::descriptors、chunk、complete | 部分。只接复制，短写不算成功 | 3 | 4 |
| 47 | 西文字体里遇到中文 | 字体缺字可回退（Font Linking） | 汉字不成方块 | fonts::Chosen::fallbacks、FALLBACK | 有。按本机可用字体挑 | 4 | 3 |
| 48 | 日语界面夹假名 | 字体名和字形可分别查询（Window/fontlist_cjk） | 日文能认 | fonts::SUBSTITUTES、GOTHIC、FALLBACK | 有。没核具体汉字字形偏好 | 3 | 3 |
| 49 | 韩语界面夹谚文 | 可选韩文字符集（Window/fontlist_cjk） | 音节不缺 | fonts::KOREAN、FALLBACK | 有。未查本机字库 | 3 | 3 |
| 50 | 输入内容含表情 | 应用可请求表情字体（glyphs/mono） | 表情可辨认 | fonts::EMOJI、glyphs | 部分。可找本机字形，未核组合序列 | 4 | 2 |
| 51 | 另存为 PDF | 打印 DC 可向文件输出（StartDocW） | 多页可搜文字 | print、cocoa/pdf.m、补丁 0330 至 0332 | 有。沿用[打印报告](print.md)，本轮未动 | 4 | 4 |
| 52 | 按地区显示日期和数字 | 用户默认区域用于 GetDateFormatEx、GetNumberFormatEx（MS-LCID） | 香港英语、拉美西语不落到别区 | nls::own_language、nt/language::language_id、calls::query_default_locale | 测。固定号映射，未同步 Mac 单独定制的格式 | 5 | 3 |
| 53 | 语言标签另带日历或私用信息 | LCID 中的地区有固定含义（MS-LCID，标签按 BCP 47 分段） | 日历键 ca 不变成加拿大 | nt/language::language_id | 测。遇扩展就停，未把日历偏好传给程序 | 5 | 3 |
| 54 | 看当地时间和夏令时 | GetLocalTime 用当前偏差，GetDynamicTimeZoneInformation 另给规则 | 与菜单栏时间一致 | calls::zone、zone::current、nt/zone::time_of_day | 测。合成偏差，未换系统时区 | 5 | 4 |
| 55 | 手动改钟后刷新 | WM_TIMECHANGE 通知顶层窗口 | 不重开日历 | cocoa/changes.m、calls/changes::clock_changed、calls/send::notify_later | 测。到队列，须先建过 Mac 窗口 | 3 | 4 |
| 56 | 改钟时正等提醒 | SetWaitableTimer 绝对时间跟系统钟，相对间隔不变 | 提醒跟着新时间 | calls/changes、nt/wait/sleep::changed、nt/timer::State::rebase | 测。唤醒记号和到期规则分别核过，没拨钟 | 3 | 4 |
| 57 | 旅行只换时区 | 可重新查动态时区，随之发哪些消息等答案 | 日程跟着换区 | zone::current、calls::fill_zone、cocoa/changes.m | 部分。查询重算，没有单独订阅换区，dailychange.c | 3 | 3 |
| 58 | 进程运行时换地区 | 应用可处理 WM_SETTINGCHANGE 再查用户区域 | 新格式及时出现 | nls::own_language 使用 OnceLock，remembered 核对设置时间 | 部分。新进程能重查，当前首选语言缓存不刷新 | 2 | 3 |
| 59 | 合盖睡醒后接着下载 | Winsock 的旧连接可能报错，应用决定是否重连（recv、connect） | 断了有反馈 | net、net/mac::connected、engine 的 kqueue | 部分。能交套接字结果，没看到替应用重连，未试睡醒 | 4 | 4 |
| 60 | 在两个无线网间切换 | 地址变化可订阅（NotifyUnicastIpAddressChange） | 新连接能查新地址 | adapters::listen、changed、calls/adapters | 测。只测路由和地址报文，没切无线网 | 4 | 4 |
| 61 | 在公司用系统代理 | WinHttpGetIEProxyConfigForCurrentUser 可读用户配置 | 跟系统代理及例外 | Wine winhttp/session.c、wininet/internet.c | 试做。[ADR 0347](../adr/0347-system-proxy.md) 已接 Mac 配置、例外和变化通知，待配套运行时实测 | 4 | 4 |
| 62 | 访问有证书的网站 | 验链用信任根（CertGetCertificateChain） | 合法证书按信任设置处理 | Wine crypt32/rootstore.c、unixlib.c 的 load_root_certs | 有导入路径。未读钥匙串，未验信任结果 | 4 | 4 |
| 63 | 连加密服务 | Schannel 通过安全上下文协商（InitializeSecurityContext） | 能建连接，失败有提示 | Wine secur32/schannel_gnutls.c、base/deps.sh、unix_libraries | 有接线。未联网 | 4 | 4 |
| 64 | 开始播放时选默认输出 | GetDefaultAudioEndpoint 区分输入输出 | 使用当前扬声器 | Wine winecoreaudio.drv/coreaudio.c 的 DefaultOutputDevice、mmdevapi/devenum.c | 有枚举路径，未出声 | 4 | 3 |
| 65 | 播放中换声音设备 | 已注册的客户端可收 OnDefaultDeviceChanged | 及时切换输出 | Wine mmdevapi/devenum.c 的 notif_thread_proc、notify_if_changed | 部分。监看注册表，没看到 CoreAudio 默认设备变更接入 | 4 | 4 |
| 66 | 拔掉耳机 | 端点变化后应用可重开流（IMMNotificationClient、IAudioClient） | 有机会暂停，别突然外放 | Wine winecoreaudio.drv/coreaudio.c、mmdevapi/devenum.c | 部分。旧流怎么走未验，不能承诺自动暂停 | 4 | 4 |
| 67 | 选麦克风开始录音 | 录音走 eCapture 和 IAudioCaptureClient | 先见系统授权 | Wine winecoreaudio.drv/coreaudio.c 的 capture 授权、ca_capture_cb | 有请求路径。未触发授权或采集 | 3 | 4 |
| 68 | 用触控板斜向滚动 | WM_MOUSEWHEEL 和 WM_MOUSEHWHEEL 分轴 | 小位移能攒起来 | cocoa::take_event、calls/trackpad::Motion::take | 测。两轴、余量及反向 | 5 | 3 |
| 69 | 松手后惯性滚动 | 滚轮消息有目标窗口（WM_MOUSEWHEEL） | 惯性不要跑到旁边 | calls/trackpad::trackpad、Motion::take | 部分。代码沿用原目标，测了余量续接 | 4 | 2 |
| 70 | 两指捏合缩放 | 程序可按 MK_CONTROL 处理滚轮（WM_MOUSEWHEEL） | 缩放后 Ctrl 不粘住 | cocoa/macfeel::magnify、mac_input/command::zoom | 测。只验证借键和归还 | 3 | 2 |
| 71 | 按鼠标侧键前进后退 | WM_XBUTTONUP 默认可转 WM_APPCOMMAND（Window/sd_x1） | 第四、五键可用 | cocoa::take_event、nt/input::Button、calls/defwnd::default_small | 有。编号 3、4，额外键未映射 | 3 | 2 |
| 72 | 游戏用相对鼠标 | 登记后通过 WM_INPUT 读 RAWMOUSE（Window/rawin） | 转身不受屏边限制 | cocoa::take_event 的 Delta、calls/raw、nt/raw_input | 有。未验游戏 | 2 | 4 |
| 73 | 插手柄玩游戏 | XInputGetState 查询连接和按键 | 插入可用，拔出能察觉 | Wine winebus.sys/bus_sdl.c、base/deps.sh、unix_libraries | 部分。找到 SDL 总线接线，未核从设备到 XInput 的整条路 | 2 | 4 |
| 74 | 拔掉电源适配器 | WM_POWERBROADCAST 的 PBT_APMPOWERSTATUSCHANGE 提示重查 | 及时改用电池模式 | cocoa/changes.m、battery::sample、calls/changes::power_change | 测。模拟拔插与充电转变，没插拔实物 | 3 | 3 |
| 75 | 低电量时保存进度 | GetSystemPowerStatus 给电量和标志，保存由应用决定 | 电量下降有机会保存 | calls/system::power_facts、nt/electric、Wine kernel32/powermgnt.c | 测。模拟百分比变化，未同步 Mac 低电量模式开关 | 3 | 3 |
| 76 | 演示时暂不息屏 | SetThreadExecutionState 可维持显示 | 结束后恢复省电 | calls/session::set_execution_state、nt/power、power::apply | 有。按线程合并请求 | 3 | 3 |
| 77 | 合盖再开盖 | WM_POWERBROADCAST 区分挂起和恢复（PBT_APMRESUMEAUTOMATIC） | 后台醒和人回来分开 | cocoa/sleep::notice、calls::mac_input 的 Power | 有。沿用已有实现，未动未试 | 4 | 3 |
| 78 | 快速切换用户 | 登记过的窗口收 WM_WTSSESSION_CHANGE（WTSRegisterSessionNotification） | 暂停当前会话工作 | Wine wtsapi32/wtsapi32.c 的两个注册入口 | 缺。都直接返回 TRUE，没登记 | 2 | 3 |
| 79 | 托盘气泡通知 | Shell_NotifyIconW 带 NIF_INFO | 出现在通知中心，遵守授权 | calls/tray、cocoa/notifications.m 的 keainie_balloon | 有。只请求提示，不请求声音 | 3 | 3 |
| 80 | 点通知回到程序 | NIN_BALLOONUSERCLICK 通知拥有者（tray） | 点击有响应，撤回的不再响应 | cocoa/notifications.m 的 report、withdraw，calls/tray::balloon_event | 有。按活动标识过滤，未点真实通知 | 3 | 3 |
| 81 | 后台程序求关注 | FlashWindowEx 可闪任务栏按钮 | Dock 图标跳动 | calls/session::flash_window | 部分。转成 Dock 提醒 | 3 | 2 |
| 82 | 深浅色自动切换 | 应用可盯注册表偏好（RegNotifyChangeKeyValue） | 随系统外观 | cocoa/macfeel::opened、apply，calls::run_events | 部分。更新应用偏好，窗口自身是否重画由程序决定 | 4 | 2 |
| 83 | 退出仍有未存内容 | 窗口可处理 WM_CLOSE，结束会话可答 WM_QUERYENDSESSION | Command-Q 给保存机会 | cocoa 的 terminate、calls::part、post_close、nt/session | 有。分开处理退出与注销，未关实际程序 | 5 | 5 |

## 证据和复测

- 盘符、删除和窗口广播分别对照 [drives](../../tools/nt-answers/drives/windows-2025.tsv)、[deleting](../../tools/nt-answers/deleting.windows-2025.txt)、[broadcast](../../tools/nt-answers/broadcast/windows-2025.tsv)。广播的三次 hits 都是 `1 0 0`。原有 [placement](../../tools/nt-answers/placement/windows-2025.tsv) 只够说明长度和一般摆放。按文件名找到 Wine 的入口只用于确认当前代码路径。
- [ADR 0340](../adr/0340-daily-names.md) 记录名称和地区，[ADR 0341](../adr/0341-clock-and-power.md) 记录通知。未改借来的源码，没占 Wine 补丁号。
- 先加测试。缺接口的两项先编出 E0599、E0425，再用空实现核对确实失败。下面是原输出摘行，文件名和行号略去。

```text
assertion `left == right` failed: en-u-ca-gregory
  left: Some(4105)
 right: Some(1033)
assertion `left == right` failed: en-HK
  left: Some(1033)
 right: Some(15369)
test calls::changes::tests::power_changes_reach_the_window_once ... Error: "没收到电源消息"
assertion `left == right` failed: NUL.txt
    calls::clipboard::paste::tests::a_backslash_inside_a_mac_name_is_not_a_folder
    calls::clipboard::paste::tests::pasted_files_keep_their_names_or_the_whole_list_is_refused
```

不开窗，固定英语和 UTC。原生未优化测试，每组九轮排序取中位数。每轮标签 40 万个，粘贴一万次，每次两个已映射文件，读钟、读区域各 50 万次，取空队列、填电池结构各 10 万次。基准是 language::daily::tag_cost、calls::clipboard::paste::tests::paste_cost、calls::changes::daily_cost。单位均为纳秒。前后数字只说明这些函数，没量系统剪贴板、IOKit 查询、图形程序第一次创建窗口的订阅成本或整机电耗。

| 每次 | 改前 | 改后 |
|---|---:|---:|
| 解语言标签 | 942 | 698 |
| 两个文件生成 DROPFILES | 9183 | 8425 |
| 读钟 | 35 | 35 |
| 读缓存区域 | 16 | 15 |
| 空队列取事件 | 195 | 194 |
| 填电池结构 | 75 | 73 |

```text
每个语言标签（纳秒）[940, 940, 941, 942, 942, 947, 947, 963, 968]
每个语言标签（纳秒）[690, 691, 694, 697, 698, 698, 707, 718, 719]
粘贴两个文件（纳秒）[9091, 9135, 9160, 9171, 9183, 9194, 9233, 9255, 10425]
粘贴两个文件（纳秒）[8287, 8373, 8392, 8403, 8425, 8426, 8463, 8483, 8487]
```

沙盒不准调进程优先级，原命令输出 `nice: setpriority: Operation not permitted`，nice 随后自行运行了命令。没再尝试设置优先级，没提权。编译均限制四个作业，关闭增量和开发、测试调试信息，离线复用 target-cx。只跑定向检查。项目全套脚本会访问工作目录外的运行时和系统资源，超出这轮范围。

底座工作区的 `cargo fmt --all --check` 通过。base-host 和 base-nt 的 `clippy --lib --tests -- -D warnings` 在原生和 x86_64 下都通过。下面先列两次 Clippy 结束行，再列测试结果。每种架构依次是 host 和 nt。计时的三项默认忽略，前面的数字另带 --include-ignored 跑。原生还查了剪贴板、快捷键、网卡报文和显示器，x86_64 是较小的同组回归。

```text
    Finished `dev` profile [unoptimized] target(s) in 13.86s
    Finished `dev` profile [unoptimized] target(s) in 13.62s
test result: ok. 24 passed; 0 failed; 2 ignored; 0 measured; 591 filtered out; finished in 0.01s
test result: ok. 23 passed; 0 failed; 1 ignored; 0 measured; 980 filtered out; finished in 0.01s
test result: ok. 8 passed; 0 failed; 2 ignored; 0 measured; 712 filtered out; finished in 0.01s
test result: ok. 15 passed; 0 failed; 1 ignored; 0 measured; 988 filtered out; finished in 0.00s
```

最后只尝试暂存这轮的 21 个文件。沙盒拒绝创建 `.git/index.lock`，git add 退出 128，错误末尾为 `Operation not permitted`。停在这一步，没暂存、没提交。

## 等答案，怎么试

三份题均用公开接口、无参数、无可见窗口。用 i686 和 x86_64 两套 MinGW 分别加 `-std=c11 -Wall -Wextra -Werror -luser32` 已编过，没在 Windows 跑。要保留两种位数的 stdout。

1. [dailyplace.c](../../tools/nt-answers/dailyplace.c) 比普通窗口和工具窗口。先单屏，再让第二块屏在左边重跑。看完全离屏和仅剩一列像素时的 rect、normal。
2. [dailyedit.c](../../tools/nt-answers/dailyedit.c) 在隐藏的多行 EDIT 里拖出下边。比较 move、still250、still1000、again 和 up。若 capture 没成立，不能据此断言真实拖选不会滚。
3. [dailychange.c](../../tools/nt-answers/dailychange.c) 每次听 25 秒。先空跑，再在允许的测试机上分别只换时区、只插拔电源。题本身不改设置。看 001e、001a、0218 和当时的电源字段。没发生外部变化的记录只当对照。

Mac 手验用从此克隆编出的底座和单独的测试环境。先开有可见窗口、会记录消息的测试程序，让同进程隐藏顶层、子窗口也记消息。插拔电源后查 0218 的 wParam 是否为 10，主动再查电源。系统校时通知到来时查 001e，两项参数均为 0。只建隐藏窗口不会装这批 Mac 观察者。另从访达向程序粘贴共享目录里的两个普通文件，再混入 NUL.txt 或尾点名，应整批不给文件列表。换语言测试另开进程，分别给 KEAINIE_BASE_LANG 传 en-HK、es-419，核对默认号 3c09、580a。以上均待实机核对。

## 打开、另存为的名字太长、地方不够（2026-12-27 补上）

老式接口（GetOpenFileName）多选时，程序给的地方不够，W 版照样往里写、写过界，A 版截断了还答成功；编辑框里打进比 260 长的名字、或加上后缀以后超出的，也写过界。补丁 0433 改成照微软 OPENFILENAME 的说明：多选放不下就关掉、答 FALSE、CommDlgExtendedError 答 FNERR_BUFFERTOOSMALL，头两个字节写要多大；名字太长的说名字不对、留在对话框里。两条反斜杠起头的网络路径以前会被换掉头两个字，现在原样用。测试是 `base/tests/daily-dialog.{c,py}`：先用 `python3 -I base/tests/daily-dialog.py <Wine 源码> <夹>/daily.inc` 取出两段函数，再 `clang -fshort-wchar -w -fsanitize=address,undefined -I<夹> base/tests/daily-dialog.c`，原来 7 处不对，现在 0。取完整路径一次从 0.025 微秒变成 0.079 微秒，按一次「打开」才做一回。

## 第三遍：第一次用的头一小时

2026-12-27，起点 `abaca2db`。按 README「进度」看试验底座。假定已在 App 里选到底座。顺着代码走 13 步，没装软件、碰浏览器、开窗口、出声或接设备。
前两遍的[按键和 Mac 手感](macfeel.md)、上表的单项功能直接引用。这里只追两步接起来会怎样，例如装完去哪里找、拖来改过再退、窗口变了程序知不知道。上表 27、28 的旧缺口参看 [0339](../adr/0339-per-monitor-dpi.md)、[0345](../adr/0345-daily-placement.md)，另存为看 [0350](../adr/0350-file-panels.md)。

按改前的缺口算。疼 5 是可能丢稿或动错文件，4 是办不成，2 是别扭。面按**会碰到该条件**的软件估，5 几乎所有普通窗口程序，4 多类桌面程序，3 几个大类，2 一类，1 少数特例。量 1 改局部判断，2 接现成模块，3 改一整个模块，4 跨模块或进程，5 牵涉设备、授权或持久数据。估计没有装机样本。旧功能没发现新缺口就不打分。路径缩写同上表，B 号见 [BACKLOG](../../BACKLOG.md)。

| 步骤 | 在 Mac 上想看到什么 | Windows 依据 | 从哪里走，改前和现在 | 疼 × 面 ÷ 量＝分 |
|---|---|---|---|---|
| 1 双击 exe | 下载提示后能认出程序 | CreateProcessW，启动进程与出现窗口是两件事 | `apps/macos/main.swift::prepare` 查下载标记，`open --events` 经管理器 `open::plan_file`、`choice::usable` 和 `keainie-wine/base::program`。已有环境沿用原运行时。控制台类程序又开窗口，头一次程序坞可能显示底座名，见 B145② | 2×2÷4＝1 |
| 2 安装 | 安装完就能找，别漏掉后台才装好的 | msiexec /i，Windows Installer 返回 3010 表示成功但需重启 | 管理器 `post_install::run` 前后比 `shortcuts::all` 再发布，另看 `wants_restart`。父进程早退、子进程稍后才写快捷方式，仍可能比早了，见 B142⑥ | 4×3÷4＝3 |
| 3 找到它，装在当前用户目录 | 能从 Mac 图标再打开 | [MS-SHLLINK] 2.1.1、2.5.4，KNOWNFOLDERID | `keainie-core/lnk::parse` 原来跳过环境块，`shortcuts::app` 也不认用户目录变量。**已补**只有环境块给目标的情形，建图标和底座内直接打开都展开已知目录。不同目标相互冲突的留题 | 4×3÷2＝6 |
| 3 找到它，分清启动和移除 | 不会点到卸载命令 | Uninstall Registry Key、真机 Reg/spell_other | `shortcuts::uninstall_strings` 漏掉大小写不同的值名。**已补**整名比对，程序和参数都对上才滤掉。误点有移除风险，没执行卸载 | 5×1÷1＝5 |
| 4 存到桌面 | 访达能马上找到 | FOLDERID_Desktop 默认在用户目录，OPENFILENAMEW 交所选路径 | `nt/system_keys`、`nt/start::default_folders` 的 Windows 桌面在环境里。走 `calls/panels::selected` 原生另存为时可明确选 Mac 桌面，受共享规则限制。程序自画的「桌面」仍可能只写 C 盘 | 2×4÷4＝2 |
| 5 从下载的压缩包拖文件 | 解开后拖哪一份就打开哪一份 | IDropTarget::DragEnter、DROPFILES、NtQueryAttributesFile/other_case_sensitive | 先在访达解开。管理器 `archive::unpack` 只管打开包，直接拖包交的是包。`cocoa/file_drop` 到 `calls/file_drop::{route_drag,perform_drag}`，同名挂载盖住原目录时会交错路径。**已补**悬停查已有盘，松手查全批，有一项对不上就不交 | 5×1÷1＝5 |
| 5 拖来的是临时生成的文件，改后退出 | 保存的内容下次还在 | SetFileTime 允许恢复写入时间，Apple stat(2) 另有状态改变时间 | `calls/file_drop/content::Folder`、`files/remains::identity` 原来会清掉等长改写又还原时间的稿子。**已补**两条清理路径都看状态改变时间。保留位置在环境临时目录，仍需另存才能放上桌面 | 5×2÷1＝10 |
| 6 拖窗口右下角 | 里面的内容跟着排 | SetWindowPos、WM_SIZE、真机 Window/resize | `cocoa/macfeel.m` 只报移动的左上角。**已补**移动和改大小都交内容区，`nt/queue` 合并相邻同窗通知，`calls/dpi::display_event` 让普通可调整窗口走原有窗口过程。异形、逐像素分层窗口不套这条尺寸规则 | 4×5÷2＝10 |
| 7 全屏看视频 | 画面铺满，退出恢复原大小 | SetWindowPos、WM_SIZE，解码能力另看媒体类型 | `cocoa::toggleFullScreen:` 对应的原生变化共用第 6 步，程序自己铺满时 `calls::check_covering` 管菜单栏和程序坞。B136 的 32 位 H.264 解码、B144 的部分 AVI 黑屏独立存在 | 4×2÷5＝1.6 |
| 8 多窗来回切 | 切同一应用的文档时不跳到工具窗 | ShowWindow、SetForegroundWindow | 沿用前两遍的系统切换键。`cocoa/dock::cycle` 和 `calls/dock::{eligible,choose_window}` 管本进程的可用顶层窗，菜单选中最小化窗会还原。多个进程各开一窗不会自动合成同一份列表 | 2×3÷4＝1.5 |
| 9 截图 | 系统截屏照用，受限内容按要求隐藏 | SetWindowDisplayAffinity 区分 WDA_MONITOR 与 WDA_EXCLUDEFROMCAPTURE | `mac_input/command` 把系统键留给 Mac。`calls/odds::set_display_affinity` 两种限制都交 `set_shared(false)`，B139③。未验证系统能否隐藏，不能承诺防截 | 4×1÷5＝0.8 |
| 10 字太小 | 只放大字，版面仍能用 | SystemParametersInfoForDpi、NONCLIENTMETRICS | `nt/params::{ui_font,nonclient}` 按 DPI 缩放，`display::forced_scale` 的一倍、两倍会改变整套尺寸。文档缩放还看程序，没找到独立的全局文字滑杆 | 2×4÷4＝2 |
| 11 接投影仪再拔掉 | 拖过去清楚，拔掉找得回 | WM_DISPLAYCHANGE、WM_DPICHANGED | `cocoa/macfeel.m` 收屏幕参数变化，`display::refresh` 和 `calls/dpi` 重查显示器、位置和倍数。B161 的混合倍数实屏、交换链清晰度仍待验，定位沿用 dpiscreens.c 的待答题 | 2×3÷5＝1.2 |
| 12 合盖再开 | 回到原文档或继续播放 | WM_POWERBROADCAST，挂起、自动唤醒、用户回来 | 沿用前两遍，`cocoa/sleep::notice` 建窗后按事件送 4、18、7。是否真睡看系统，播放器能否重开设备还要实测 | — |
| 13 卸载 | 只移走选的应用，留下文稿 | Uninstall Registry Key 给单项卸载命令 | `apps/macos/Installed.swift` 的 `uninstallQuestion` 提醒同环境的其他图标，`uninstallArguments` 仍走 `env delete --launchers`。整个环境连 Windows 桌面一起进废纸篓。第 3 步过滤图标不改变这里 | 4×3÷5＝2.4 |

最高五项是临时稿、拖边、用户安装图标、同名挂载、卸载命令。两项 5 分只在少数条件下发生，能用局部判断拦住。依据、改动边界和剩下的时间精度、校验后再换文件的风险见 [ADR 0353](../adr/0353-first-hour.md)。没有改借来的模块，补丁号 0500～0509 留空。无新增界面字串，30 份语言文件不动。

### 先写测试看它错在哪

真 Windows 2025 的原记录节选，见 [window](../../tools/nt-answers/window/windows-2025.tsv)、[regshare](../../tools/nt-answers/regshare/windows-2025.tsv)。

```text
Window/resize	0046 0024 0083 0085 0014 0047 0005(0:384x261)
Reg/spell_other	Model,after, 259 | 259
```

先加 `first_hour` 测试。依次是被盖住的文件在松手和悬停时都被接收、正常退出后读不回改稿、直接调遗留清理也没留下改稿。最后一项不用发信号。测试输出节选：

```text
  left: (true, true, true)
 right: (false, false, true)
Error: Os { code: 2, kind: NotFound, message: "No such file or directory" }
  left: false
 right: true
```

窗口旧入口只收坐标，先报类型错。只接上新参数、仍取左上角，外框没变。另两题用拼出的快捷方式、导出的注册表值和测试目录。

```text
expected `(i32, i32)`, found `Rect`
  left: Rect { left: 100, top: 100, right: 500, bottom: 400 }
 right: Rect { left: 100, top: 100, right: 620, bottom: 480 }
test shortcuts::tests::first_hour_remover_is_not_an_app ... FAILED
test shortcuts::tests::first_hour_user_install ... FAILED
Error: 没找到看图程序
```

### 修后怎么验

只在本克隆跑。`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`，`CARGO_TARGET_DIR=$PWD/target-cx`，`KEAINIE_BASE_HEADLESS=1`，`KEAINIE_HOME` 在产物目录下新建的 `hour`，底座目录为其下的 `base`，临时目录用 `target-cx/tmp`。设 `KEAINIE_BASE_TEST_DISPLAYS=1,2`、`KEAINIE_BASE_LANG=en-US`、`TZ=UTC`。编译用 `nice` 和 `-j 4`，Cargo 离线锁版本。沙盒拒绝调整优先级，未重试或提权，`nice` 自身继续执行了命令。整套 `scripts/check.sh` 会跑全量工作区、脚本自测和外部组件检查，本轮受目录、离线和体积限制，只跑以下范围。

两个工作区 `cargo fmt --all --check` 通过。Clippy 开 `-D warnings`，管理器 `keainie keainie-core --all-targets`，底座 `base-host base-nt --lib --tests` 本机和 x86_64 各一次。为过本机非测试库检查，另给 `pipes/names::sweep_all` 加上与调用方一致的测试或 x86_64 条件。输出节选：

```text
nice: setpriority: Operation not permitted
    Finished `dev` profile [unoptimized] target(s) in 3.76s
    Finished `dev` profile [unoptimized] target(s) in 11.59s
    Finished `dev` profile [unoptimized] target(s) in 13.23s
```

测试单线程。顺序是 `keainie-core` 的 `lnk::tests::`、`keainie` 的 `first_hour shortcuts::tests::uninstall_commands`、底座两库的 `first_hour calls::dpi:: calls::panels:: calls::file_drop:: queue::tests:: cocoa::macfeel::`、另跑前面跳过的计时和 `base/tests/panels.mk sequence` 面板替身，最后在 `base` 跑 `nice cargo test --offline --locked -j 4 -p base-host --target x86_64-apple-darwin --test windows -- first_hour set_window_pos_resizes --test-threads=1`。

```text
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 80 filtered out; finished in 0.23s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 157 filtered out; finished in 0.01s
test result: ok. 27 passed; 0 failed; 2 ignored; 0 measured; 687 filtered out; finished in 0.11s
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 973 filtered out; finished in 0.02s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 715 filtered out; finished in 1.42s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 715 filtered out; finished in 0.01s
test first_hour_frame_reaches_window ... ok
test set_window_pos_resizes ... ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 52 filtered out; finished in 0.10s
586	target-cx
```

`du -sm` 计 586 MiB。本机替身按一倍、两倍查外框，没窗口过程，缩回前按普通边框补客户区。x86_64 测试从 `queue_native_frame` 送入，经过取消息和测试窗口过程，核对 `WM_SIZE` 以及 384×261、304×201 两次客户区。没替 AppKit 发真实通知。

代价用 `first_hour_drop_cost` 量。未优化，本机同一已映射 S 盘上两个文件，建计划到交出，每轮 1000 次，七轮按每次耗时排序。前后中位数 113.226 → 184.598 微秒，多 71.372 微秒。没算访达、解压、应用读文件和实际拖动。

```text
拖入两项（纳秒）[112494, 112854, 112919, 113226, 113585, 113678, 115430]
拖入两项（纳秒）[164214, 164450, 177497, 184598, 202464, 221517, 308519]
```

### 留给真机

微软 [MS-SHLLINK] 给了各段格式。环境块、相对路径、LinkInfo 同时存在且指向不同目标，`IShellLinkW::GetPath` 两种读法和 PreferEnvironmentPath 合起来怎么选，没把握。**没加新的冲突选择规则**。[firsthour.c](../../tools/nt-answers/firsthour.c) 只构造内存流，进程内设变量，不保存、不 Resolve、不开目标。已用 i686 和 x86_64 两套 MinGW 加 `-std=c11 -Wall -Wextra -Werror -O1`、链接 `-lole32 -luuid` 编过，没在 Windows 跑。请在真 Windows 各跑一遍，无参数，带回系统版本和两份各 16 行的标准输出，保留失败码。

Mac 还要手验安装后第一次从图标和环境里的快捷方式启动、拖入解出的文件和浏览器现场交出的稿子、另存到访达桌面、连续拖边和绿钮进退全屏。投影、受限截图、合盖恢复沿用前两遍的实机清单。

### 本地提交

只对这轮的 21 个文件执行 `git add`，退出 128。沙盒拒绝写索引，停在这里。未暂存、未提交。

```text
fatal: Unable to create '/private/tmp/claude-501/s/818295191470/scratchpad/ag/cx/d/.git/index.lock': Operation not permitted
```

## 第四遍

2026-12-27，起点 `5f013922`。依 README「进度」只算这个克隆里的试验底座。对照[按键和 Mac 手感](macfeel.md)、上表 83 件事、另存为和第三遍 13 步。沿用第三遍的疼、面、量，按触发条件估面，没有装机统计。相同原因合并，已接通而只差实机验收的另列。做了前四项，依据和边界见 [ADR 0372](../adr/0372-first-hour-four.md)。

| 原表、具体条件 | 疼 × 面 ÷ 量 | 这次核到哪 |
|---|---:|---|
| 68、69 斜滚后松手时光标刚好到了另一窗 | 3×3÷1＝9 | 已补。原先结束事件重新找窗口，两轴余量丢掉，接着的惯性去了邻窗。现在结束沿用原目标，取消或目标消失就清空 |
| 41、42 粘贴多选里有同名挂载挡住的文件 | 5×1÷1＝5 | 已补。借用拖入时的顺查。任一项已消失、被遮住或末项是符号链接，整批不交普通文件表。粘贴不增加盘符 |
| 45、第三遍第 5 步 已共享目录本身含问号 | 4×1÷1＝4 | 已补。原先连盘根以前也照 Win32 名字查。只要问号没有落进盘内，就可以交。原生文件面板共用。仍提前拦反斜杠，未共享时规则不变 |
| 44 只带 TIFF 的截图，接收方只取注册 PNG | 4×2÷2＝4 | 已补。问格式时列出，到取时才转。原 PNG 优先。内存图核对了透明像素和 Display P3 配置，未真截屏 |
| 65、66 切设备后旧接口刷新 | 4×4÷5＝3.2 | [0346](../adr/0346-audio-routing.md) 已接通知，WinMM 编号表和实际开流仍归 B166 |
| 第三遍第 2 步 子进程晚写快捷方式 | 4×3÷4＝3 | 管理器比较时点，B142⑥ |
| 38 拖选到边缘停住 | 2×4÷3≈2.67 | 继续等 dailyedit --measure 的字宽、原点，B165 |
| 第三遍第 13 步 只卸一项保留同环境其他内容 | 4×3÷5＝2.4 | 仍按环境移走，涉及安装清单、存档和用户选择 |
| 57 只换时区 | 3×3÷4＝2.25 | 沿用 dailychange 题，不推测消息顺序 |
| 第三遍第 4、10 步 自画桌面、单独放大文字 | 各 2×4÷4＝2 | 仍受共享界线和应用排版限制 |
| 17、33 网络共享重定向、切显示模式；第三遍第 7 步 全屏时部分视频黑屏 | 各 4×2÷5＝1.6 | 分属网络盘、显示器和解码，原生全屏改尺寸仍走上轮路径 |
| 78、第三遍第 8 步 快速切用户、跨进程窗口菜单 | 各 2×3÷4＝1.5 | 缺会话通知和跨进程列表。程序坞同进程筛选、前后切换单测通过 |
| 第三遍第 11、1、9 步 混合倍数、首次程序坞图标、受限截图 | 1.2、1、0.8 | 分别沿用 B161、B145②、B139③，没接屏、没实截 |

35 的 Cmd+A/C/V/X/Z/Y/F/S 和按住 Shift 再按左、下、右、上，旧实现已经通过新增的连续按键题。按 Apple《Mac 键盘快捷键》与微软 Virtual-Key Codes 核对送出的键。横向送 Home、End，纵向带 Ctrl。只测按键序列，表格和编辑器收到以后怎样处理仍由控件决定。没有根据软件名改键。第 8 项打开方式沿用 [0349](../adr/0349-base-open.md)，本次只用替身验定位和坏批次。27、28、61 后续分别见 0339、0345、0347。

### 先复现再改

旧代码先把原来的选窗式子移到 destination 以便单测。以下依次为松手、挂载、TIFF 和三件拖入的实测摘行。

```text
  left: 22
 right: 11
assertion failed: hidden.is_none()
Error: "没报 PNG"
  left: None
 right: Some(["S:\\表一é.txt", "S:\\表二e\u{301}.txt", "S:\\图😀.png"])
```

修后把拖入扩到倒序 64 件，中文和表情后交替用 NFC、NFD，按各项实际路径核对次序。再混入盘内问号，整批拒绝。粘贴测试另把第二件删掉、重建、盖上有同名文件的挂载，第一件始终有效。没拿两种拼法当两个必定能共存的文件。

x86_64 用两个无界面的测试窗口，指针在第一窗时两轴各半格，到第二窗上方再送零位移结束和两轴惯性。经 PeekMessage 取到第一窗 WM_MOUSEWHEEL +120、WM_MOUSEHWHEEL -120，新手势第二窗 WM_MOUSEHWHEEL +120。无实物触控板输入。

### 文件核对花多久

本机 aarch64 未优化，同一个已映射的盘，每轮 1000 次，七轮或九轮中位数，单位纳秒。粘贴题改为真实的两个空文件，前后用同一批代码测。粘贴 8472 → 59496，多 51.024 微秒，代价包括顺查和取实际路径。拖入从建计划到交付 109020 → 92575。只代表本轮本地文件，没算应用、系统板或网络卷。

```text
粘贴两个文件（纳秒）[8415, 8416, 8431, 8452, 8472, 8507, 8516, 8704, 8832]
粘贴两个文件（纳秒）[58456, 58529, 58866, 59212, 59496, 59609, 59700, 60201, 63989]
拖入两项（纳秒）[107953, 108031, 108955, 109020, 111395, 115058, 122169]
拖入两项（纳秒）[91143, 91491, 92319, 92575, 92653, 92698, 93440]
```

### 第四遍复测

底座工作区，Cargo 离线、`-j 3`，关闭增量、开发和测试调试信息。测试单线程，`KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1`，家、临时目录和假废纸篓在 target-cx，英语、UTC。两种架构都跑了 `cargo clippy --all-targets --target <架构>-apple-darwin -- -D warnings` 和下列定向测试，`cargo fmt --all --check` 通过。

- `base-host --lib` 取 calls 下 clipboard、trackpad、file_drop、dock、panels、workspace，mac_input，cocoa 下 dock、file_drop，以及 pasteboard 中的隔离选择、TIFF 和 P3 测试。两项计时在原生单跑，面板替身用 `make -j 3 -f base/tests/panels.mk sequence BIN=<库测试程序>` 在两边单跑。
- `base-nt --lib` 取 `clipboard:: input:: hotkey::`。x86_64 另跑 `base-host --test windows` 下 `fourth_momentum first_hour_frame stage_command set_window_pos_resizes`。以下依次为原生、x86_64 每边的 Clippy、宿主、NT、面板，最后是窗口题。

```text
    Finished `dev` profile [unoptimized] target(s) in 15.61s
test result: ok. 58 passed; 0 failed; 3 ignored; 0 measured; 677 filtered out; finished in 0.34s
test result: ok. 42 passed; 0 failed; 0 ignored; 0 measured; 972 filtered out; finished in 0.01s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 737 filtered out; finished in 0.08s
    Finished `dev` profile [unoptimized] target(s) in 17.26s
test result: ok. 59 passed; 0 failed; 3 ignored; 0 measured; 793 filtered out; finished in 0.50s
test result: ok. 42 passed; 0 failed; 0 ignored; 0 measured; 972 filtered out; finished in 0.01s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 854 filtered out; finished in 0.09s
test fourth_momentum_reaches_the_original_window ... ok
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 51 filtered out; finished in 0.16s
```

命名板另跑。加了从实际板上把 TIFF、PNG 和两者并存的图都按 PNG 索取的检查。沙盒里第一步就报 `Error: "命名板没有 changeCount"`，没有到这三种图。停在这里，未尝试通用板。沙盒外命令和手验清单见交接。
