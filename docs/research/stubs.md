# 系统库导出了哪些空入口（B209）

按微软公开的 Win32 函数说明和仓库已有的真机答卷核对。先看改后总表（用 `tools/wine-checks/stubs.py` 生成），要找这一轮动到的入口，看前后对照（用 `tools/wine-checks/stubs.py` 生成）和下方的分库实测。补丁 0612～0638，原树到 0611。

## 还要核多少

| 档 | 桌面程序可能在哪儿用 | 改前待核 | 改后待核 | 其中导出桩 | 其中固定返回 | 其余提示和常量 | 另列已核 |
|---|---|---:|---:|---:|---:|---:|---:|
| 一 | 启动、探测机器、文件操作、外壳、设备树、会话等常见路径 | 86 | 23 | 0 | 12 | 11 | 3 |
| 二 | 特定功能、管理和兼容接口，另含其他库的常见查询和创建入口 | 3026 | 3003 | 1685 | 562 | 756 | 31 |
| 三 | 仅序号、内部接口、底层调用、旧组件及尚未细分的长尾 | 28607 | 28605 | 25608 | 1032 | 1965 | 0 |

- 以「库、导出名」为单位，A/W、转发库各记一个。无名入口按序号，括号里保留源码名。同名不同架构不重复计。前后分别命中 31746、31665 个入口，改后分布在 534 个库中。改后待核 31631，包含已经有部分实现的入口。
- 对照表只记分档、线索或处置变化。81 个入口（55 个不同名字）不再命中，31 个导出桩改为固定返回，2 个从固定失败变成部分实现。只加了分支、扫描标记不变的，如 ParseNetworkString 和 GetFileInformationByHandleEx，见下方实测。未命中也可能还缺功能。
- 第一档的导出桩从 10 个降到 0 个，第二档从 1724 个降到 1685 个。第二档中，7 个已停用服务入口按文档返回不支持，列为已核。另 24 个硬件资源入口仅能返回未实现，仍计待核。加上前两档中原先已有的 27 个符合条件的返回，已核共 34 个。
- 第一档取下表对应的桌面场景，函数清单在[扫描脚本](../../tools/wine-checks/stubs.py)的 COMMON。第二、三档用库和名字前缀排查顺序，详见 tier。未采集应用调用频率，未逐条查完其余数万项公开文档。

| 库 | 一档改前 → 改后 | 二档改前 → 改后 | 二档中导出桩 | 二档中固定返回 | 三档改后 |
|---|---:|---:|---:|---:|---:|
| kernelbase | 13 → 4 | 189 → 189 | 43 | 41 | 28 |
| kernel32 | 14 → 4 | 243 → 241 | 84 | 72 | 48 |
| user32 | 3 → 1 | 136 → 136 | 54 | 31 | 148 |
| shell32 | 4 → 1 | 136 → 136 | 67 | 28 | 36 |
| shlwapi | 4 → 0 | 21 → 21 | 3 | 3 | 148 |
| shcore | 2 → 0 | 21 → 21 | 12 | 2 | 100 |
| advapi32 | 2 → 1 | 224 → 222 | 34 | 47 | 23 |
| ole32 | 2 → 0 | 70 → 70 | 31 | 12 | 1 |
| setupapi | 14 → 0 | 325 → 321 | 237 | 47 | 0 |
| cfgmgr32 | 11 → 0 | 149 → 145 | 113 | 24 | 0 |
| powrprof | 5 → 3 | 21 → 21 | 0 | 13 | 0 |
| wtsapi32 | 8 → 5 | 38 → 38 | 2 | 27 | 0 |
| netapi32 | 3 → 3 | 124 → 113 | 62 | 18 | 154 |
| iphlpapi | 1 → 1 | 66 → 66 | 32 | 25 | 33 |

二档待核分布在 167 个库。上面 14 个库占 1740 个入口，其中 774 个仍为导出桩，390 个固定返回。setupapi 和 cfgmgr32 有 350 个导出桩，其中 113 个名字两边都有，合并同名后是 237 个。下一轮先核能否共用实现。其余 153 个库还有 1263 个二档入口。

## 怎么数

扫 wine/src/dlls 下 699 份库导出表，排除 tests 下 15 份测试库。直接标 stub 的 26927 行，按入口合并后 26924 个，逐行反查都在表内。加上转发和导入共 27293 个导出桩。位置从本库目录算起，跨库时带实际定义的库名。
对照用同一脚本扫两遍，改前用工作目录内的源码副本倒序撤掉本轮补丁，没改动的库共用同一份源码。

- 「导出桩」是有效 .spec 行中直接写 stub 的，调用可能进 Wine 的未实现异常。跟踪 .spec 别名、显式转发和 Makefile.in 的 IMPORTS。注释掉的条目不算。
- 「固定返回」是在去掉日志和注释后只剩返回错误，或只设最后错误再返回。单独返回零、空指针等合法值也常见，缺少提示的另标「常量待核」。
- 「直接提示」「部分提示」是实现中出现 stub、not implemented、not supported 等诊断或未实现错误码，有条件分支或部分实现字样时单列。「空实现提示」是只打 FIXME 便结束或直接报成功。
- 用正则定位同目录 C 函数，不展开宏、条件编译、共享源文件、函数指针和跨函数调用链。同名分支或同名导入可能误判，转调普通 C 包装函数也可能漏掉。表是排查线索，不能由候选数推算软件兼容率。
- 「已核」限当前条件。普通桌面进程无[包标识](https://learn.microsoft.com/windows/win32/api/appmodel/nf-appmodel-getcurrentpackageinfo)或[应用标识](https://learn.microsoft.com/windows/win32/api/appmodel/nf-appmodel-getcurrentapplicationusermodelid)，[RegLoadMUIStringA](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regloadmuistringa) 只返回未实现。见 [stubpackage](../../tools/nt-answers/stubpackage.c)。无笔或触摸屏时的返回见 [pointers 真机卷](../../tools/nt-answers/pointers/windows-2025.txt)和 [stubpointer](../../tools/nt-answers/stubpointer.c)。这些条件变化后要重测。

## 按调用场景核对

### 处理器、文件、时间和应用登记

- 0612。按 [GetProcessGroupAffinity](https://learn.microsoft.com/windows/win32/api/processtopologyapi/nf-processtopologyapi-getprocessgroupaffinity) 和[进程第 47 类答卷](../../tools/nt-answers/windows/windows-2025.tsv)换算字节数和元素数。[节点掩码](https://learn.microsoft.com/windows/win32/api/systemtopologyapi/nf-systemtopologyapi-getnumanodeprocessormaskex)、[处理器归属](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getnumaprocessornodeex)和[可用内存](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getnumaavailablememorynodeex)按底座单组单节点回答。[stubcpu](../../tools/nt-answers/stubcpu.c) 空缓冲从 `group/size 0 0 120` 到 `group/size 0 1 122`。
- 0620。[GetProcessWorkingSetSizeEx](https://learn.microsoft.com/windows/win32/api/memoryapi/nf-memoryapi-getprocessworkingsetsizeex) 读进程配额，沿用底座无硬限的标志。[stubquota](../../tools/nt-answers/stubquota.c) 从 `quota/read 0 0 a` 到 `quota/read 1 1 a`。只做查询。
- 0616、0628。按 [FindFirstStreamW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findfirststreamw)、[FindNextStreamW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-findnextstreamw) 取第 22 类快照，用 FindClose 释放。[stubstream](../../tools/nt-answers/stubstream.c) 覆盖空目录、丢失文件、零和三字节文件、流尾。只支持普通文件默认流。按 [GetFileInformationByHandleEx](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getfileinformationbyhandleex) 和 [48、71 类答卷](../../tools/nt-answers/fclasses.windows-2025.txt) 接规范化文件名和大小写属性。[stubfile](../../tools/nt-answers/stubfile.c) 从 0/3 到 3/3。
- 0625。按 [UTC 转本地](https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetotzspecificlocaltimeex)和[本地转 UTC](https://learn.microsoft.com/windows/win32/api/timezoneapi/nf-timezoneapi-tzspecificlocaltimetosystemtimeex) 的 Ex 入口按年取规则。重复小时选夏令时，跳过的小时选标准时。[stubzone](../../tools/nt-answers/stubzone.c) 原先找不到入口，现覆盖跨年、间隙、重复、非法时间和当前时区。未改系统时区。
- 0633。按 [RegisterApplicationRestart](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-registerapplicationrestart) 和 [GetApplicationRestartSettings](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getapplicationrestartsettings) 保存本进程登记，支持替换、按字符报长、短读和撤销。[stubrestart](../../tools/nt-answers/stubrestart.c) 从 2/9 到 9/9。跨进程读取仍返回 E_NOTIMPL，没有重启调度。

### 外壳、图标和路径

- 0614、0631。按 [SHCreateItemWithParent](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateitemwithparent) 合成子项，按 [SHCreateDataObject](https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shcreatedataobject) 生成默认格式。内层对象保留引用，自己的格式优先，附加格式可查询、读取并合并列举。现有枚举器浅拷贝，暂不列举有设备专用 ptd 的内层格式。未测真实拖放或跨进程剪贴板。
- 0615。shlwapi 导入 shcore 的 [SHRegSetPath](https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-shregsetpathw)，只打开已有子键，缩写成功写 REG_EXPAND_SZ，否则写 REG_SZ，都含结尾零。[stubshell](../../tools/nt-answers/stubshell.c) 初版 2/8，补附加格式后 12/12，先释放调用方持有的内层引用再读。
- 0624、0629。按 [OleGetIconOfClass](https://learn.microsoft.com/windows/win32/api/ole2/nf-ole2-olegeticonofclass) 读 DefaultIcon，按 [OleGetIconOfFile](https://learn.microsoft.com/windows/win32/api/ole2/nf-ole2-olegeticonoffile) 查关联类或外壳图标，用现成的图元文件入口画标签。[stubicon](../../tools/nt-answers/stubicon.c) 6/6，只核对象可读可释放，没对比标签画面。
- 0626。按 [SHGetStockIconInfo](https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shgetstockiconinfo) 区分资源号和系统列表索引，返回能独立销毁的图标。[stubstock](../../tools/nt-answers/stubstock.c) 从 1/5 到 5/5。还用 Wine 图标，资源没有对应项时退到文件图标。叠加和选中效果未目测。
- 0632。按 [AssocGetPerceivedType](https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-assocgetperceivedtype)、[外壳列举的四种图片](https://learn.microsoft.com/windows/win32/shell/fa-perceivedtypes)和 [GDI+ 格式](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-using-image-encoders-and-decoders-use)区分内置图片、注册表分类、自定义类别和没有关联。[stubassoc](../../tools/nt-answers/stubassoc.c) 从 0/7 到 7/7。更多内置类型及标志组合待真机。
- 0634。按 [UrlFixupW](https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-urlfixupw) 处理已知协议、缺分隔符和文档列出的 htp、htttp、htpp、mail，支持原地改写。[stuburl](../../tools/nt-answers/stuburl.c) 从 2/9 到 9/9。无法识别时返回 S_FALSE。文档提示启发式可能随版本变化，未扩大到 htps 等有歧义的输入。

### 设备、方向和电源

- 0613。按 [CM_Get_Device_ID_ExW](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_device_id_exw) 的缓冲区约定补实例名和长度查询。按 [SetupDiGetSelectedDevice](https://learn.microsoft.com/windows/win32/api/setupapi/nf-setupapi-setupdigetselecteddevice) 保存列表选中项并在删除时清掉。[stubdev](../../tools/nt-answers/stubdev.c) 14/14，含 A/W、短读、列表类、交叉列表、版本查询和删除。
- 0627、0636。按 [CM_Get_Parent](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_parent)、[CM_Get_Child](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_child)、[CM_Get_Sibling](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_sibling) 读已登记的父子属性。按 [CM_Get_Depth](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_depth) 走到根并防止循环，按 [CM_Get_DevNode_Status](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_devnode_status) 读状态和问题号。[stubtree](../../tools/nt-answers/stubtree.c) 原来找不到兄弟节点，退出 5，现 15/15，含无效实例和成环。按 [CM_Enumerate_Classes](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_enumerate_classes) 分开枚举安装类和接口类。[stubclasses](../../tools/nt-answers/stubclasses.c) 从 0/2 到 2/2。都用本次临时环境的测试数据，不探测真实硬件，不安装驱动。
- 0637。微软规定 Windows 8 起 WOW64 下查[首个](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_first_log_conf)、[下个](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_next_log_conf)逻辑配置、[优先级](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_log_conf_priority)、[资源描述符](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_next_res_des)、[大小](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_res_des_data_size)和[数据](https://learn.microsoft.com/windows/win32/api/cfgmgr32/nf-cfgmgr32-cm_get_res_des_data)及 Ex 版本时返回 CR_CALL_NOT_IMPLEMENTED。[stubresources](../../tools/nt-answers/stubresources.c) 核 12 个名字，经 cfgmgr32 转到 setupapi。64 位也只报告不支持，仍缺资源分配器。
- 0617。按 [GetDisplayAutoRotationPreferences](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getdisplayautorotationpreferences) 保存进程方向偏好，不操作宿主显示器。[stuborient](../../tools/nt-answers/stuborient.c) 2/2。
- 0622、0623。按 [GetCurrentHwProfileW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-getcurrenthwprofilew) 转换现有 Wine 配置名和 GUID，仍是合成配置。按 [PowerDeterminePlatformRole](https://learn.microsoft.com/windows/win32/api/powrprof/nf-powrprof-powerdetermineplatformrole) 和 [Ex](https://learn.microsoft.com/windows/win32/api/powerbase/nf-powerbase-powerdetermineplatformroleex) 在缺少 FADT 时看系统电池。[stubprofile](../../tools/nt-answers/stubprofile.c) 从 3/4 到 4/4。这台底座答无电池，有电池分支待验。

### 会话、本机信息、注册表和地址

- 0618、0635。按 [WTSEnumerateSessionsEx](https://learn.microsoft.com/windows/win32/api/wtsapi32/nf-wtsapi32-wtsenumeratesessionsexw) 和[普通枚举](https://learn.microsoft.com/windows/win32/api/wtsapi32/nf-wtsapi32-wtsenumeratesessionsw)共用一个本机控制台会话，A/W 入口返回对应编码。按 [WTS_INFO_CLASS](https://learn.microsoft.com/windows/win32/api/wtsapi32/ne-wtsapi32-wts_info_class) 查会话号、名称和保留硬件号，旧的时间、字节和帧数查询及无虚拟 IP 时的地址查询报告不支持。[stubsession](../../tools/nt-answers/stubsession.c) 16 行，六个旧查询两种编码从 `session/unsupported 0` 到 `session/unsupported 12`。
- 0619。微软说明 Vista 起不再提供[旧消息](https://learn.microsoft.com/windows/win32/api/lmmsg/nf-lmmsg-netmessagebuffersend)和[警报](https://learn.microsoft.com/windows/win32/api/lmalert/nf-lmalert-netalertraise)服务。[stubretired](../../tools/nt-answers/stubretired.c) 只传空参数，七个入口都返回 50。
- 0630。按 [NetGetJoinInformation](https://learn.microsoft.com/windows/win32/api/lmjoin/nf-lmjoin-netgetjoininformation) 和 [WKSTA_INFO_100](https://learn.microsoft.com/windows/win32/api/lmwksta/ns-lmwksta-wksta_info_100) 让 100～102 级工作站查询看到同一个工作组。沿用环境原有的工作组名。按 [NetSessionEnum](https://learn.microsoft.com/windows/win32/api/lmshare/nf-lmshare-netsessionenum)、[NetFileEnum](https://learn.microsoft.com/windows/win32/api/lmshare/nf-lmshare-netfileenum) 在没有共享服务的环境写回空表，[按客户端查](https://learn.microsoft.com/windows/win32/api/lmshare/nf-lmshare-netsessiongetinfo)和[按文件号查](https://learn.microsoft.com/windows/win32/api/lmshare/nf-lmshare-netfilegetinfo)返回未找到。[stublocal](../../tools/nt-answers/stublocal.c) 11/11。不访问局域网，没测域、远程服务器或真实共享。
- 0621。按 [ParseNetworkString](https://learn.microsoft.com/windows/win32/api/iphlpapi/nf-iphlpapi-parsenetworkstring) 解析完整 IPv4、IPv6 地址与前缀、无作用域的地址和服务，补地址族和端口。[stubip](../../tools/nt-answers/stubip.c) 从 0/15 到 15/15。只解析字面量，DNS 名仍未实现。
- 0638。微软[注册表重定向](https://learn.microsoft.com/windows/win32/winprog64/registry-redirector)说明从 Windows 7 起移除反射，[启用](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regenablereflectionkey)和[禁用](https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regdisablereflectionkey)对反射列表之外的键成功且无作用。底座检查本地键可查询，不切换注册表视图。[stubreflection](../../tools/nt-answers/stubreflection.c) 临时键从 2/4 到 4/4。独立的 RegQueryReflectionKey 输出待真机，未改。

## 余项和复验

一档的 23 个入口归并后是 19 个名字。

- kernelbase、kernel32 各四个。FindFirstFileNameW、FindNextFileNameW 还缺硬链接名枚举，GetSystemFileCacheSize 缺缓存上下限，GetFileInformationByHandleEx 还缺存储和远程协议信息等。
- user32 的 GetPointerDeviceRects 还缺鼠标设备坐标。shell32 的 SHGetPropertyStoreForWindow 当时缺按窗口保存属性，后续 [0535](window-properties.md) 已补同进程读写。advapi32 的 GetCurrentHwProfileA 仍给合成配置。
- powrprof 的 PowerGetActiveScheme、PowerEnumerate、PowerReadFriendlyName 缺实际方案和名称。
- wtsapi32 还缺四个会话通知登记和撤销入口的通知投递，以及 WTSQuerySessionInformationW 的其他信息类。
- netapi32 的 NetGetJoinInformation、NetWkstaGetInfo、NetUserGetInfo 仍缺部分域、远程和级别支持。iphlpapi 的 ParseNetworkString 还缺名称等输入。
- [给真 Windows 的第 80 题](questions-for-windows.md#stubsb209) 收集首个和后续硬链接名、地址前缀、设备矩形、流中 PIDL 编码、文件类别、URL 歧义、反射和会话宽度。不要给真机加底座专用的夹具宏。

本轮 24 份底座题实测 `x86_64 201 行相符`、`i686 201 行相符`。连同两份只给真机的题，去掉夹具宏后两种位数各编过 26 份。真机新题尚无答卷。

在夜间工作目录根运行下列命令。需要已准备好的 wine、rt 和 night-tools，按补丁次序重新编这 14 个库。测试每次只开一个临时家，串行跑两种位数，标准输出和[底座预期](../../base/tests/stubs.expected)逐行比对。预期是本机配置下的小题断言，不当作真 Windows 答卷。

```bash
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
bash night-tools/dll.sh kernelbase kernel32 user32 shcore shlwapi shell32 advapi32 ole32 setupapi cfgmgr32 powrprof wtsapi32 netapi32 iphlpapi
bash base/tests/stubs.sh
TMPDIR="$CARGO_TARGET_DIR" python3 -B tools/wine-checks/test_stubs.py
python3 -B tools/wine-checks/stubs.py wine/src > target-cx/stubs.tsv
cmp docs/research/stubs.tsv target-cx/stubs.tsv
# 如果已经留有本轮改前的同规则清单
python3 -B tools/wine-checks/stubs.py --diff target-cx/before.tsv target-cx/stubs.tsv
```

换底座或合入别的补丁后，源码行号也可能变。对照命令只比较入口、分档、线索和处置。现场限制和 Rust 检查见夜间报告。
