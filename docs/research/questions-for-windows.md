# 留给真 Windows

按「软件覆盖面 × 答案改变实现的可能性」排。两项各 1～5 分，估分依据、旧卷已答项和字段见[核题记录](askpack.md)。
同一问的位数、权限、输入和轮次分行，重复对照不另算问题。每行最后一格是拿到答案后先核的代码。
N、H 分别从 `base/crates/nt/src`、`base/crates/host/src` 起，省略 `.rs`。P 是 `base/wine-patches` 的补丁号。

## 可整包问的题

在仓库根用 `python3 tools/nt-answers/askpack/pack.py target-cx/askpack` 编。只把生成的 `askpack.zip` 带到一次性英文 Windows Server 2025 桌面。
在短 ASCII 路径、本地非压缩 NTFS 新目录解压，用普通账号在 cmd 中运行 `run.cmd`，不要遮挡窗口。36 要已有 100% 缩放。每轮另解一份。只交 answers 目录，另记系统版本、缩放、8.3 名与长路径是否启用。
不改配置。卷名不足七个字、没有双栈等情况注明即可。运行器不会执行下表以外的旧题。

源码列指向打包前的入口。包内 `src/q序号-题名.c` 可单独编，用 MinGW-w64 的 `-std=c11 -O1 -static`，每个库前加 `-l`。无表示无需额外指定。
24 的三位各取 0～3、0～1、0～1，每组单独启动。默认和嵌入 labelgone.rc 的 v6 各一轮。38 的每个输入也各起一个进程。

| 序 | 分 | 问数 | 源码 | 参数 | 库 | 还要问什么 | 答后核哪里 |
|---|---|---|---|---|---|---|---|
| <a id="self-a-007b172"></a>01 | 5×5 | 5 | [postmask](../../tools/nt-answers/postmask.c) | 无 | user32 | 投一条后不碰、看错号、看对号、先读 POST、先读 ALL，两个 QS 位的状态、普通等和可取即醒各怎么变？ | B172 N/queue |
| <a id="self-a-008b133"></a><a id="self-a-013b133"></a>02 | 5×5 | 10 | [askpack/pick](../../tools/nt-answers/askpack/pick.c) | 无 | user32 | 父窗两次只看、Peek/Get 取子孙及剩序、只等孙窗计时器。再比七种 TimerPick，单筛 QS_TIMER、父子、已投 9 号、只看各派发几次？ | B133 N/queue、H/calls/timer |
| <a id="eventpairb131"></a>03 | 5×5 | 8 | [eventpair](../../tools/nt-answers/eventpair.c) | 无 | ntdll | 空、一人、两人单发、错开发、手动，再比报到即连发、稍等连发和混合等待。两次前值、唤醒数、剩余信号各多少？ | B131 N/wait、H/shared/events |
| <a id="self-d-017b200"></a><a id="normnameb200"></a>04 | 5×5 | 9 | [askpack/names](../../tools/nt-answers/askpack/names.c) | 无 | ntdll | 第 48 类布局与截断、零权限、大小写、盘根、目录、管道、只同步、先后改两个硬链接名、POSIX 删除后各答哪个名字？和第 9 类比。 | B200 N/file、H/files/names |
| <a id="self-d-024b137⑤b200"></a><a id="self-d-024b137b200"></a><a id="viewchainb137"></a>05 | 5×5 | 9 | [askpack/views](../../tools/nt-answers/askpack/views.c) | 无 | advapi32 | 根和 Classes 各选默认、32、64，CLSID 的三种选择与从根直开落点和第 7 类标记是否相同？中间键仍共用吗？ | B137 N/registry/view |
| <a id="filesb200"></a>06 | 5×4 | 10 | [askpack/overwrite](../../tools/nt-answers/askpack/overwrite.c) | 无 | 无 | 覆盖传 0、NORMAL、隐藏、系统、两者时旧属性 0～6 的错误、长度、属性各多少？默认流大小写、命名流、枚举顺序、只改大小写、删流后主文件呢？ | B200 N/file、H/files |
| 07 | 5×4 | 10 | [askpack/patterns](../../tools/nt-answers/askpack/patterns.c) | 无 | 无 | 九种掩码（点尾、问号、8.3 等）标准和基本查询各命中哪些、哪些有短名？深路径有无扩展前缀结果相同吗？ | B200 N/listing、N/path、H/calls/find |
| <a id="handsb180"></a>08 | 5×4 | 5 | [handsbatch](../../tools/nt-answers/handsbatch.c) | 无 | user32 | 成批摆子窗，基本、重复替换、拆开位置大小、回调改 x、提前销毁第二窗，合成几次？各拍看到的两个矩形和最终错误呢？ | B180 H/calls、N/window |
| 09 | 5×4 | 8 | [handsdlg](../../tools/nt-answers/handsdlg.c) | 无 | user32 | Tab 入编辑框、回车、再到按钮、回车、折返、倒走、换默认、禁用后回车和跳过，焦点、外框、默认号和命令是否同步？ | B180 user32 对话框、N/control |
| <a id="self-c-020b208"></a>10 | 5×4 | 10 | [pipequota](../../tools/nt-answers/pipequota.c) | 无 | 无 | 字节和消息管道各问空、双向写、读一字节、读完一端、两端读完，第 24 类的可读和可写怎么扣？消息头算吗？ | B208 H/pipes、H/calls/pipe |
| 11 | 5×4 | 8 | [askpack/classes](../../tools/nt-answers/askpack/classes.c) | 无 | 无 | 目录类 29、32、33、50、78～81 各在哪个长度换状态？64、72、80 处哪些是同一个文件号？ | B200 N/listing、H/calls/find |
| <a id="self-d-028b173"></a>12 | 5×4 | 8 | [listpage](../../tools/nt-answers/listpage.c) | 无 | 无 | 第 12、63 类各给一条、两条刚好或少一字节。末尾“中”低字节写了吗？偏移、实际长度和同句柄续查首名呢？ | B173 N/listing |
| <a id="self-d-090b140"></a>13 | 4×5 | 9 | [askpack/tcp](../../tools/nt-answers/askpack/tcp.c) | 无 | ws2_32 | 双栈 TCP 四态。IPv4 补取址 recvfrom、WSARecvFrom 取和不取地址，IPv6 另加 recv、无地址 recvfrom、FIONREAD，各报什么？ | B140 P0643、H/net、N/socket |
| <a id="self-d-088b141"></a>14 | 4×5 | 8 | [two-files/watchroom](../../tools/nt-answers/two-files/watchroom.c) | 无 | 无 | 七字名通知给 25～28 字节，初次调用和先用 64 字节接过短名后各从哪一档收到完整记录？ | B141 N/notify、H/calls/folder_watch |
| <a id="self-d-009b141②"></a><a id="self-d-009b141"></a><a id="b141-子目录硬链接的第三个名字"></a>15 | 4×5 | 10 | [askpack/watch](../../tools/nt-answers/askpack/watch.c) | 无 | 无 | 已有一名再添一名，递归、本层、立即删、加属性和写入各报什么？已有两名再添第三名，另比重名失败和带大小筛选，顺序与重复呢？ | B141 H/watch、N/notify |
| <a id="self-a-020b139"></a>16 | 4×5 | 8 | [reframe](../../tools/nt-answers/reframe.c) | 无 | user32 | 去标题，普通、保留或去菜单、边线、对话框边、两种弹窗、新增粗框，比取消息和平移后客户区原点与四种消息，何时重算？ | B139 P0470、N/window |
| 17 | 4×5 | 7 | [askpack/space](../../tools/nt-answers/askpack/space.c) | 无 | 无 | 稀疏标记、256 KiB 处单字节分配范围、低优先级、缩至 8 后 EOF，另问无压缩卷 0、1000、4097 字节的第 28 类大小、格式、移位和 Win32 一致性。 | B200 N/file、H/files |
| <a id="self-d-030b141⑭"></a><a id="self-d-030b141"></a><a id="linkshareb141"></a>18 | 4×5 | 7 | [askpack/links](../../tools/nt-answers/askpack/links.c) | 无 | ntdll | 源带 DELETE 时 65、72 类各比标志 1、3。只同步时第 11 类及 72 类两标志。目标不共享删时状态块、两名、旧句柄和关后读数呢？ | B141 H/files/moves、N/share |
| <a id="b139-私有-dc-和类-dc"></a>19 | 4×5 | 8 | [owndc](../../tools/nt-answers/owndc.c) | --class | gdi32 user32 | 普通、私有和类 DC 比释放、复取、第二窗继承、擦除、重画、恢复、销毁第一窗和两窗后的句柄与颜色。 | B139 H/calls/paint/private、N/class |
| <a id="sysmsgb201"></a>20 | 4×5 | 10 | [askpack/messages](../../tools/nt-answers/askpack/messages.c) | 无 | 无 | 英文 Server 2025 上按高位分十组，270 个 HRESULT 哪些能查到非空系统消息？32、64 一致吗？ | B201 P0600 |
| <a id="langb211"></a>21 | 4×4 | 6 | [askpack/locale](../../tools/nt-answers/askpack/locale.c) | 无 | 无 | ar-EG、he-IL、fr-FR 各问数字和金额的 UTF-16 码元。方向符、货币符号顺序、分组和货币内空格呢？ | B211 P0518、N/language |
| <a id="self-d-031b141"></a>22 | 4×4 | 8 | [dirshare](../../tools/nt-answers/dirshare.c) | 无 | ntdll | 目录共享 0～7，单要列、添文件、添目录、经过、删子项、读属性、删除各需什么？第 65 类标志 3 覆盖共享 3 目录的状态和两名呢？ | B141 N/share、H/files/moves |
| <a id="self-a-012b180"></a>23 | 4×4 | 6 | [forcemin](../../tools/nt-answers/forcemin.c) | 无 | user32 | 普通、最大、已最小、隐藏、最小隐藏再恢复和连调两次，旁边有无另一窗时强制最小化返回与取消息后的状态、位置、消息有何差别？ | B180 N/zoom、H/calls/zoom |
| <a id="self-a-009b139"></a>24 | 4×4 | 8 | [askpack/label](../../tools/nt-answers/askpack/label.c) | 000～311 | comctl32 user32 | 两版列表各比 A/W。结束通知里再开下一行、开始毁编辑框、开始或结束毁列表，拒绝或接受首项后返回值、存活、通知数和两行文字呢？ | B139 P0524 |
| <a id="self-b-020b195"></a>25 | 4×4 | 7 | [stretchclip](../../tools/nt-answers/stretchclip.c) | 无 | gdi32 | 镜像、缩小作对照，来源极左、右、下、等宽、负宽时 StretchBlt 与 StretchDIBits 返回、错误和改点如何？ | B195 N/stretch、H/calls/paint/bitmap |
| <a id="self-b-012b196"></a>26 | 4×4 | 8 | [ddbrows](../../tools/nt-answers/ddbrows.c) | 无 | gdi32 | 1、16、24、32 位 DDB 各比创建时给数据和后写，跨一行多一字节后行距、填充位、返回长度和读回字节呢？ | B196 N/dib、H/calls/paint/bitmap |
| <a id="self-b-007b199"></a>27 | 4×4 | 6 | [transmono](../../tools/nt-answers/transmono.c) | 无 | gdi32 msimg32 | 彩色抠到单色，三种色键与两种底色组合下，哪几位保留、置位或清零？ | B199 N/blend、H/calls/paint/bitmap |
| <a id="self-b-001b194"></a>28 | 4×4 | 7 | [blendempty](../../tools/nt-answers/blendempty.c) | 无 | gdi32 | 两轴正常、缩空一轴或两轴和直接给零，透明、混合各答什么，错误码、八个目标点、从右向左结果呢？ | B194 N/blend、H/calls/paint/bitmap |
| <a id="self-b-021b139"></a>29 | 4×4 | 9 | [extregion](../../tools/nt-answers/extregion.c) | 无 | gdi32 | 带孔区域的空输入、恒等、平移、镜像、缩放、换轴、斜转、压扁、坐标极限，半格附近怎样取整，外框和各带是什么？ | B139 N/region、H/calls/paint/clip |
| <a id="self-d-062b153换过标准输出子进程的旧号接哪一端"></a><a id="conscreenb153"></a>30 | 4×4 | 6 | [askpack/hidden](../../tools/nt-answers/askpack/hidden.c) | 无 | 无 | 隐藏控制台默认、指定 137×53/2e 的视口、模式、代码页、光标与两字回读。父换标准出和显式指定四组合，旧号、另开及副本能否查屏？ | B153 N/console、H/calls/console |
| <a id="linkcountb200"></a>31 | 4×4 | 10 | [linkcount](../../tools/nt-answers/linkcount.c) | 无 | ntdll | 第 54 类管道、短答、目录、三种权限、两名、设删、撤销、POSIX、关首柄、最后一名待删时的两种计数和标志与第 5 类怎样对应？ | B200 N/file、H/files/names |
| <a id="namelenb200"></a>32 | 4×4 | 6 | [namelen](../../tools/nt-answers/namelen.c) | 无 | ntdll | 第 10、11、65、72 类替换，完整、余一字节、半字符、少给空间、65534、65536 字节时返回、状态块和三个名字内容呢？ | B200 N/file、H/files/moves |
| <a id="remotevolb200"></a><a id="sharelabelb204"></a><a id="volboundsb200"></a>33 | 4×4 | 9 | [askpack/volume](../../tools/nt-answers/askpack/volume.c) | 无 | ntdll | 根、目录、文件比卷名卷号、奇数末字节、越界写、拒绝时状态块、第 14 类分界。第 51 类问本地文件、目录、三种权限及管道的首字节。 | B204/B200 N/file、H/calls |
| <a id="netb206"></a>34 | 4×4 | 9 | [netdns](../../tools/nt-answers/netdns.c) | 无 | dnsapi | 仅内存。A、AAAA、CNAME、PTR、NS、MX、TXT、SRV、SOA 转宽字符是否成功且保留各字段？ | B206 P0603 |
| <a id="self-b-018b196"></a>35 | 4×4 | 7 | [dibscans](../../tools/nt-answers/dibscans.c) | 无 | gdi32 | 两种行序各比有无裁剪孔的部分扫描线，再问来源极左、极下、大高度负起点的返回值、错误和改点数。 | B196 N/dib、H/calls/paint/bitmap |
| <a id="b139-兄弟窗口混用裁剪"></a>36 | 4×3 | 7 | [askpack/siblings](../../tools/nt-answers/askpack/siblings.c) | 无 | gdi32 user32 | 100% 缩放。兄弟混用裁剪，掩码 1～6 和父裁剪开启时的 0，移顶移底各欠画哪些区、有几处错色？ | B139 N/window/paint_order |
| 37 | 4×3 | 10 | [askpack/frames](../../tools/nt-answers/askpack/frames.c) | 无 | user32 | 子窗四种边框最大化、恢复、最小化的 NCCALCSIZE 次序和实参？滚动条连做六次禁用和恢复，返回 8 的条件和启用位呢？ | B180 N/zoom、N/scroll、H/calls/zoom |
| <a id="keysb185"></a>38 | 4×3 | 6 | [askpack/unichar](../../tools/nt-answers/askpack/unichar.c) | A0～A5、W0～W5 | user32 | 默认 A/W 过程对 WM_UNICHAR 的 FFFF、q、欧元、补充字符、孤立代理项和越界值，返回、同步及排队字符次序和参数呢？ | B185 N/keyboard、N/defproc |
| 39 | 4×3 | 8 | [askpack/pad](../../tools/nt-answers/askpack/pad.c) | 无 | user32 | 当前布局，Shift、Ctrl、Alt 八种组合下，小键盘 0～9、运算符、分隔和小数点的 NumLock 前后转换结果呢？ | B185 N/keyboard |
| <a id="self-d-053b137⑤"></a><a id="self-d-053b137"></a>40 | 4×3 | 9 | [askpack/alias](../../tools/nt-answers/askpack/alias.c) | 无 | advapi32 | SYSTEM 枚举里别名和编号键各几个？普通或 OPEN_LINK 打开两键及 Services 的第 0/3 类分支、链接值类型和长度呢？ | B137 N/registry/tree |

## 还没进包的题

下面只列待核条件和原题线索。题名次序对应参数，斜线隔开不同启动，U 表示另加 `-municode`。有多份源码的，库列列出并集。
这些旧题还没统一输出或拆分。手动题、须特定设备的、会留痕或改设置的都不随包运行。待隔离、待改、待拆只登记缺口，不在日常机上做。

| 序 | 分 | 原题 | 原参数或缺口 | 库 | 还要问什么 | 答后核哪里 |
|---|---|---|---|---|---|---|
| 41 | 4×3 | [handsrect](../../tools/nt-answers/handsrect.c) | 无 | user32 | 移动和缩放首拍改矩形答 0/1，第二拍起点、确认和撤销呢？强制最小化见 23，边框和滚动条见 37。 | B180 N/zoom、H/calls/zoom |
| <a id="cursorb186"></a><a id="self-a-001b186"></a>42 | 4×3 | [cursoredges](../../tools/nt-answers/cursoredges.c) | --skip / --blink / --ani | comctl32 gdi32 user32 | 已有 96/192 DPI 桌面。类和窗口小图标优先级、共享光标尺寸热点、32 位超长结构、插入点换算和闪烁、气泡延时及负屏边界、跳帧颜色和释放后 GDI 数呢？ | B186 P0520～0522、N/caret |
| <a id="installsb208"></a><a id="self-c-012b208"></a>43 | 4×3 | [installcom](../../tools/nt-answers/installcom.c)、[linkprops](../../tools/nt-answers/linkprops.c) | 无 | ole32 oleaut32 uuid | Installer 版本非空吗？AppxFactory 可取吗（缺 SDK 留空）？快捷方式内存提交、标识与布尔值增删、重载及互读、属性块位置、坏块短读和保留未知值呢？不打开链接。 | B208 P0611、N/installer |
| <a id="wicleft"></a>44 | 4×3 | [wiclate](../../tools/nt-answers/wiclate.c)、[wicleft](../../tools/nt-answers/wicleft.c) | 无 | ole32 oleaut32 windowscodecs shlwapi uuid | PNG、JPEG、TIFF 帧的首行前、中、后写元数据，返回和最终值呢？JPEG XR 默认首像素、GIF 四帧处置与延时、两种 Exif 子目录读回呢？只用默认样本。 | B154 P0572～0575 |
| <a id="self-b-005b197"></a>45 | 4×3 | [gdipalpha](../../tools/nt-answers/gdipalpha.c) | 无（补 32 位） / --pixels / --clip | gdiplus gdi32 user32 | 32 位原卷与 64 位相同吗？文字和图形在位图、透明和半透明底、裁剪内外各点 ARGB 怎么变？按底色、字形边缘和透明度分开看。 | B197 P0581 |
| <a id="self-d-026b137⑤"></a><a id="self-d-026b137"></a>46 | 4×3 | [dupview](../../tools/nt-answers/dupview.c) | 无 | advapi32 | 只读。跨进程复制 Classes 后，父子三种视图组合的 CLSID 分支及错误是否一致？输出改分支代号。 | B137 N/registry/view |
| 47 | 4×3 | [netsel](../../tools/nt-answers/netsel.c)、[netflags](../../tools/nt-answers/netflags.c) | 无 / local | ws2_32 dnsapi iphlpapi | 回环。重复套接字轮询项数与位、WAITALL 后重报、末字节与关闭合报、单族查询另一族字段、前缀与隧道顺序、仅缓存本机域名尾点及 TXT 呢？ | B206 P0601～0603、H/net |
| 48 | 4×3 | [netweb](../../tools/nt-answers/netweb.c) | 无 / 18080 / 18443 tls | winhttp | 只连 base/tests/net-loop.py 的实际十进制回环端口（左列为示例）。选项、303、禁止跟随和超限、延后头或正文、压缩分块、自签证书的失败码与回调位呢？不导入证书。 | B206 P0605 |
| <a id="b141-硬链接的删除共享"></a><a id="salvage-b-2-留给真机的旧题"></a>49 | 3×4 | [two-files/replace](../../tools/nt-answers/two-files/replace.c) | --links | 无 | 同名或异名先开的结果、共享 0/3/7 再开读写删、DeleteFile 与申请 DELETE、未关可见性、持有内容、关后两名呢？另缺直接 NT 入口的独立对照。 | B141 N/share、H/files/names |
| <a id="b141-大量打开后存盘"></a><a id="self-c-023b141⑮"></a><a id="self-c-023b141"></a>50 | 3×4 | [two-files/save](../../tools/nt-answers/two-files/save.c) | --many / --moved | U | 先开 1200 份，四种共享的覆盖和后写结果呢？子进程搬走后分别留下添名前后写柄，覆盖、关后重试与四名读数呢？ | B141 H/files/moves、H/files/names |
| <a id="self-d-043b141⑦"></a><a id="self-d-043b141"></a><a id="映像删除"></a>51 | 3×4 | [imagedel](../../tools/nt-answers/imagedel.c)、[two-files/image-delete](../../tools/nt-answers/two-files/image-delete.c) | 无 / 无 / --peer | ntdll | 数据、可执行和不可执行映像，视图独留、两份先关一份、关时删、覆盖、13 类、64 类 1/3/7 与运行中副本，状态和释放后原名、重删呢？peer 要 live 和 done。 | B141 N/section、H/files/moves |
| <a id="self-a-004b139"></a>52 | 3×4 | [labelgone](../../tools/nt-answers/labelgone.c) | 无 | comctl32 | 列表、树、月历编辑框在返回时已销毁吗？A、W、助手和助手外再套 A 的销毁次序呢？两版控件分别看 installed，v6 嵌 labelgone.rc。 | B139 P0523 |
| <a id="multib187"></a><a id="self-a-003b187"></a><a id="self-a-011b187"></a><a id="self-a-017b187"></a><a id="stressuib220"></a>53 | 3×4 | [multi](../../tools/nt-answers/multi.c)、[dpiscreens](../../tools/nt-answers/dpiscreens.c)、[stressui](../../tools/nt-answers/stressui.c) | --observe / --dc / --pos / --nested / 无 / --observe | user32 gdi32 shcore imm32 | 已有不同缩放相邻双屏。枚举裁剪和等面积取屏、跨屏最大化与还原、建议位置、菜单、视口极移、六种改位置、八种父子重入或销毁的消息和 DPI 呢？跨屏后换父再换回，子窗的 DPI、客户区、整窗、更新区和前后通知呢？自然变化才记显示及电源通知。 | B187、B220 H/calls/monitor、H/calls/dpi |
| <a id="self-a-024b187"></a><a id="self-a-026b133⑤"></a><a id="self-a-026b133"></a>54 | 3×4 | [menuedge](../../tools/nt-answers/menuedge.c)、[menuhit](../../tools/nt-answers/menuhit.c) | 无 | user32 gdi32 | 居中奇数高度、刚好与差一行、右下对齐的边缘和首项落点呢？100% 缩放另开三次，短按滚动箭头后点露出黑条、点下方窗外、从条拖出松开，选择序列和关闭时机呢？ | B187/B133 N/menuplace、H/calls/menu |
| <a id="self-a-022b133"></a>55 | 3×4 | [keyagain](../../tools/nt-answers/keyagain.c) | 无 | user32 | 隔离桌面只问本线程 F23。只看、拦、再投、父子筛选、回调再取、退出时先看见什么、还剩什么？ | B133 N/queue、N/hook |
| <a id="hangsb181"></a><a id="self-a-005b181"></a>56 | 3×4 | [hangs](../../tools/nt-answers/hangs.c)、[hangtree](../../tools/nt-answers/hangtree.c) | --off / --destroy / --far / --far --destroy / --interactive / --interactive --off / idle / before / inside | user32 | 分进程。停幽灵窗后挂起判断和发送、禁用位和取消、销毁跨线程或跨进程子孙、仅取 WM_APP 时存活和销毁次序、手动拖关与恢复选择呢？把耗时改为先后标志。 | B181 P0517、N/window、H/calls/send |
| <a id="webmoreb175"></a>57 | 3×4 | [webmore](../../tools/nt-answers/webmore.c) | 无 | ole32 user32 uuid WebView2Loader.dll.lib | 有离线运行时和对应位数公开 SDK。请求或响应头缺项的 HRESULT 和空指针、删字段后旧筛选迭代器、同名响应头合并呢？只留结果。 | B175 base/dlls/webview |
| <a id="self-b-008b195"></a>58 | 3×4 | [skewblt](../../tools/nt-answers/skewblt.c) | 无 | gdi32 | 编号图比较三角点和两种拉伸、旋转后移 1/16 或半点、斜切、直角、斜四边形、带偏移掩码和越界边缘取样。 | B195 N/stretch、H/calls/paint/bitmap |
| <a id="self-b-013b136"></a><a id="self-b-014b136"></a>59 | 3×4 | [glyphs/ranges](../../tools/nt-answers/glyphs/ranges.c)、[glyphs/cmaplimit](../../tools/nt-answers/glyphs/cmaplimit.c) | 无 | gdi32 | 两份都嵌 KQone 为资源 1。库存点阵、Symbol 别名范围、坏 DC、tiny、卸载后仍选中、字形号到上界时装入、A/B 号与范围一致吗？ | B136 N/font、H/fonts/own |
| <a id="self-b-017b154"></a><a id="self-b-025b154"></a><a id="self-b-026b154"></a>60 | 3×4 | [wicadam](../../tools/nt-answers/wicadam.c) | 无 | ole32 windowscodecs shlwapi uuid | wicadam.py 生成资源。adam4～9、rows11～14 的 712 块、两次末点及截断失败阶段、换宽后缓存、palette15～19 反排、透明、缩表及恢复的像素和回读呢？ | B154 P0583～0586 |
| <a id="fxthreeb192"></a>61 | 3×4 | [d2drange](../../tools/nt-answers/d2drange.c)、[d2dround3](../../tools/nt-answers/d2dround3.c) | 无 | d2d1 d3d11 dxguid ole32 | 系统 D2D。66 效果的上下界、越界或错型写后读回、黑白点灰阶、剪切锐度与预缩小、溶解重画和平移、奇偶边界模糊与阴影呢？ | B192 P0577～0580 |
| <a id="self-a-016b139"></a>62 | 3×4 | [langtype](../../tools/nt-answers/langtype.c) | --titles | advapi32 gdi32 | 已有 936、950、932、949 系统代码页。标题末字、三个控件与转换、日文长度、繁中完整及半个字和五段前缀各怎样？ | B139 P0525 |
| <a id="salvage-b-2-原-004b171"></a>63 | 3×4 | [filepanels](../../tools/nt-answers/filepanels.c) | aopen 1 / wopen 1 / aopen 2 / wopen 2 / wopen 15 / wopen 16 / comopen / comsave / comfolder | comdlg32 shell32 ole32 uuid | 手动只选固定测试文件。单选尾零、容量与 need、首次否决再取消或另选、回调内和取消后结果、根多选、扩展名、覆盖与长路径呢？去掉路径后记录。 | B171 H/calls/paint/panels、ADR 0350 |
| 64 | 3×3 | [handssnap](../../tools/nt-answers/handssnap.c) | --interactive | user32 | 隔离桌面。贴靠四向后空格、任务栏还原、F3、双击上下边、F2 后从左中右拖及撤销、竖滑块移远再回、按箭头移出再回，矩形和滚动通知呢？不记时间。 | B180 N/zoom、N/scroll |
| <a id="无窗口控制台"></a>65 | 3×3 | [conhidden](../../tools/nt-answers/conhidden.c) | 无 | U | 普通无窗和管道接走输出时的客户数、窗口、按名开屏、写读、释放后旧号，换端前后再开两子时 old 和 more 还能查模式吗？与 30 比。 | B153 H/calls/console |
| <a id="wtb183"></a><a id="salvage-b-3-待答的三份题"></a><a id="xaml-补问"></a>66 | 3×3 | [xaml](../../tools/nt-answers/xaml.c)、[xamlclass](../../tools/nt-answers/xamlclass.c)、[xamlvalues](../../tools/nt-answers/xamlvalues.c) | ask / mta / 无 / --edges | runtimeobject ole32 uuid | 未打包进程 STA/MTA。四类工厂、静态 IID、类名、信任、GetIids 是否列敏捷接口、宿主及控件限制，负刻度、特殊值和溢出比较及加减呢？ | B183 P0519 |
| <a id="animb191"></a>67 | 3×3 | [uianimfinish](../../tools/nt-answers/uianimfinish.c)、[uianim2](../../tools/nt-answers/uianim2.c) | 无 | ole32 uuid | 直线限期 0.125 或 1 秒、压缩后走 3/8、三次过渡及两条接续直线的分段、斜率、原点与手推帧呢？uianim2 仅补 32 位。 | B191 P0569 |
| <a id="self-b-006b198"></a>68 | 3×3 | [wmpfail](../../tools/nt-answers/wmpfail.c) | --trace | ole32 oleaut32 windowscodecs uuid | 内存流正常、满、短写、定位失败时帧及编码器各何时报错？还写吗？都成功时内容相同吗？ | B198 P0582 |
| <a id="self-d-001b141"></a><a id="salvage-b-1-原-028b141"></a><a id="delreserveb141"></a>69 | 2×4 | [swap](../../tools/nt-answers/swap.c)、[two-files/keep-close](../../tools/nt-answers/two-files/keep-close.c)、[delreserve](../../tools/nt-answers/delreserve.c) | 5 names / 无 / --inherit / 无 | ntdll，末题 U | 换目录名时相对改名、建链和跨父移动的错误与内容，swapped 是否有效？关时删副本或继承反复给 8、9，最后一次有效吗？空载和先开 1100 份后子撤第 64～66 份呢？ | B141 H/files/moves、H/files/remains |
| <a id="linkattrsb200"></a>70 | 2×4 | [linkattrs](../../tools/nt-answers/linkattrs.c)、[remotevol](../../tools/nt-answers/remotevol.c) | 无 / 待改 | ntdll，后题 U | 仅已有条件。链接四属性、有无目标、OPEN_REPARSE_POINT 下传 0 和 NORMAL，两入口状态、链接与目标呢？第 51 类另缺测试链接自身及获准的已连网络卷，改用固定样本代号。 | B200 N/file、H/files/nolinks |
| <a id="self-d-018b200"></a>71 | 2×4 | [namepage](../../tools/nt-answers/namepage.c) | 待拆 | 无 | 第 9、18、48 类各给最小、跨只读页、刚好、多给只读尾，状态块和可写区变了吗？逐例独立启动。 | B200 H/calls、N/file |
| <a id="self-a-015b180"></a>72 | 2×4 | [minpos](../../tools/nt-answers/minpos.c) | 无 / --normal | user32 | 最小化与普通隐藏窗在横纵极限，直接给和过程写回，三种禁止标志的 46、47、MOVE、实际矩形和还原矩形呢？ | B180 N/zoom、N/window |
| 73 | 2×4 | [keyedges](../../tools/nt-answers/keyedges.c)、[layouts](../../tools/nt-answers/layouts.c) | --manual / 待改 | user32 | 只看已配置布局。布局清单五种容量、德语死键预览和合成、AltGr、六表 32 位及西语、实物 JIS 与北欧 ISO 专用键，双侧修饰、长按及小键盘松开次序呢？不加载或切换布局。 | B185 N/keyboard、P0350 |
| <a id="viewgoneb137"></a><a id="keycreateb137⑤"></a><a id="keycreateb137"></a>74 | 2×4 | [viewgone](../../tools/nt-answers/viewgone.c)、[keycreate](../../tools/nt-answers/keycreate.c) | 无 | advapi32，后题 U | 待隔离。删除后重建、旧新句柄切视图、尾斜线、三个 NT 入口，省略处置的新键、不同描述符再开、子重开的保护位、ACE 顺序和权限呢？不收账号标识。 | B137 N/registry/tree、N/registry/view |
| 75 | 2×3 | [netstore](../../tools/nt-answers/netstore.c) | 无 | wininet | 仅合成数据。HTTP、HTTPS、显式读 HttpOnly 各见哪些？缓存流两次传位置 1 返回 bc 还是 ef？待隔离存储。 | B206 P0604 |
| <a id="self-d-022b164"></a><a id="b164-批量回收"></a>76 | 2×3 | [recyclebatch](../../tools/nt-answers/recyclebatch.c)、[trashbatch](../../tools/nt-answers/trashbatch.c) | --disposable / --windows | ole32 shell32 uuid | 待隔离。第一项只共享读还继续吗？三项轮流占用、第二项中止、单排和批排、切换标志及 SHFileOperation 的回调、结束码、中止位和原件呢？ | B164 P0391、P0432 |
| <a id="servicesb207"></a><a id="self-c-009b207"></a>77 | 2×3 | [svcconfig](../../tools/nt-answers/svcconfig.c)、[svcenum](../../tools/nt-answers/svcenum.c)、[tasklocal](../../tools/nt-answers/tasklocal.c)、[taskrace](../../tools/nt-answers/taskrace.c) | 无 / 无 / local / 无 / 无 | advapi32 或 ole32 oleaut32 uuid，tasklocal U | 待隔离。失败动作长度、依赖枚举和拒停、未接收通知、恢复换进程、任务枚举克隆隐藏、旧对象状态、登记事件和并发建改删结果呢？ | B207 P0606、P0607、P0610、P0787 |
| <a id="self-c-008b137"></a>78 | 2×3 | [msitransitive](../../tools/nt-answers/msitransitive.c) | --isolated | msi advapi32 | 待隔离。每机器包文件与空目录 Transitive 部件在条件变假修复、补装、无条件卸载后的状态、登记和空串是否存在？ | B137 P0609 |
| <a id="self-a-006b184"></a><a id="self-a-019b180"></a>79 | 2×2 | [timerids](../../tools/nt-answers/timerids.c)、[deferfull](../../tools/nt-answers/deferfull.c) | 无 / 无 / --full | user32 | 待隔离。32769 个线程计时器或空批前是否失败、错误及在用号重复、撤销、放回一批后再开、结束回调里重开和原窗口落位呢？限时先到不算上限。 | B184/B180 N/queue、H/calls |
## sysmsg（B201）

微软 [MS-ERREF 的 HRESULT 表](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-erref/705fb797-2175-4a90-b5a3-3918024b10b8) 给了编号、名称和含义。
补丁 0600 已撤下待核对的 270 个号。在英文 Windows Server 2025 上，这批号哪些能直接用 `FormatMessageW(FROM_SYSTEM | IGNORE_INSERTS)` 查到？两种位数是否一样？
[新题](../../tools/nt-answers/sysmessage/hresult.c) 只记有无。每行左边是十六进制起号，右边从起号起每号一位，1 为有字。请在仓库根目录分别运行并保留输出。

```bat
x86_64-w64-mingw32-gcc -O1 -static tools/nt-answers/sysmessage/hresult.c -o syshr64.exe
i686-w64-mingw32-gcc -O1 -static tools/nt-answers/sysmessage/hresult.c -o syshr32.exe
syshr64.exe > syshr64.txt
syshr32.exe > syshr32.txt
```

## webmore（B175）

依据 SDK 的 HttpRequestHeaders、HttpResponseHeaders 和 HttpHeadersCollectionIterator，问[这份 C 题](../../tools/nt-answers/webmore.c)。
GetHeader 查不到名字时返回什么 HRESULT，输出是否为空指针？删掉字段后，原来的筛选迭代器是否还指着旧值？两个同名响应头的 GetHeader 怎么合并？
在装有 WebView2 运行时的离线测试机、空临时目录，以对应位数的开发者命令提示符运行。用 SDK 的 include 和对应架构的 lib 目录，动态加载器只放本机，不进仓库。

    cl /TC /std:c11 /I "%WVSDK%\build\native\include" webmore.c ole32.lib user32.lib uuid.lib "%WVSDK%\build\native\x64\WebView2Loader.dll.lib"
    webmore.exe

32 位换 x86 和对应命令提示符。只交回输出，不交回 webmore-profile。尚无真机答案，替身不作判据。

## hands（B180）

微软「ShowWindow」「DeferWindowPos」「WM_MOVING」「WM_SIZING」「IsDialogMessageW」「Snap your windows」「Scroll Bars」说明了接口。下列次序或参数还缺实测。
在隔离的 Windows 桌面分开跑 32、64 位。保留版本、缩放、任务栏在哪一边、贴靠和整窗拖动是否开启、原始输出。不要为做题改日常桌面设置。
用两套 MinGW 从仓库根编，再把各自的 exe 放到测试机。用 cmd.exe 收标准输出，自动题应有 END。

```sh
for arch in x86_64 i686; do
  for f in handsbatch handsrect handsdlg handsstate handssnap; do
    "$arch-w64-mingw32-gcc" -O1 -std=c11 -Wall -Wextra -Werror -static "tools/nt-answers/$f.c" -o "$f-$arch.exe" -luser32
  done
done
```

```bat
for %a in (x86_64 i686) do for %f in (handsbatch handsrect handsdlg handsstate) do %f-%a.exe > %f-%a.txt
handssnap-x86_64.exe --interactive > snap64.txt
handssnap-i686.exe --interactive > snap32.txt
```

- [handsbatch](../../tools/nt-answers/handsbatch.c) 同一子窗口连续入批，整条替换、分次改大小和位置时合成几次？回调里另一扇窗在哪？第 3 组改 x，第 4 组在 End 前销毁第二扇。
- [handsrect](../../tools/nt-answers/handsrect.c) 给自己的窗口投两次向右方向键。头一拍改矩形并答 0 或 1，第二拍用哪个起点？回车和 Esc 各落在哪？
- [handsdlg](../../tools/nt-answers/handsdlg.c) 看默认 ID、按钮外框和焦点是否一起换。11 是原默认，12 隐藏、13 禁用、14 编辑框、15 另一按钮、16 没有 Tab 停靠。改默认后禁用它，回车有没有命令？若隐藏对话框没拿到焦点，请标出。
- [handsstate](../../tools/nt-answers/handsstate.c) 会显示测试窗口。原卷 state_normal_11 取消息后才最小化，zm_forcemin 当场隐藏。比较第二扇窗在不在、原来是否最大化、先后两次读数。带哪种框的子窗口多问一次 WM_NCCALCSIZE，参数是什么？ba_ctl_noneed 的禁用成功值 8 是否稳定？
- [handssnap](../../tools/nt-answers/handssnap.c) 只记录自己窗口。手动按 Win+左、右、上、下，每次停稳按空格打标记。若出现贴靠助手先关掉助手，最小化后从任务栏点回来。F3 还原，双击上边框、下边框各两次，核对 zm_dbl_top 的 727 高与工作区和边框的关系。
  再按 F2 最大化，分别从标题栏左、中、右向下拖，记录第一次恢复的鼠标相对位置，再试中途 Esc。最后拖竖条滑块，移远再回来，按住下箭头两秒，挪开再移回。HandsBar 的 ms 从这次按下后的第一条通知算，比较 high 与完整的 track。Esc 退出。

## anim（B191）

依据第二卷 1056～1073，只知道剩 1.5 秒的直线压到 0.5 秒时，GetVectorCurve 给出八条割线。
[补题 uianimfinish.c](../../tools/nt-answers/uianimfinish.c) 同时记录 GetCurve 和手推帧。
截止时间改为 0.125、1 秒，或在压缩后又走过 3/8 时，分段数、斜率和时间原点怎样变？
三次过渡、两条首尾相接的直线是否也按同一时钟压缩？这两类先保留原算法。

在真 Windows 上用两种位数的 MinGW 运行，另用同样方法跑 32 位 uianim2.c，补独立对照。只需标准输出。

```bat
x86_64-w64-mingw32-gcc -O1 -static uianimfinish.c -lole32 -luuid -o finish64.exe
i686-w64-mingw32-gcc -O1 -static uianimfinish.c -lole32 -luuid -o finish32.exe
i686-w64-mingw32-gcc -O1 -static uianim2.c -lole32 -luuid -o second32.exe
finish64.exe > finish64.txt
finish32.exe > finish32.txt
second32.exe > second32.txt
```
## files（B200）

[filesedges.c](../../tools/nt-answers/filesedges.c) 依据 CreateFileW、File Streams、FSCTL_SET_SPARSE、FindFirstFileExW 和 SetFileInformationByHandle。
在本地 NTFS 临时目录、普通用户权限、两种位数各跑一次。记下系统版本、卷是否启用 8.3 名和程序的长路径设置，不改设置。
题在临时目录下新建自己的子目录，末行 `Files/clean` 应为 0。Mac 上用 MinGW 编好后只把两个 exe 带到测试机。

```sh
mkdir -p target-cx
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -O1 -Wall -Wextra -Werror -static tools/nt-answers/filesedges.c -o "target-cx/filesedges-$a.exe" || exit 1
## hangs（B181）

微软「IsHungAppWindow」「DisableProcessWindowsGhosting」「EnableWindow」「DestroyWindow」和现有 thr_hung_*、farchild 的 close
没有把同进程两线程的下面几处时间说全。用 [hangs.c](../../tools/nt-answers/hangs.c) 补问。
在隔离的 Windows 桌面做，记版本、位数和原始输出。每次重开，避免混用进程级开关。

```sh
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -O1 -std=c11 -Wall -Wextra -Werror -static tools/nt-answers/hangs.c -o "hangs-$arch.exe" -luser32
done
```

```bat
filesedges-x86_64.exe > filesedges64.txt
filesedges-i686.exe > filesedges32.txt
```

- `attrs_原属性_传入属性` 用十六进制。CREATE_ALWAYS 传 0、隐藏、系统、两者同时传，各能否清空，原属性留哪些？
- `default/named/streams/case/remove_stream` 看流类型大小写、命名流的枚举次序、只改大小写和删流后主文件还在不在。size 负数是取负的错误号。
- `sparse/ranges` 在 256 KiB 处写一个字节，标志、已分配范围和返回长度是什么？
- `short/mask` 查标准和基本两种信息，命中和有短名的各一组位，低位起按源码 names 排。末尾的点、连续问号和 8.3 掩码各匹配哪些？`deep` 比同一路径有无扩展前缀。
- `priority/allocation` 设低 I/O 优先级能否读回，分配量缩至 8 时文件尾在哪？`list` 追问 fclasses 没量的目录类短缓冲分界、编号位置和两种编号是否一致。
for %a in (x86_64 i686) do for %f in (off destroy far) do hangs-%a.exe --%f > hangs-%a-%f.txt
for %a in (x86_64 i686) do hangs-%a.exe --far --destroy > hangs-%a-far-destroy.txt
```

1. --off 调用后最后错误、IsHungAppWindow、发送超时各怎么答？EnableWindow 等多久，返回时禁用位变了吗，醒后收几条 WM_CANCELMODE？
2. --destroy 跳过禁用，直接销毁父窗口。调用何时返回、那时孩子还在吗？醒后 WM_DESTROY 和 WM_NCDESTROY 各收到了吗（位 1 和位 2）？--far 另起进程比较。
3. 手验 `hangs-x86_64.exe --interactive` 和 `hangs-x86_64.exe --interactive --off`，32 位也做。打印 hung 后至第 24 秒，点、拖右窗，点左窗关闭。
   记系统给哪些选择、继续等待后左窗醒来有无 slow close，恢复后原选择还在不在。结束只在这份测试程序里选。

## wicleft

依据 Learn 的 IWICMetadataQueryWriter::SetMetadataByName，原卷没问首行像素送出后还能不能改帧属性。
[补题](../../tools/nt-answers/wiclate.c)给 PNG 标题、JPEG 和 TIFF 作者各写三次，依次在首行前、两行之间和末行后，最后再打开文件。
底座当前三种均为 `first=00000000 middle=88982f04 last=88982f04 result=30/first`。真机各个时点的 HRESULT 和最后保存的值是什么？
[往返题](../../tools/nt-answers/wicleft.c)另请记录 JPEG XR 默认质量下的首像素、GIF 四帧的处置和时间、两种 Exif 子目录读回。不要给 fuzz 参数。
在真 Windows 的 tools/nt-answers 下用 MinGW 跑两种位数，保留标准输出。往返题把与本地不同的结果记作错误，也请保留。

```bat
for %a in (x86_64 i686) do for %n in (wiclate wicleft) do %a-w64-mingw32-gcc -O1 -static %n.c -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o %n-%a.exe
for %a in (x86_64 i686) do for %n in (wiclate wicleft) do %n-%a.exe > %n-%a.txt
```

## self-d-001（B141）

依据原生、32 位的 `rename_simple_name`、`link_simple_name` 和 [swap.c](../../tools/nt-answers/swap.c) 旧卷。
新增 `names` 单独问两边都有 tmp 时，另一线程、另一进程不停换两个目录的名字。只给 doc 改名或建链接、按完整路径开 tmp 后改到另一个目录句柄里，
是否每次都能成，doc 是否和读出的那份一致，另一边的 tmp 是否还在？第 3 题三步对换中没开到源的不计，stderr 列出实际尝试次数。
在真 Windows 的空工作目录运行，源文件从仓库根编，第二次要另建空目录。每份看三项错误数和 swapped，没对换起来的不算通过。原卷和计分下限不变。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools\nt-answers\swap.c -lntdll -o swap-%a.exe
for %a in (x86_64 i686) do (mkdir fresh-%a && pushd fresh-%a && ..\swap-%a.exe 5 names > answers.txt 2> counts.txt & popd)
```

## self-d-009（B141②）

微软「CreateHardLinkW」「ReadDirectoryChangesW」「FILE_NOTIFY_INFORMATION」说明名字变化和筛选条件。
请在真 Windows 的 NTFS 空目录跑[补题](../../tools/nt-answers/two-files/watchlink.c)。旧文件新增第二个名字时，递归只听文件名、只听当前层、建完马上删、同时听属性和最后写入这四行分别报哪些名字？原名或子文件夹本身是否有 3，次序和次数是否稳定？
两种位数分别保留原输出和退出码。每条的数字是 Action，末尾 incomplete 表示监听失败或记录没收全，不能算作没有变化。附加属性和写入消息暂不改。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools\nt-answers\two-files\watchlink.c -o watchlink-%a.exe
watchlink-x86_64.exe > watchlink-x86_64.txt
echo %errorlevel%
watchlink-i686.exe > watchlink-i686.txt
echo %errorlevel%
```

## self-d-017（B200）

微软「GetFinalPathNameByHandleW」、[MS-FSCC] FileNormalizedNameInformation 和 fclasses 的 query_48。原卷只记了返回值和字节数。
请在真 Windows 的本机 NTFS 临时目录跑[补题](../../tools/nt-answers/normalized.c)。第 48 类只给最少权限（CreateFileW 的访问参数为 0）能否查？
用不同大小写打开时末两段怎样写？第二个硬链接打开后，改第一个名字，原句柄和另一个句柄各答哪一个？截断时长度字段、内容和状态块是否一起写？
两种位数各留所有行、退出码和系统版本。layout 看结构及写入长度，path 对照卷内路径开头和自己建的末两段，cuts 是各长度和完整结果比较的差异次数。
出现 open、link、move 错误就缺相应样本，clean 应为 1。程序只在新建的 Keainie-normalized 子目录操作，已有同名目录会退出 2。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools\nt-answers\normalized.c -o normalized-%a.exe
normalized-x86_64.exe > normalized-x86_64.txt
echo %errorlevel%
normalized-i686.exe > normalized-i686.txt
echo %errorlevel%
```

## self-d-018（B200）

真机 q_stat.h 的 all_104 和 fclasses.c 的 query_9、query_48 只问了整块可写的缓冲区。
请在真 Windows 本地 NTFS 空目录跑[补题](../../tools/nt-answers/namepage.c)，两种位数各留系统版本、12 行输出和退出码。
第 9、18、48 类查名时，系统查的是最小结构、实际写入的部分，还是传入的整个长度？
short 和 exact 只给可写的地方，分别放得下最小结构和完整答案。split 是名字后半只读，extra 是答案放得下但多给的尾巴只读。
看返回值、状态块和可写部分有没有变。skip 表示完整答案没拿到。只新建 Keainie-namepage.tmp，关时删，已存在就退出 2。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools\nt-answers\namepage.c -o namepage-%a.exe
namepage-x86_64.exe > namepage-x86_64.txt
echo %errorlevel%
namepage-i686.exe > namepage-i686.txt
echo %errorlevel%
```

## self-d-022（B164）

微软 [IFileOperation::PerformOperations](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifileoperation-performoperations)
要求另查中止位。[补题](../../tools/nt-answers/recyclebatch.c)连续排两次 DeleteItem，带 FOF_NO_UI 和 FOF_ALLOWUNDO，
第一项只共享读。真 Windows 会继续第二项吗？请留两种位数的 PreDeleteItem、PostDeleteItem、FinishOperations、
PerformOperations、GetAnyOperationsAborted 和最后两项是否还在。项目号 0 表示没认出名字。不要用底座答案填。

在仓库根用 MinGW-w64 编译。只在可丢弃的 Windows 虚拟机本地盘、全新空目录的 cmd 里运行下列命令，可能向测试机回收站放入空文件。
每份只交两个用 CREATE_NEW 新建的空文件，原处留下的连同虚拟机一起丢弃。不要在日常使用的系统跑。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Werror tools\nt-answers\recyclebatch.c -o recyclebatch-%a.exe -lshell32 -lole32 -luuid
```

把两个 exe 放进测试机的空目录，然后执行。

```bat
mkdir run64 && cd run64 && ..\recyclebatch-x86_64.exe --disposable > ..\recycle64.txt
echo %errorlevel%
cd ..
mkdir run32 && cd run32 && ..\recyclebatch-i686.exe --disposable > ..\recycle32.txt
echo %errorlevel%
```

## self-d-024（B137⑤、B200）

据 wowmark 的 root_low_none 和 classes_low_none，父键明确选了 32 位视图，下一次不带标志打开的子键走 32 位。
[补题](../../tools/nt-answers/wowbelow.c)只读机器根。先选视图，隔着共用的 SOFTWARE\Classes 再开 CLSID，
中间那次不选、选 32 位或选 64 位，各次的路径和 NtQueryKey 第 7 类记号如何变化？和从机器根一次打开到底是否相同？

另据 fclasses 的 query_28，只知道要给 16 字节。[文件补题](../../tools/nt-answers/compressioninfo.c)
在没有压缩的本地 NTFS 空目录里新建一个关时删的文件，写到 0、1000、4097 字节。
压缩大小等于文件尾还是分配量？格式和三个移位数是多少？Win32 和 NT 两个入口的结果是否一致？底座暂未实现。

在仓库根用 MinGW-w64 编，两种位数各自保留答案。下列命令在 cmd 中运行，把四份 exe 放到真 Windows 的空测试目录后再运行第二行。

```bat
for %a in (x86_64 i686) do for %q in (wowbelow compressioninfo) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools\nt-answers\%q.c -o %q-%a.exe -ladvapi32
for %a in (x86_64 i686) do for %q in (wowbelow compressioninfo) do %q-%a.exe > %q-%a.txt
```

## self-d-026（B137⑤）

据微软 DuplicateHandle 和 wowmark 的 classes_low_none，[dupview.c](../../tools/nt-answers/dupview.c)
只读 HKLM 下的 SOFTWARE\Classes。父进程分别按默认、32 位、64 位打开，复制给自己启动的同位数子进程，关掉原句柄。
父子各按三种选择打开 CLSID，用 NtQueryKey 第 3 类记路径。子进程的九行和父进程逐项一致吗？
特别对照 64 位程序的 200/000、32 位程序的 100/000 和各自显式改选的一行。保留报错和退出码。

在仓库根用 MinGW-w64 编译，把两份 exe 放到真 Windows 的空测试目录，在 cmd 里分别运行。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools\nt-answers\dupview.c -o dupview-%a.exe -ladvapi32
dupview-x86_64.exe > dupview-x86_64.txt
echo %errorlevel%
dupview-i686.exe > dupview-i686.txt
echo %errorlevel%
```

## self-d-028（B173）

据微软 NtQueryDirectoryFile 和 q_listdir.h 的 c63_one_short、c63_chain，[listpage.c](../../tools/nt-answers/listpage.c)
再问第 12、63 类。两个名字 K1中、K2中，给一条或两条刚好放下的长度，再各减一字节。
首条差一个字节时，最后的「中」写了低字节吗？第二条差一个字节时，第一条的偏移和总长度是多少，续查从哪条开始？
每对第 0 行是首查，第 1 行是同句柄续查。touched 是最后一个和填充值不同的字节位置加一，lo、hi 是第一条末字各字节是否吻合。

用 MinGW-w64 编译，放到真 Windows 本地 NTFS 空目录，在 cmd 里运行。每种位数留 16 行、系统版本和退出码。
只在新建的 Keainie-listpage 里建两个空文件并清理，目录已存在则退出 2。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools\nt-answers\listpage.c -o listpage-%a.exe
listpage-x86_64.exe > listpage-x86_64.txt
echo %errorlevel%
listpage-i686.exe > listpage-i686.txt
echo %errorlevel%
```

## self-d-030（B141⑭）

微软 FILE_LINK_INFORMATION、FILE_RENAME_INFORMATION 和 CreateFileW。已有 rename.c 的 open_no_delete_3，
q_hardlink2.h 的 open_target_posix 允许共享删除。目标只共享读写时，第 72 类的标志 3 和第 65 类一样答 C0000043 吗？
[补题](../../tools/nt-answers/openlink.c)用已打开的目标，不模拟并发。核对返回值和 IO_STATUS_BLOCK、两头的内容、旧句柄读到的字节及关后目标。
N 是本次稿件，O 是原目标，- 是找不到，? 是读取错误。每种位数各八行，退出码应为 0，保留原输出和 Windows 版本。

在有两套 MinGW 的仓库根编好，在隔离的 Windows 测试机上以 cmd.exe 运行，临时目录用本地 NTFS。

```sh
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/openlink.c -lntdll -o "openlink-$arch.exe"
done
```

```bat
openlink-x86_64.exe > openlink-x86_64.txt
echo %errorlevel%
openlink-i686.exe > openlink-i686.txt
echo %errorlevel%
```

## self-d-031（B141）

据微软 CreateFileW、File Access Rights Constants、FILE_RENAME_INFORMATION。原卷 q_share.h 已问列目录、添文件、删除和只要同步。
[dirshare.c](../../tools/nt-answers/dirshare.c)先以 FILE_LIST_DIRECTORY 打开空目录，给 0～7 八种共享组合。
第二次允许全部共享，依次只要一种权限。添子目录（4）、经过目录（20）、删除子项（40）各需先前允许什么共享？
最后对照 rename.c 的 folder_over_open_folder_3。目标开着，只把共享从 7 改为 3，第 65 类标志 3 的状态和 IO_STATUS_BLOCK.Status 是什么？两个名字还在吗？

在仓库根用 MinGW-w64 编译，放到真 Windows 的本地 NTFS 临时盘上跑。仅在新建的 dirshare-进程号 里建空目录并清理。
每份留 Windows 版本、退出码和 58 行。open 后是十进制共享、十六进制权限，答 Win32 错误号或 0。rename 后是共享，答十六进制状态和关闭后两头是否可见。

```sh
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/dirshare.c -lntdll -o "dirshare-$arch.exe"
done
```

```bat
dirshare-x86_64.exe > dirshare-x86_64.txt
echo %errorlevel%
dirshare-i686.exe > dirshare-i686.txt
echo %errorlevel%
```

## self-d-043（B141⑦）

据微软 CreateFileMappingW、MapViewOfFile、FILE_DISPOSITION_INFORMATION_EX、MoveFileExW。
原卷 [deleting.c](../../tools/nt-answers/deleting.c) 问了 SEC_IMAGE 只剩 section、section 和视图都在时 DeleteFileW 的结果。
[imagedel.c](../../tools/nt-answers/imagedel.c) 补问只剩视图、不能执行的映像、直接设删除、关时删和改名覆盖。
第 64 类标志 3 和 7 的返回值相同吗？关掉最后一个视图或句柄以后，原名还在吗？能再删除吗？

在有两套 MinGW 的工作树根编好。真 Windows 上放在本地 NTFS，临时目录也用本地 NTFS，程序只操作新建目录里的自身副本。
留系统版本、两份退出码及各 63 行。ImageDel 后三段依次是映射种类（十六进制，0 数据、1000000 映像、11000000 不执行）、
保留什么（0 只有 section、1 两者、2 只有视图）、操作（0 删除、1 改名盖过它、2 关时删、3 第 13 类、4～6 第 64 类标志 1、3、7）。
win 是 Win32 错误号或 0，直接设删除时指打开句柄。nt 和 io 是返回状态和状态块，55555555 表示没调用或没写。
held、src 是释放前查目标、替换来源的错误号，after 是释放后查目标，cleanup 是最后删除目标。错误号 2 表示名字不在了。

```sh
mkdir -p target-cx
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/imagedel.c -lntdll -o "target-cx/imagedel-$arch.exe"
done
```

```bat
imagedel-x86_64.exe > imagedel-x86_64.txt
echo %errorlevel%
imagedel-i686.exe > imagedel-i686.txt
echo %errorlevel%
```

## self-d-053（B137⑤）

[原卷 wowmark.c](../../tools/nt-answers/wowmark.c) 通过 CurrentControlSet 打开，问第 3 类全名。
[controlset.c](../../tools/nt-answers/controlset.c) 对照 RegOpenKeyExW、RegEnumKeyExW、KEY_INFORMATION_CLASS。
只读 HKLM 下的 SYSTEM。枚举看得到几个 CurrentControlSet 和 ControlSet001？
普通打开和 REG_OPTION_OPEN_LINK 打开这两把及其 Services 时，第 0、3 类分别答什么？
SymbolicLinkValue 在哪一把，什么类型、多长？不读取值内容。请记录 Windows 版本、两份退出码和输出。
编号可能随系统配置而异，和原卷不同的单列，不据此假定机器只用一套配置。

```sh
mkdir -p target-cx
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/controlset.c -ladvapi32 -o "target-cx/controlset-$arch.exe"
done
```

```bat
controlset-x86_64.exe > controlset-x86_64.txt
echo %errorlevel%
controlset-i686.exe > controlset-i686.txt
echo %errorlevel%
```

## linkattrs（B200）

微软 CreateFileW 说明了 CREATE_ALWAYS 加 NORMAL 对隐藏、系统文件的保护，以及 OPEN_REPARSE_POINT 选中链接自身。
[linkattrs.c](../../tools/nt-answers/linkattrs.c) 给链接自己设普通、隐藏、系统、隐藏加系统四种属性，目标是三字节文件或不存在。
带 OPEN_REPARSE_POINT 分别用 CreateFileW 和 NtCreateFile 覆盖，传 0 和 NORMAL 是否相同？断链和有目标的链接答法是否一样？
记录两种入口的确切返回值和链接是否仍在。传 0 的实现不改，等真机答复。

仓库根编译。带到 Windows 本地 NTFS 上两个程序都有权创建符号链接的空测试目录，不要为这题改设置或提权。

```sh
set -eu
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/linkattrs.c -o "$TMPDIR/linkattrs-$a.exe" -lntdll
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\linkattrs-$a.exe" > "linkattrs-$a.txt"
    "$a $LASTEXITCODE"
    if ($LASTEXITCODE -ne 0) { break }
}
```

自建 linkattrs_work，已有同名目录即停。0 表示问完，每份 32 行。1 建目录或进入失败，2 准备失败，3 清理失败。
带回版本号、退出码和两份原文。题名末两项是原属性、传入属性，十六进制。首列答案为 Win32 错误码或 NT 状态（十六进制），成功记 0。
before、after 是链接名上的属性，400 位表示仍是链接。target 为目标长度，负数是取长度失败的 Win32 错误码的相反数。
## B141 大量打开后存盘

[save.c](../../tools/nt-answers/two-files/save.c) 原卷前四行的 MoveFileEx 都答 5，写入者的后续内容仍在 doc，new 原样保留。
加 `--many` 先各开 1200 个不同的文件，再照同一顺序问共享方式 0、1、3、7。只问这四行，另核对两种位数是否都和[原卷](../../tools/nt-answers/two-files/save.windows-2025.txt)一样。

~~~sh
mkdir -p target-cx
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -static -municode tools/nt-answers/two-files/save.c -o "target-cx/save-$arch.exe"
done
~~~

在隔离的真 Windows 上，临时目录用本地 NTFS。每次建 sv-many-进程号，用完自己清，重名不动。带回系统版本和两份原始输出。
若有 open= 或退出码 2，先看建临时文件和清理是否成功。

~~~bat
save-x86_64.exe --many > many64.txt
echo %errorlevel% >> many64.txt
save-i686.exe --many > many32.txt
echo %errorlevel% >> many32.txt
~~~

## B164 批量回收

依据微软 SHFileOperationW、IFileOperation::PerformOperations 和 IFileOperationProgressSink，问[批量题](../../tools/nt-answers/trashbatch.c)。
三项都要求回收。第一、二、三项分别占用时，哪些还在原处？第二项的 PreDeleteItem 返回 E_ABORT 时，PostDeleteItem、FinishOperations 和中止位怎么答？
比较同一批传给 SHFileOperationW、三次 DeleteItem 后执行、一次 DeleteItems 后执行，以及换回收标志时的结果。

在仓库根用 MinGW 编，两个 exe 放到隔离的 Windows 测试机，在可回收的本地卷、新的空工作目录用 cmd 运行。
题目只操作自己新建的 batch64、batch32 各 48 个小文件，会把部分测试文件送进该测试机的回收站，可能弹确认。已有同名目录直接退出。不要在日常环境跑，不清空回收站。

~~~sh
mkdir -p target-cx
make -j 3 -f base/tests/trash.mk "$PWD/target-cx/trashbatch64.exe" "$PWD/target-cx/trashbatch32.exe"
~~~

~~~bat
trashbatch64.exe --windows > batch64.txt
echo %errorlevel% >> batch64.txt
trashbatch32.exe --windows > batch32.txt
echo %errorlevel% >> batch32.txt
~~~

带回系统版本、卷种类、两份原始输出和弹窗情况。若有确认选取消并记行名。正常跑完有 END。字段见[记录](trash-batch.md)。offline 只在底座用替身做。

## B141 硬链接的删除共享

[原卷](../../tools/nt-answers/two-files/replace.windows-2025.txt)里，开着 doc 本身、不许共享删除，RP/del_own_r3 答 32。
开着同一文件的 other，RP/del_other_name_no_delete 却答 0，doc 消失。原题没记先开是否成功。
按微软 CreateFileW、DeleteFileW 和 ADR 0245，补问[同一份题](../../tools/nt-answers/two-files/replace.c)的 `--links`。
同名和异名，哪个先开，读、写、DELETE 三种再开是否都按同一规则？DeleteFileW 和申请 DELETE 的结果有无区别？
共享取 0、3、7。记录删完还没关时原名是否可见、原句柄读回内容和关完两个名字的内容。

在仓库根编两种位数。

~~~sh
mkdir -p target-cx
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -std=c11 -Wall -Wextra -Werror -static tools/nt-answers/two-files/replace.c -o "target-cx/replace-$arch.exe"
done
~~~

在隔离的真 Windows 上让 TEMP 和 TMP 指向本地 NTFS 临时目录。在 cmd.exe 运行，带回系统版本和两份完整输出，各应有十二行和 END。

~~~bat
replace-x86_64.exe --links > links64.txt
replace-i686.exe --links > links32.txt
~~~

## salvage-b-1 原 028（B141）

微软 DuplicateHandle、Handle Inheritance、CreateFileW 和 FILE_DISPOSITION_INFORMATION_EX 说明副本指向同一个文件对象。
[keep-close.c](../../tools/nt-answers/two-files/keep-close.c) 问带 FILE_FLAG_DELETE_ON_CLOSE 打开的文件。
第 64 类只给 8、再给 9 时，副本和原件之间最后一次设置是否都生效？副本先关，换成由子进程继承时又怎样？
xgone 的 unmarked_on_close 用普通删除标志，不能代答。底座表满时的资源错误是本地限制，真机不模拟这个上限。

在仓库根交叉编好，两份程序放测试机的空目录。以普通用户身份用 cmd 运行。不带参数用同进程副本，--inherit 只让程序自己开的子进程继承测试文件。
记录系统版本和四份原始输出，各七行和 END。三栏依次是原件、复制或继承的一方、再回到原件的 NTSTATUS，0 号操作跳过，left 为最后打开读回的错误号，0 还须内容等于 abc。

    x86_64-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/keep-close.c -o keep64.exe -lntdll
    i686-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/keep-close.c -o keep32.exe -lntdll

    keep64.exe > copy64.txt
    keep64.exe --inherit > inherit64.txt
    keep32.exe > copy32.txt
    keep32.exe --inherit > inherit32.txt
## B139 私有 DC 和类 DC

微软《Window Class Styles》《GetDC》《ReleaseDC》区分每窗一份和同类共用。
[owndc.c](../../tools/nt-answers/owndc.c) 的 own、common、class 三组都用同类的两扇窗口。
请核对放回时的返回值，擦背景和重画是否拿到同一份 DC，第二扇窗口取用时是否保留第一扇的颜色，先后销毁时哪个句柄仍有效。
特别看 class 组的 inherited、owner、restore、first_gone、second_same、both_gone。底座还没接 CS_CLASSDC，不能用底座答案判真机。

在仓库根编两种位数。

~~~bash
mkdir -p target-cx
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/nt-answers/owndc.c -lgdi32 -luser32 -o "target-cx/owndc-$arch.exe"
done
~~~

在隔离的真 Windows 桌面，留出左上角给小窗口，避免遮挡。用 cmd.exe 运行，带回系统版本、缩放比例和各十二行输出，若中断请保留 failed 行。

~~~bat
owndc-x86_64.exe --class > own64.txt
owndc-i686.exe --class > own32.txt
~~~

## B139 兄弟窗口混用裁剪

微软《Window Styles》《SetWindowPos》说明 WS_CLIPSIBLINGS、WS_CLIPCHILDREN 和换序。
[repaint.c](../../tools/nt-answers/repaint.c) 原卷 Order 只量过兄弟都带或都不带裁剪。
加 `--mixed` 后，mixed_ 后面的数从低到高三位依次表示最上、中间、最下的子窗口是否带 WS_CLIPSIBLINGS。
bottom 把最上面那扇放到底，top 反过来。clip 表示父窗口带 WS_CLIPCHILDREN，open 表示兄弟都不带裁剪。
想知道混用时，哪些窗口欠重画、欠哪几块，取完消息后还有几点不是最上面那扇的颜色。0 和 7 用来对照旧题。

在仓库根编两种位数。

~~~bash
mkdir -p target-cx
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O1 -static tools/nt-answers/repaint.c -lgdi32 -luser32 -o "target-cx/repaint-$arch.exe"
done
~~~

在隔离的真 Windows 桌面，留出左上角，按 100% 缩放用 cmd.exe 跑。带回系统版本和每份 32 行原输出。

~~~bat
repaint-x86_64.exe --mixed > mixed64.txt
repaint-i686.exe --mixed > mixed32.txt
~~~

## salvage-b-2 原 004（B171）

依据微软 OPENFILENAME、CommDlgExtendedError、IFileDialogEvents::OnFileOk 和 [ADR 0350](../adr/0350-file-panels.md)，沿用[文件面板题](../../tools/nt-answers/filepanels.c)。
在仓库根用 `mkdir -p target-cx && CARGO_TARGET_DIR="$PWD/target-cx" make -j 3 -f base/tests/panels.mk probe`，把两份 exe 给隔离的真 Windows 桌面。
只选测试文件。记录系统版本、代码页、位数和输出，别带真实路径。两种位数各跑一遍，把下面命令的 x86_64 也换成 i686。

```bat
panels-x86_64.exe aopen 1
panels-x86_64.exe wopen 1
panels-x86_64.exe wopen 16
panels-x86_64.exe wopen 15
panels-x86_64.exe comopen
panels-x86_64.exe comsave
panels-x86_64.exe comfolder
```

- 前四题同选测试机上已有的 `C:\cases\a.txt`，Explorer 式多选只挑一个时算几个尾零？容量只给 1 时，A 和 W 各答什么？再把 nMaxFile 换成 2，核对 need。
- 后三题第一次选择由回调否决。第二次取消和另选各做一轮。两次回调内能否取结果？取消以后 Show、GetResult 各答哪个 HRESULT？
- 盘根多选、保存时补扩展名、覆盖和长路径仍按 ADR 0350 的末节手验。本轮无窗口成绩只用于本项目回归。

## salvage-b-2 留给真机的旧题

按 3f792b0d 的原题保留线索。用 `git show 3f792b0d:docs/research/questions-for-windows.md` 找以下小节和命令，同号现页是别的题。
先取原始答卷，再据此决定是否需要扩展实现。

- wt 的 xaml.c 问特殊时长、负值和溢出。014 的 conhidden.c 问父程序换过标准端后，隐藏控制台继承什么。
- 030 的 two-files/image-delete.c 问映像只剩视图、关闭一份、标志 3 与 7、覆盖及运行中副本。只凭 deleting.c 不能推导全部状态码。
- 013 的 two-files/link-delete.c 另问 NT 入口。先比[已有的删除共享题](#b141-硬链接的删除共享)，未改共享判定。
## lang（B211）

微软公开的 GetDateFormatEx、GetNumberFormatEx、GetCurrencyFormatEx 说明如何选格式。各版 Windows 对 ar-EG、he-IL 的金额究竟加哪些方向符、货币符号在前还是后，fr-FR 的分组和金额内空格分别是哪一个码点，待问真机。先不从界面语言推断，不改运行时的双向标记和符号次序。

在克隆根目录编[小题](../../tools/nt-answers/langfmt.c)，两种位数各一份。

~~~sh
mkdir -p target-cx
for arch in x86_64 i686; do
  "$arch-w64-mingw32-gcc" -O1 -static tools/nt-answers/langfmt.c -o "target-cx/langfmt-$arch.exe"
done
~~~

在 Windows 的 cmd 中运行，带回系统版本、当前地区和原始 UTF-8 文件。第一行带星号的是当前默认地区，后面 30 行指定地区。不要经编辑器重排或替换空格。

~~~bat
for %a in (x86_64 i686) do langfmt-%a.exe > langfmt-%a.txt
~~~

## wt（B183）

按 [DurationType](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationtype) 和 [DurationHelper.Compare](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationhelper.compare?view=winrt-26100)，Automatic 的次序有说明。负时长、减出负数、相加溢出、特殊值的和差以及 Forever 对有限值的比较，还要问 Windows。只查未打包的桌面进程，单线程单元，不建窗口，不先初始化 XAML。

在仓库根编[原题](../../tools/nt-answers/xamlclass.c)和[静态方法题](../../tools/nt-answers/xamlvalues.c)。

~~~sh
mkdir -p target-cx
for a in x86_64 i686; do
  for t in xamlclass xamlvalues; do
    "$a-w64-mingw32-gcc" -O1 -static "tools/nt-answers/$t.c" -o "target-cx/$t-$a.exe" -lruntimeobject -luuid
  done
done
~~~

在真 Windows 的 cmd 中运行，带回系统版本及原始输出。第一题取通用工厂，第二题直接按接口号取静态接口。若某类取不到也请保留错误码。边界行依次是 HRESULT、成功时的类型和刻数，最后一行比较只看 HRESULT 和返回数。边界行不参与错误计数。

~~~bat
for %a in (x86_64 i686) do xamlclass-%a.exe > xamlclass-%a.txt
for %a in (x86_64 i686) do xamlvalues-%a.exe --edges > xamlvalues-%a.txt
~~~

## B141 子目录硬链接的第三个名字

依据 ReadDirectoryChangesW、CreateHardLinkW 和 FILE_NOTIFY_INFORMATION，[watchlink.c](../../tools/nt-answers/watchlink.c) 问一个文件已有两个名字时，往子目录再添第三个，旧名字和父目录还报什么？
再问只看一层、同名失败、建完马上删、同时听大小属性和写入。保留重复和次序，不能把底座的输出当真机答案。

在仓库根编好，放到隔离的 Windows 本地 NTFS 卷，在新的空工作目录运行。题目逐组新建 watchlink-进程号-组号 目录，重名就退出，正常完成时收掉自己建的文件和目录。

~~~sh
mkdir -p target-cx
x86_64-w64-mingw32-gcc -Wall -Wextra -Werror -O2 tools/nt-answers/watchlink.c -o target-cx/watchlink64.exe
i686-w64-mingw32-gcc -Wall -Wextra -Werror -O2 tools/nt-answers/watchlink.c -o target-cx/watchlink32.exe
~~~

~~~bat
watchlink64.exe > wl64.txt
echo %errorlevel% >> wl64.txt
watchlink32.exe > wl32.txt
echo %errorlevel% >> wl32.txt
~~~

带回系统版本、卷种类和两份原始输出。正常有六行 WL 和 END。题号依次是筛选位（十六进制）、递归、故意重名、立刻删。link 是错误号，成功为 0。
竖线隔开每批，后面是动作号和相对名。quiet 是等到超时，首批等 1500 毫秒、以后等 300 毫秒。incomplete、意外的 link 错误或出现 delete 错误要先查原因。

## salvage-b-3 待答的三份题

沿用 3f792b0d 的探针。本批只编译，未收对应实现。

### XAML 补问

依据 Learn 的 [DurationHelper](https://learn.microsoft.com/en-us/uwp/api/windows.ui.xaml.durationhelper)
和[桌面宿主](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/using-the-xaml-hosting-api)，
请在支持系统 XAML Islands 的真 Windows 上以未打包桌面进程运行[这份 C 题](../../tools/nt-answers/xaml.c)，记录系统版本和两种位数的输出。
不创建 UI。先核对四个工厂、静态 IID、GetIids、类名和普通时长操作。再看只取宿主、控件和资源工厂会不会受应用身份限制。
负一刻度能否构造？下标 0 到 4 依次为 Automatic、0、3、Forever、最大有符号 64 位刻度。比较、加、减的 HRESULT 各是什么？
成功时保留比较结果、DurationType 和刻度。失败时不解读输出参数。特殊值混算、负值和溢出另记，未计分。

第四批（salvage-b-4）补记 [IInspectable](https://learn.microsoft.com/en-us/windows/win32/api/inspectable/nn-inspectable-iinspectable) 三个方法的原答。
旧 0640 返回类全名和 BaseTrust，GetIids 列三个接口。现树 0519 前两项未实现，只列工厂和静态接口。
请分别保留四个类的类名、信任级别、GetIids 的 HRESULT 和成功时的值，以及每个 IID 的查询结果。
能单独查到 IAgileObject 时，列表里也有它吗？对照 STA 和 MTA。旧题的类名断言即使报错也请保留到 END 的整卷。

在 tools\nt-answers 下用命令提示符运行，ask 用 STA，mta 复查同一组静态方法。

```bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static xaml.c -lruntimeobject -lole32 -luuid -o xaml-%a.exe
for %a in (x86_64 i686) do for %m in (ask mta) do xaml-%a.exe %m > xaml-%a-%m.txt
```

### 无窗口控制台

依据微软《Process Creation Flags》《GetStdHandle》《SetStdHandle》《FreeConsole》和 [coninherit 的无窗口一行](../../tools/nt-answers/coninherit/windows-2025.tsv)。
在仓库根编[补题](../../tools/nt-answers/conhidden.c)，把两份 exe 各放进真 Windows 测试机的空目录，直接运行，保留系统版本和两份原样输出。

```sh
mkdir -p target-cx
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -std=c11 -O2 -Wall -Wextra -Werror -static -municode tools/nt-answers/conhidden.c -o "target-cx/014-$arch.exe"
done
```

- 顺序是 HC/2、3、0、1、END。0 是普通的无窗口控制台，1 用管道接走输出。两者的窗口号、进程数、默认缓冲尺寸、按名字开屏后写回读回、FreeConsole 后旧句柄问模式的结果是什么？
- 2、3 是 0 再开的两个无窗口程序。2 开完后，0 把标准输出和错误都改成另开的 CONOUT$，再开 3。old 是原标准输出的副本，more 是另开的句柄。两次各能否问出模式？要区分最初的标准端和现在标准栏指向的对象。

### 映像删除

[deleting.c 的真机答卷](../../tools/nt-answers/deleting.windows-2025.txt)只有 DeleteFileW，映像的 section 句柄一直拿到删除以后。
[image-delete.c](../../tools/nt-answers/two-files/image-delete.c) 按微软 CreateFileMappingW、MapViewOfFile、DeleteFileW、FILE_DISPOSITION_INFORMATION_EX 和 MoveFileExW 补问。
只剩视图、两份先关一份、普通数据视图各怎样？直接设第 64 类时标志 3 和 7 的状态码相同吗？空文件改名覆盖、SEC_IMAGE_NO_EXECUTE 和运行中的副本呢？
原题没有这些组合的 NTSTATUS，不能从 Win32 错误号倒推。待答前保留原来的改名、不带检查位和不执行映像的处理。

在仓库根交叉编译，将两份程序放到真 Windows 的空目录。普通用户 cmd 运行，只拷贝题本身到新临时目录。
各留系统版本、退出码和原始输出。无参数应有八行 ID/ 和 END。--peer 等副本进入 main，再删副本，须 live=1、done=1 和 END。
del、move、open 是 Win32 错误号，set 是十六进制 NTSTATUS。held、after 是释放前后查属性的错误号，retry 为还在时重删的结果，已不存在时沿用查询错误。

    mkdir -p target-cx
    x86_64-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/image-delete.c -o target-cx/id64.exe -lntdll
    i686-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/image-delete.c -o target-cx/id32.exe -lntdll

    id64.exe > id64.txt
    id32.exe > id32.txt
    id64.exe --peer > peer64.txt
    id32.exe --peer > peer32.txt

## linkcount（B200）

两种位数的 fclasses只问了普通文件第 54 类的状态和写入长度。
按微软 FILE_STANDARD_LINK_INFORMATION 和 [q_hardlink2.h](../../tools/nt-answers/q_hardlink2.h)，再用
[linkcount.c](../../tools/nt-answers/linkcount.c) 问同一文件的可用链接数、总数、待删位和目录位。只在真 Windows 的本地 NTFS 临时目录运行，普通权限即可。

- 两个名字分别打开，给第一个设删除时，两个句柄各答多少？取消后、照 POSIX 设删除后、关第一个后、最后一个也设删除时呢？和第 5 类哪几格不同？
- 给 11、12、13 字节，状态块、最后两个补齐字节和末尾哨兵怎样变？目录和匿名管道怎么答？
- 复制为只准同步、只读属性、读数据加同步，按第 8 类看实际权限，再看能否查第 54 类。

在仓库根编两份，复制到 Windows 测试目录后用 PowerShell 运行。

```sh
set -e
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/linkcount.c -o "target-cx/linkcount-$a.exe" -lntdll
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\linkcount-$a.exe" > "linkcount-$a.txt"
    "$a $LASTEXITCODE"
}
```

带回版本号、退出码和两份原文。跑完各 22 行，0 表示问完，1 是准备目录失败，2 是中途操作失败，3 是目录没有收干净。
access 是第 8 类的状态和权限，five 是第 5 类的状态和三格。s 是第 54 类的状态，io 是状态块里的状态和字节数，以上状态、权限和已写字节数用十六进制。
fields 是第 54 类的四格，失败时只看填充值有没有变化。pad 是末两字节，spare=1 表示成功时 12 字节以外或失败时整块仍是 A5。

## remotevol（B200）

两份 fclasses 只记录第 51 类 FileIsRemoteDeviceInformation 的状态和写入长度。
用 [remotevol.c](../../tools/nt-answers/remotevol.c) 查第一个字节。只读打开指定的现有文件和目录，无需管理员权限，不输出路径。

- 真 Windows 本地 NTFS 文件和目录各给 0、1、8 字节，状态块、首字节、后续字节怎么变？有已连接且获准使用的网络测试目录时，再用那里的样本做一次。
- 同一文件复制为只准同步、只读属性、读数据加同步，按第 8 类核对权限。哪些能查？匿名管道答什么？
- 有现成的测试符号链接，可在命令末尾另加它的路径。用 FILE_FLAG_OPEN_REPARSE_POINT 打开链接本身问三次。

仓库根编译两份。在 Windows 测试目录用 PowerShell 运行，下面用题目本身和所在目录作本地样本。

```sh
set -e
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -municode tools/nt-answers/remotevol.c -o "target-cx/remotevol-$a.exe" -lntdll
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\remotevol-$a.exe" ".\remotevol-$a.exe" . > "remotevol-$a.txt"
    "$a $LASTEXITCODE"
}
```

带回版本号、退出码和两份原文。0 表示问完，各 10 行，加链接后 13 行。1 是参数不对，2～4 是打开失败，5 是复制失败，6 是建管道失败。
access 是第 8 类状态和权限，s 是第 51 类状态，io 是状态块的状态和字节数，初值全 55。first 是首字节，初值 A5，spare=1 表示后面全是 A5。

## sharelabel（B204）

[q_stat.h](../../tools/nt-answers/q_stat.h) 比过同卷文件和目录，fclasses 记了给奇数个字节时的 Information。
[sharelabel.c](../../tools/nt-answers/sharelabel.c) 另问卷根，逐个对照 GetVolumeInformationByHandleW 和 GetFileInformationByHandle。
短答最后一个字节和长答对应位置一样吗？后一个字节还在吗？只报长度和是否相同。

仓库根编。两份 exe 带到普通账号的隔离 Windows 测试目录。选已有卷名至少 7 个字的本地 NTFS 盘，在盘内一个普通目录里运行，不改卷名。
两份程序只读打开这个盘的根、当前目录和题目自己的 exe。输出写在当前目录，请先确认没有同名记录。

```sh
set -eu
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -municode tools/nt-answers/sharelabel.c -o "target-cx/sharelabel-$a.exe"
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    $exe = (Get-Item ".\sharelabel-$a.exe").FullName
    & $exe ([IO.Path]::GetPathRoot($exe)) $PWD.Path $exe > "sharelabel-$a.txt"
    "$a $LASTEXITCODE"
}
```

带回系统版本、两份各 30 行和退出码。0、1、2 分别是卷根、目录、文件。bytes 是卷名的字节数，same 比整份卷信息，
by_handle 比名字和序列号，stat 比序列号。equal 比前缀，spare 查后面的哨兵。退出 0 一致，1 参数错，2 缺入口，
3 打不开，4 查不到完整卷信息，5 长度不合，6 有差异。底座外验另见共享盘卷名。

## volbounds（B200）

两份 [fclasses](../../tools/nt-answers/fclasses.c) 的 volume_5 给 17、19 字节时 Information 也是 17、19。
[volbounds.c](../../tools/nt-answers/volbounds.c) 问名字的长度字段和末字节，另核文件与目录的差异、拒绝时状态字和缓冲区、第 14 类的长度边界。
只读打开同一个本地 NTFS 卷上的测试目录和题目自己的 exe。只查卷，**不设卷**。

仓库根编好，带两份 exe 到普通账号的隔离 Windows 空目录，在 PowerShell 里运行。先确认没有同名记录。

```sh
set -eu
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static -municode tools/nt-answers/volbounds.c -o "target-cx/volbounds-$a.exe"
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    $exe = (Get-Item ".\volbounds-$a.exe").FullName
    & $exe $PWD.Path $exe > "volbounds-$a.txt"
    "$a $LASTEXITCODE"
}
```

带回系统版本、退出码和两份各 40 行。题号依次是目录 0 或文件 1、类、给的长度。s、io 和 bytes 用十六进制，
io 两项初值都是 55555555，bytes 是名字长度字段。same 比较短答和完整名字的前缀，spare 查后面的哨兵，changed 查全零输入是否改过。
退出 0 表示问完，1 参数错，2 缺入口，3 打不开，4 拿不到完整文件系统名。未问卷设置，特别是第 6、8 类给足长度，留待另行安排隔离卷。

## self-d-062（B153）换过标准输出，子进程的旧号接哪一端

已答（2026-12-30，两种位数一样）：换前标准出的副本接着子进程自己的控制台，另开的和它的副本只是字符设备，换后的跟着换成了哪只走，见[答案](../../tools/nt-answers/conhiddenstd.windows-2025.txt)。

真 Windows Server 2025 [coninherit 的「无窗口」](../../tools/nt-answers/coninherit/windows-2025.tsv)里，复制系统标准输出还能查屏幕，另开 CONOUT$ 只能查出字符设备。
父程序若在复制后用 SetStdHandle 把另开的 CONOUT$ 设为标准输出，跟过去的是最初那只、此刻那只，还是显式指定的那只？
[conhiddenstd.c](../../tools/nt-answers/conhiddenstd.c) 的两层子进程都用 CREATE_NO_WINDOW，不开新窗口，不写文件，不动调用者的标准句柄。

在仓库根编，放在隔离的 Windows 空目录里，分别从 cmd 运行。

~~~sh
mkdir -p target-cx
x86_64-w64-mingw32-gcc -Wall -Wextra -Werror -O2 -static tools/nt-answers/conhiddenstd.c -o target-cx/conhiddenstd64.exe
i686-w64-mingw32-gcc -Wall -Wextra -Werror -O2 -static tools/nt-answers/conhiddenstd.c -o target-cx/conhiddenstd32.exe
~~~

~~~bat
conhiddenstd64.exe > hidden64.txt
echo %errorlevel% >> hidden64.txt
conhiddenstd32.exe > hidden32.txt
echo %errorlevel% >> hidden32.txt
~~~

带回版本、两份输出和退出码。四行 CH/换没换/指定没指定 的前五格依次是换前标准出的副本、另开、另开的副本、换后标准出的副本、孙进程的标准出。
每格十六进制，1 是字符设备，2 是能继承，4 是能问模式，8 是能查屏幕。末格单列有无窗口。failed 或没到 END 不算答案。
## fxthree（B192）

按 Learn「ID2D1Properties」「D2D1_SUBPROPERTY」和 d2dprops 的序号，
[d2drange](../../tools/nt-answers/d2drange.c) 问 66 种内建效果的浮点、无符号整数、枚举和亮度向量。
Min、Max 存不存在？端点外、非有限值、枚举越界、错类型的 SetValue 报什么，读回是否变了？
题名末尾为入参的小端字节，答案为创建、写、读的 HRESULT，读值跟字节数和十六进制内容。
[d2dround3](../../tools/nt-answers/d2dround3.c) 问黑白点移动后的灰阶、剪切和锐度对预缩小核的影响、
溶解重画及平移后的选点、奇偶边界接模糊和阴影的范围。两种位数各留完整输出和系统版本。

在真 Windows 的仓库根目录用 MinGW-w64，在没有本地 d2d1.dll 的目录中用 cmd 逐行运行。

~~~bat
for %a in (x86_64 i686) do for %p in (d2drange d2dround3) do %a-w64-mingw32-gcc -O2 -static -Wall -Wextra -Werror tools\nt-answers\%p.c -o %p-%a.exe -ld2d1 -ld3d11 -ldxguid -lole32
for %a in (x86_64 i686) do for %p in (d2drange d2dround3) do %p-%a.exe > %p-%a.tsv
~~~

四份 TSV 都要有 device/context 成功和结尾 END。没有设备的留作失败记录。
## conscreen（B153）

已答（2026-12-30，两种位数一样）：默认 120×9001，看得见的 120×30；要 137×53 就是 137×53，看得见的 137×30，颜色照给。底座两行都对，见[答案](../../tools/nt-answers/conscreen.windows-2025.txt)。

[Process Creation Flags](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags) 和已有 conopen、stdgui 答案说明了不显示窗口和句柄类型。
与[换过标准端的题](#无窗口控制台)分开。[conscreen.c](../../tools/nt-answers/conscreen.c) 要问隐藏控制台初始的屏幕和视口各有多大、光标在哪、颜色、模式和代码页是多少。指定 137 列、53 行、属性 0x2e 时哪些跟着变？
标准输出和错误各写一个字，按名打开的 CONOUT$ 看到的光标和两个字是什么？

在真 Windows 上的仓库根目录用 MinGW 和 cmd 跑，记系统版本、地区和终端设置。两种位数各留 default、custom 两行。退出码非零也请记录。

```bat
x86_64-w64-mingw32-gcc -std=c11 -O1 -static tools/nt-answers/conscreen.c -o conscreen64.exe && conscreen64.exe > conscreen64.txt
i686-w64-mingw32-gcc -std=c11 -O1 -static tools/nt-answers/conscreen.c -o conscreen32.exe && conscreen32.exe > conscreen32.txt
```

## viewgone（B137）

[regshare 的原答](../../tools/nt-answers/regshare/windows-2025.tsv)里，父键删除后再建子键答 1018，重用名字后旧句柄读值仍答 1018。
[两种位数的 wowmark](registry-parent-view.md) 分别问过视图和末尾多一条反斜线。
[viewgone.c](../../tools/nt-answers/viewgone.c) 把它们合起来问。旧句柄的 NtOpenKey、NtOpenKeyEx、NtCreateKey
是否都答 C000017C？切换视图、名字末尾带反斜线时呢？另在新键上做对照。

仓库根编译，带两份 exe 到 64 位 Windows 的一次性普通测试账号。要有可写的 `HKCU\Software\Classes`。
只在下面建一个带进程号、时钟数的临时键，重用自己刚删掉的键名，遇已有键即停。按句柄逐个清理，不递归删。
第二组只在两边都能打开已有的 CLSID 时做。各在里面建一把同名临时键，只在 32 位一边建 Seen。
先拿 32 位一边作对照，再拿 64 位的父键指定 32 位，删除 64 位父键前后各问一次。只删临时键，不删 CLSID 或 Classes。
跨分支时真机是否转到另一把父键，旧句柄失效后结果会不会变？拿到答案再决定。

```sh
set -eu
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/viewgone.c -o "$TMPDIR/viewgone-$a.exe" -ladvapi32
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\viewgone-$a.exe" > "viewgone-$a.txt"
    "$a $LASTEXITCODE"
    if ($LASTEXITCODE -ne 0) { break }
}
```

带回版本、退出码、两份原文。第一组各 39 行，parent 是旧父键的视图。old、fresh 后两列是本次视图和末尾反斜线的条数。
视图 0 默认、1 选 32 位、2 选 64 位。open、ex 查已有的 Seen，create 试建 Test，状态为十六进制。
how 是处置，初值 99。第二组 low、before、after 共三行，依次为对照、删除前、删除后。
若只见 cross_skip，后面是两边打开 CLSID 的错误码（64 位在前），这一组没测。
退出 0 问完或跳过第二组，1 缺入口，2 打不开 Classes，3 准备失败，4 处置异常或收尾失败。
失败时按 check 打印的名字在测试账号核对残留。

## viewchain（B137）

[两种位数的 wowmark](registry-parent-view.md) 问了从选定的父键再开一级。按微软 RegOpenKeyExW 和
[Accessing an Alternate Registry View](https://learn.microsoft.com/windows/win32/winprog64/accessing-an-alternate-registry-view)，
再用 [viewchain.c](../../tools/nt-answers/viewchain.c) 问多经过一把两边共用的键时，第三次打开落在哪边。

- 机器根选 32 位，经 `SOFTWARE\Classes` 再开 CLSID，两次都省略视图时，和从根一次开完整路径一样吗？
- 中间或最后一次明选另一边后，实际路径和 NtQueryKey 第 7 类各怎么变？32 位和 64 位程序分开看。

在仓库根编两份。只读机器范围的上述三个位置，不枚举类和用户信息。

```sh
set -e
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/viewchain.c -o "target-cx/viewchain-$a.exe" -ladvapi32
done
```

复制到 64 位真 Windows 的空测试目录，用普通权限 PowerShell 运行。

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\viewchain-$a.exe" > "viewchain-$a.txt"
    "$a $LASTEXITCODE"
}
```

带回版本、退出码和每份 27 行原文。chain 后三位依次是根、中间、末级的选择，0 默认、1 选 32 位、2 选 64 位。
middle、child、direct 各列十进制打开结果和十六进制记号，ffffffff 表示没有取得记号。
后两列中间另报 low、high、other、error 或 -，分别是 32 位分支、64 位分支、其他路径、查名失败、未开到。
退出 1 表示缺查询入口，2 表示打不开机器根，3 表示关闭失败。退出 0 只说明问完，还要逐行看各次调用的结果。

## delreserve（B141）

xgone 的两份答案里，原方先关，接手方可以撤销后来设的删除。
反过来，父进程还没关，子进程用继承的句柄取消，父进程能看到吗？原文件最后是否还在？
[delreserve.c](../../tools/nt-answers/delreserve.c) 先做一遍对照，再先开 1100 个不同的文件。
每遍另开 66 份，逐份设删除。第 65 份设完关第 1 份，再设第 66 份。第 64、65、66 份由子进程取消。
关注三者是否一致，尤其是第 65 份。旧版到这里可能只在本地记删除。现树已有[续表](many-opens.md)和[登记失败处理](full-delete.md)，1100 份仍在续表容量内。

在仓库根编译。两份 exe 带到 Windows 本地 NTFS 的空测试目录，普通用户运行。

```sh
set -eu
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/delreserve.c -o "$TMPDIR/delreserve-$a.exe" -municode
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\delreserve-$a.exe" > "delreserve-$a.txt"
    "$a $LASTEXITCODE"
    if ($LASTEXITCODE -ne 0) { break }
}
```

带回系统版本、两份输出和退出码。fill 为先开的文件数。before、after、pending 是删除位，负数是查询错误码的相反数。
cancel 是取消错误码，0 成功。end 是关完再打开的错误码或读到的字节数和文件编号。前 63 份只报异常。
退出 0 问完，1 参数或新建工作目录失败，2 准备文件失败，3 设删除或关首份失败，4 子进程失败或超时，5 关闭或复读失败，6 清理失败。
已有 delreserve_work 即停，失败时可能留下该目录。仅在测试目录里核对残留。

## linkshare（B141）

[第 56 批](../../tools/nt-answers/q_hardlink2.h)的 link2_ex_open_target_posix 在目标共享删除时成功。
如果目标只共享读写，是否仍能替换？核对返回状态和 IO_STATUS_BLOCK，另看开着的句柄、关完后两个名字各读到什么。
[linkshare.c](../../tools/nt-answers/linkshare.c)沿用同步源句柄。共享 3 和 7 各问第 11 类替换、第 72 类替换、加 POSIX 三次。
这题只问已经打开的目标。Mac 上中途换入同一个目标，由定点测试对照。

在仓库根编。两份 exe 带到隔离的真 Windows，普通用户、本地 NTFS 临时目录。

```sh
set -eu
mkdir -p target-cx
export TMPDIR="$PWD/target-cx"
for a in x86_64 i686; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/linkshare.c -o "$TMPDIR/linkshare-$a.exe" -lntdll
done
```

```powershell
[Environment]::OSVersion.Version
foreach ($a in 'x86_64','i686') {
    & ".\linkshare-$a.exe" > "linkshare-$a.txt"
    "$a $LASTEXITCODE"
    if ($LASTEXITCODE -ne 0) { break }
}
```

带回版本、退出码和两份各 6 行原答。题名依次为类别、标志、共享。io 两项初值 a5a5a5a5、a5a5。
held 读原目标，x、y 是关完以后再读，原为 X、Y。短横线表示名字没了，问号表示没读准。
退出 1 没建好目录，2 准备或清理失败，检查本次临时目录 linkshare-进程号-计时值。

## namelen（B200）

[namelen.c](../../tools/nt-answers/namelen.c) 按 FILE_RENAME_INFORMATION 和 FILE_LINK_INFORMATION，问第 10、11、65、72 类替换已有文件时，目标名少半个 WCHAR 会怎样。
在普通用户的本地 NTFS 临时目录、64 位和 WOW64 各跑一遍。每次重新建 from（A）、to（B），只用自己的临时文件。记下系统版本。
`whole` 是完整的 to，`spare` 在名字外多留一字节，`half` 把 X 的低字节也算进名字，`short` 给的地方少两个字节。
`max`、`over` 传 65534、65536 字节的单段长名，段本身也超长，不能据此推断多段路径的上限。
比较返回值、io 是否仍是 55555555、from 和 to 的原文、是否多出 toX。减号表示不存在，问号表示读不出。24 组后应有 `NameLen/clean` 为 0。
尚无真机答案，半个 WCHAR 和超出 UNICODE_STRING 的目标都不据旧稿改返回值。

```sh
mkdir -p target-cx
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/namelen.c -lntdll -o "target-cx/namelen-$a.exe" || exit 1
done
```

只带这两个 exe 到测试机，在命令提示符里运行。

```bat
namelen-x86_64.exe > namelen64.txt
namelen-i686.exe > namelen32.txt
```

## eventpair（B131）

依据微软「Event Objects」「SetEvent」「ZwSetEvent」和 [WakeOne/auto、auto_twice](../../tools/nt-answers/wakeone/windows-2025.tsv)。
两条线程都准备等同一个自动重置事件时，连着两次 NtSetEvent 的前值是 0、0 还是 0、1？有几条等到、几条超时？
[新题](../../tools/nt-answers/eventpair.c) 分别问无人等、一个人等、两人只发一次、等第一人报到再发、手动重置。再各跑四轮两人连发。
immediate 是两人报到就发，twice 多等 50 毫秒，mixed 把一人的等待改成任意一个。报到和延时都不能证明已经排队，保留所有轮次。

从仓库根编，只带两个 exe 到真 Windows 测试机。在命令提示符里运行，给系统版本、两份原文和退出码。

```sh
mkdir -p target-cx
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/eventpair.c -o "target-cx/eventpair-$a.exe" -lntdll || exit 1
done
```

```bat
eventpair-x86_64.exe > eventpair64.txt
echo %errorlevel%
eventpair-i686.exe > eventpair32.txt
echo %errorlevel%
```

每份应有 17 行。prev 第二格为 -1 表示只发一次。woke、timeout 是成功、超时人数，left 是两次零时限再等的返回值，0 成功、258 超时。
题内没有补发。退出码 2 是设置失败或前值异常，3～5 是准备或分批等待失败，6～8 是收尾或等待异常。底座的受控时序单列。

## normname（B200）

微软 [MS-FSA](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/3d5c68f8-fbc5-4f94-a51d-3600a319fd45) 按打开的那一项算规范路径。
[normalized.c](../../tools/nt-answers/normalized.c) 已查大小写、短答和硬链接改名。另问盘根、管道和删除以后的名字。第 48 类在盘根、匿名管道、只给同步权限的文件上各答什么？
把另一个硬链接改名后，原来的两个句柄各答哪个名字？另开句柄设 POSIX 删除并关闭，原句柄还答哪一项？与第 9 类对比。

从仓库根编[新题](../../tools/nt-answers/normname.c)，把两个 exe 带到临时目录在本地 NTFS 卷上的 Windows 测试机。用命令提示符运行。

```sh
mkdir -p target-cx
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/normname.c -o "target-cx/normname-$a.exe" -lntdll || exit 1
done
```

```bat
normname-x86_64.exe > normname64.txt
echo %errorlevel%
normname-i686.exe > normname32.txt
echo %errorlevel%
```

每份完整输出 25 行。io 是状态和已写字节，len 是头中名字的字节数，均为十六进制。spare=1 表示写入范围外的填充还在。
tail 只比自建的路径末尾，stored 是盘上拼法，asked 是打开时的小写，other 包括未认出的内部名。dispose 的 lookup 是按改后名字查属性的十进制错误号，成功记 0。
保留系统版本、两份原文和退出码。1 是临时目录准备失败，2 是题中操作失败，3 是收尾失败。
## keys（B185）

依据微软《Keyboard Identifiers and Input Method Editors》《GetKeyboardType》《ToUnicodeEx》《GetKeyboardLayoutList》《WM_UNICHAR》《WM_KEYDOWN》和 [旧卷](../../tools/nt-answers/layouts/windows-2025.tsv.gz)。下面只在可丢弃的 Windows 桌面分别跑两种位数，记下系统版本、初始输入源和实际键盘。隔离题会装入并激活布局，末尾尝试恢复原 HKL，已装入的布局可能留在会话里。不要在日常桌面跑。

从仓库根目录用 MinGW 编 [layouts.c](../../tools/nt-answers/layouts.c) 和 [keyedges.c](../../tools/nt-answers/keyedges.c)。

```sh
for a in x86_64 i686; do
  for f in layouts keyedges; do
    "$a-w64-mingw32-gcc" -std=c11 -O1 -Wall -Wextra -Werror -static "tools/nt-answers/$f.c" -luser32 -o "$f-$a.exe"
  done
done
```

把 exe 放到测试机，在 cmd.exe 逐行运行。32 位把 x86_64 换成 i686。每轮从相同的干净桌面开始。请保留完整输出、退出码和装入失败的行。

```bat
keyedges-x86_64.exe > edges-x86_64.txt
keyedges-x86_64.exe --isolated > dead-x86_64.txt
layouts-x86_64.exe --isolated > six-x86_64.tsv
layouts-x86_64.exe --isolated-iso-jis > extra-x86_64.tsv
keyedges-x86_64.exe --manual > press-x86_64.txt
```

1. 无参数题问支持探测 FFFF、普通字、非 BMP 和无效标量。A、W 默认窗口过程分别返回什么，是否又有 WM_CHAR，何时到，lParam 是否原样？小键盘数字、运算符与小数点带 NumLock 前后各八档是否相同？
2. 隔离题在装入德语、激活、恢复前后分别问清单。容量为 0、1、2、4、8 时答几，写到哪格、顺序和错误码是什么？重音、重音接 X 在容量 0～3 时预览和实按分别写什么，接 E 时还合成吗？德语只设右 Alt 和显式 Ctrl+Alt 哪些档出欧元？修饰掩码从低到高是 Shift、Ctrl、Alt、右 Alt、左 Ctrl、右 Ctrl、左 Shift、右 Shift、左 Alt、NumLock 翻转位。
3. 六表补 32 位及西语 load。另卷在已配日文 106/109 键的测试机和北欧 ISO 键盘上跑。核对日元、ろ、转换、无转换、假名、英数和额外小键盘键。丹麦、芬兰、挪威、瑞典的 29、2B、56 和各 OEM、死键、AltGr、键名、反查是什么？核对实际 KLID，不能用 0411 美式字母区代替实物 JIS。
4. 手动题只在自己的 Keys 窗口试按，别输入个人内容，关窗结束。分别按左右 Shift、Ctrl、Alt，再试两侧一起按、先松左再松右。长按 A 两秒、右 Alt 加 E、死键接 E。分别在 NumLock 关和开时按小键盘 0、5、7、小数点、回车，按住 Shift 重做，另试长按 7 中途切换 NumLock 后松开。试上面的实物专用键。记录 wParam、lParam 的次数和第 24、29～31 位、WM_CHAR 次序及 GetKeyState 的左右位。末十列按 Shift、左 Shift、右 Shift、Ctrl、左 Ctrl、右 Ctrl、Alt、左 Alt、右 Alt、NumLock 排。

## net（B206）

在隔离的 Windows 测试账户里分别用 64、32 位的 MinGW 编 [netflags.c](../../tools/nt-answers/netflags.c)（`-ldnsapi -liphlpapi -lws2_32`）、
[netdns.c](../../tools/nt-answers/netdns.c)（`-ldnsapi`）、[netsel.c](../../tools/nt-answers/netsel.c)（`-lws2_32`）、
[netweb.c](../../tools/nt-answers/netweb.c)（`-lwinhttp`）、[netstore.c](../../tools/nt-answers/netstore.c)（`-lwininet`）。
现有 [Net](../../tools/nt-answers/net/windows-2025.tsv)、[Adapters](../../tools/nt-answers/adapters/windows-2025.tsv) 没分开的几件事还要问。

- `netsel` 的同一套接字同时问读、写、两样，返回几项，各报哪几位？MSG_WAITALL 失败后能否马上再枚举到读？末字节与关闭合报还是分开报？
- `netflags local` 的单一地址族里，另一族的标志、编号和开销还在吗？跳过单播又要前缀、要求所有接口、要求隧道次序时环回答什么？只查缓存的 localhost、尾点、子域和 TXT 空答各是什么状态？`netdns` 在两个位数下九类记录能否都转成宽字符？
- `netweb` 无参数先问选项，再接 [回环服务](../../base/tests/net-loop.py) 的端口。303、禁跟跳转、超过上限、延后响应头与正文、压缩分块各在哪一步返回什么码？带 `<端口> tls` 时自签证书的错误和回调标志是否分别为 12175、8？不导入证书。
- `netstore` 的 HTTP、HTTPS 和显式读 HttpOnly 各能看到哪几项？缓存流两次传位置 1，第二次是 bc 还是 ef？目前保留原有相对位置行为，等答案。只用测试账户，避免和日常 Cookie、缓存共用目录。
## cursor（B186）

依据微软「WNDCLASSEXW」「WM_GETICON」「GetClassLongPtrW」「GetCaretPos」「TTM_TRACKPOSITION」。
[补题](../../tools/nt-answers/cursoredges.c)在 Windows 独立桌面分别用 96、192 DPI 和左边或上边有副屏的布局跑。工具链在仓库根编，两个 exe 都要测。

```sh
for a in x86_64 i686; do
  "$a-w64-mingw32-gcc" -O1 -static tools/nt-answers/cursoredges.c -o "cursor-$a.exe" -luser32 -lgdi32 -lcomctl32
done
```

```bat
for %a in (x86_64 i686) do cursor-%a.exe --blink > cursor-%a.txt
cursor-x86_64.exe --ani
cursor-i686.exe --ani
```

1. 只有资源大图标的类，GCLP_HICONSM 和 GetClassInfoExW 的 hIconSm 各是空、原件还是缩图？第一次设小图标返回什么？清空、换回资源大图、换成 CopyIcon 后如何？窗口只设大图、再设和撤掉小图，SMALL2 会优先用类小图还是窗口大图的缩图？同一窗口连问是否同句柄？看 Icons 各行，宽为 0 表示空或不可读。
2. 16 个共享光标先按每屏感知装，再用不感知线程取，还同句柄、同宽吗？热点和单色掩码随倍数如何变？32 位的 CURSORINFO 多给四字节的结果怎样？
3. 每屏感知窗口、不感知调用者设 (17,23) 时，两种感知各读到什么？默认闪烁在移动前后像素何时翻转？不要改系统闪烁时间。
4. 延时分别传 -1、低字 0xffff 时各恢复哪些值？普通、气泡两种 TTF_TRACK | TTF_ABSOLUTE 在屏幕交界和工作区边缘的窗口矩形各是多少？副屏坐标为负时看 Tip/screen。
5. --ani 开窗六秒，鼠标放在客户区。红、蓝、红的步序里两次红帧停留是否分别为 100、300 毫秒？首尾连起来应看一段红。另记 Ani/draw 的三次颜色。不要用真机的光标文件。

## multi（B187）

依据微软 MonitorFromRect、MonitorFromWindow、EnumDisplayMonitors、WM_DPICHANGED、WM_GETDPISCALEDSIZE 和 WM_DISPLAYCHANGE。
[新题](../../tools/nt-answers/multi.c) 默认只枚举。以下在已有混倍数多屏的 Windows 测试桌面运行。
--observe 会显示自建窗口和菜单，最后留 30 秒记录自然发生的通知。不改显示配置，不请求休眠。
另跑 [dpiscreens.c](../../tools/nt-answers/dpiscreens.c) 对照隐藏窗口。

```bat
x86_64-w64-mingw32-gcc -O2 tools/nt-answers/multi.c -luser32 -lgdi32 -o multi64.exe
i686-w64-mingw32-gcc -O2 tools/nt-answers/multi.c -luser32 -lgdi32 -o multi32.exe
x86_64-w64-mingw32-gcc -O2 tools/nt-answers/dpiscreens.c -luser32 -lshcore -lgdi32 -o dpiscreens.exe
multi64.exe --observe > multi64.txt
multi32.exe --observe > multi32.txt
dpiscreens.exe > dpiscreens.txt
```

1. 主屏是否总是最先回调？跨接缝裁剪的 clip 顺序是否与 enum 相同？等面积 tie 选哪块屏？请保留设备名、矩形和主屏标记。
2. cross 用 SetWindowPos 给最大化窗口指定目标工作区。收到的 offer 是从旧窗口、待放尺寸还是目标工作区算的？程序选择目标工作区后是否仍最大化？移回再还原的矩形是多少？
3. visit 的 222×144 建议原点怎样定？负坐标时子窗口的客户点、菜单边缘和首项实际相差几像素？
4. 若测试环境恰逢显示变化，保留 display、offer、power 的先后、子窗是否收到、窗口落点和宽高。没发生就留空。不要为这道题改真实显示器或电源设置。
## self-b-001（B194）

[blendempty.c](../../tools/nt-answers/blendempty.c) 只用两个内存 DC。Window/be_alpha_bad 的 empty 是目标宽为零。
这次问来源逻辑宽高为正、经 MM_ANISOTROPIC 缩成零列或零行时，GdiAlphaBlend 和 GdiTransparentBlt
各答几、改不改错误码、动了哪些目标点？两边都缩到零与直接给零是否相同？目标从右往左时也一样吗？
每行先列 LPtoDP 的两个角，再列返回值、错误码和两行像素。8×4 是仍有面积的对照。

在仓库根编，带两份 exe 去真 Windows，用 cmd 各留 28 行。

```sh
d="$PWD/target-cx/self-b-001"
mkdir -p "$d"
for bit in x86_64 i686; do
  "$bit-w64-mingw32-gcc" -O2 -Wall -Wextra -Werror -static tools/nt-answers/blendempty.c -o "$d/blendempty-$bit.exe" -lgdi32
done
```

```bat
for %a in (x86_64 i686) do blendempty-%a.exe > blendempty-%a.txt
```

## services（B207）

微软 QueryServiceConfig2、ControlService 和 Task Scheduler 2.0。请在隔离的 Windows 测试机分别用 x86_64 和 i686 的 MinGW 编，留两份原始输出。

- <a id="self-c-024b207"></a>微软 EnumDependentServicesA/W。仅在允许建服务的隔离机，给 [svcenum.c](../../tools/nt-answers/svcenum.c) 加 `-static -ladvapi32`。
  A 为根，B 依赖 A，C 只依赖 B，D 依赖 A 和 B。四项禁用，不启动，退出前删除。查 A 时列不列 C？B 和 D 谁在前？
  查 B 时 C 和 D 的顺序呢？没给显示名时答什么？A/W 两版缓冲区给零、差一字节、刚好时分别写了几项，长度、计数和错误码怎么回？
  再看空集、筛选 0 和只有查询状态权限。下题的 Svc/enum 在启动前、运行中、停止后再问一次直接依赖。
- [svcconfig.c](../../tools/nt-answers/svcconfig.c) 用 `-static -ladvapi32`。仅在允许测试服务的独立机器跑，需要有创建服务的权限。
  失败动作带两项和一条命令，零缓冲报告多少字节？前置服务被依赖时拒绝停止的错误码是多少？未接受 NETBINDADD 时带回什么状态？
  题目让自己启动的服务退出一次，看服务管理器会不会给它换进程号。最后停掉并删除本题创建的两项服务。
- [tasklocal.c](../../tools/nt-answers/tasklocal.c) 用 `-static -municode -lole32 -loleaut32 -luuid`。先带 local 再不带参数。
  IEnumVARIANT 克隆后各自的位置、GetTasks 隐藏过滤、从旧对象读更新后的禁用状态分别是什么？忽略登记触发之后再手动运行、用 XML 更新各能否收到一次事件？
  动作只开本题自身并发事件。每日触发器关闭，任务和文件夹在题末删除。

## self-a-001（B186）

依据微软「CreateIconFromResourceEx」「DrawIconEx」「DestroyCursor」「GetGuiResources」。
用[光标题](#cursorb186)同一条编译命令重编 [cursoredges.c](../../tools/nt-answers/cursoredges.c)，在隔离的真 Windows 命令提示符运行。

```bat
for %a in (x86_64 i686) do cursor-%a.exe --skip > skip-%a.txt
```

两张自制图，三步都选第二张。真机能否装入？三次画到内存 DC 的颜色各是什么？预热一次后，每批建、删 32 次，
两批各完成几次，进程的 GDI 对象数是否回到原值？`?/` 后是取数失败的错误码。这里不换系统光标，不开窗口。

## self-a-003（B187）

据微软 EnumDisplayMonitors、MonitorEnumProc、SetViewportOrgEx 和 Window/dm_enum_window_dc_clip。
[接缝题](../../tools/nt-answers/multi.c) 在已有双屏或三屏的 Windows 测试桌面跑，主屏和副屏共边至少 131 像素。
只开自建 80×80 小窗，挪的是窗口 DC 里的视口，不改桌面设置。seams=0 表示没测到。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O2 tools/nt-answers/multi.c -luser32 -lgdi32 -o seam-%a.exe
for %a in (x86_64 i686) do seam-%a.exe --dc > seam-%a.txt
~~~

1. dc 的 rect 是两侧交集时，回调 DC 的 GetClipBox 报的 box 和 kind 是什么？提前停下和完整枚举有无区别？
2. SetViewportOrgEx 两轴各平移 2147483520 后，viewport 的 moved、ok、seen 如何？若有 shift 行，回调矩形和裁剪框各在哪套坐标里？请保留 enum 的屏幕位置和所有输出。
## installs（B208）

依据微软 Installer Object、IPropertyStore、System.AppUserModel.ID 和 IAppxFactory。
用 [installcom.c](../../tools/nt-answers/installcom.c) 在隔离的 Windows 上各问一次 32 和 64 位。MinGW 的命令见文件头。
Installer.Version 能否读到非空字串？新建 ShellLink 在内存里写 AppUserModelID、Commit 后立即 GetValue，三次 HRESULT 和读回的内容是否相同？
用带 appxpackaging.h 的公开 SDK 再问 AppxFactory 能否直接取得 IAppxFactory。没有头文件时输出 skip，不能当作类未登记。记录系统版本、位数和原始输出。

## self-a-004（B139）

据微软「Subclassing Controls」「WM_DESTROY」「WM_NCDESTROY」和 procinner 真机改名题。
在有两套 MinGW 的隔离 Windows 桌面，仓库根目录的 cmd.exe 编[编辑框题](../../tools/nt-answers/labelgone.c)，
第二份嵌[第 6 版清单](../../tools/nt-answers/labelgone.rc)。只操作自己建的控件。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools/nt-answers/labelgone.c -lcomctl32 -o plain-%a.exe
for %a in (x86_64 i686) do %a-w64-mingw32-windres tools/nt-answers/labelgone.rc -O coff -o six-%a.o
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools/nt-answers/labelgone.c six-%a.o -lcomctl32 -o six-%a.exe
for %v in (plain six) do for %a in (x86_64 i686) do %v-%a.exe > %v-%a.txt
~~~

1. 按 Esc、回车、销毁父控件返回时，编辑框都已销毁吗？A、W 两层分别测，S 用子类助手，M 在助手外再套 A，分别收到什么次序？
2. 月历点年份时两版都能找到编辑框吗？没有时请保留 installed=0 的行。退出码 1 只表示有组没收到预期次序，不能当成真机错误。

## self-b-005（B197）

依据 [gdipalpha 原卷](../../tools/nt-answers/gdipalpha/windows-2025.tsv)、微软 Graphics::DrawString、Graphics::SetClip 和 GetDIBits。
原卷只给变色点的透明度范围，请在真 Windows 的命令提示符、仓库根目录里跑两种位数的[原题和补题](../../tools/nt-answers/gdipalpha.c)，保留六份输出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools/nt-answers/gdipalpha.c -lgdiplus -lgdi32 -luser32 -o gdipalpha-%a.exe
for %a in (x86_64 i686) do gdipalpha-%a.exe > alpha-%a.txt
for %a in (x86_64 i686) do gdipalpha-%a.exe --pixels > pixels-%a.txt
for %a in (x86_64 i686) do gdipalpha-%a.exe --clip > clip-%a.txt
~~~

每张图 64×32，从左上按行，每点八位十六进制 AARRGGBB。两种位数的原卷是否相同？两类位图上，平滑线和椭圆边缘的透明度各是多少？
默认、ClearType、灰度三种字的颜色和覆盖范围是否相同？底从 00102030 换到 40102030，再裁到 [13,30) × [9,19)，笔画和空隙的第四字节怎么变？
## self-a-005（B181）

据微软「WM_DESTROY」「WM_NCDESTROY」「PeekMessageW」及 Window/destroy_tree，补问[同进程三层窗口](../../tools/nt-answers/hangtree.c)。
在隔离 Windows 桌面的仓库根用 cmd.exe 运行，记录系统版本、位数和原始输出。只建隐藏窗口，每组单独启动。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/hangtree.c -luser32 -o tree-%a.exe
for %a in (x86_64 i686) do for %m in (idle before inside) do tree-%a.exe %m > tree-%a-%m.txt
~~~

子线程正常取信、取信前停住、收到 WM_DESTROY 才停住，父线程分别等多久？孩子过程里只看 WM_APP 时，两层窗口都还在吗？
D、N 是孩子收到 WM_DESTROY、WM_NCDESTROY，R 是取信回来，d、n 是孙子。peek 和 end 的十位是孩子、个位是孙子。
resumed 为 0 表示父线程已从 DestroyWindow 返回并通知子线程，258 表示子线程等到题设上限才继续，-1 表示没等。
若没有 D，请保留 peek=-1 的输出。底座五秒是 ADR 0355 的选择，不能当作真机答案。

## self-b-006（B198）

据微软 ISequentialStream::Write、IStream::Seek 和 WIC 两次 Commit 的约定，保存失败不能算成功。具体在第几步报什么错没有真机答案。
在真 Windows 命令提示符、仓库根目录运行[内存流题](../../tools/nt-answers/wmpfail.c)，保留两份输出。只写内存，不需要把磁盘占满。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -Wall -Werror -static tools/nt-answers/wmpfail.c -lole32 -loleaut32 -lwindowscodecs -luuid -o wmpfail-%a.exe
for %a in (x86_64 i686) do wmpfail-%a.exe --trace > wmpfail-%a.txt
~~~

mode 0 是正常保存，1 是磁盘满，2 是少写一个字节，3 是定位失败。at 按真机首次保存的非空写入或定位次数从 1 起数，和底座的序号未必相同。
哪次失败在帧提交前就能看见（encoder=8000000a 表示还没调用编码器提交）？两层分别返回什么？还有后续写入吗？若两层都答成功，输出与正常文件是否一致？
退出 1 表示与底座的检查条件有差异，退出 2 表示探针没跑完。短写一组专测异常流，不能据此推断系统文件流会这样答。
## self-a-006（B184）

据微软 SetTimer、KillTimer 和真机 Window/timer_no_window，线程计时器要用返回的非零号撤销。ADR 0273 选用的号段是底座自己的约定。
[补问](../../tools/nt-answers/timerids.c)同一条线程连续给空窗口和 0 号，建到第 32769 个以前会失败吗？若失败，已建多少个、最后错误是什么？
若成功，有没有重复的在用号？每个不同的号能否撤掉？在隔离 Windows 测试桌面的仓库根用 cmd.exe 运行，记录系统版本和原始输出。

<a id="self-a-045b184"></a>self-a-045 加问 `--dispatch`。照 Window/timer_proc，最后两次各给一个不同的回调，各收到自己的号并能在回调里撤销吗？
建满才派发，最多等半秒。没建满先看 failed 和 error，十秒截止不当作容量。底座续号的次序仅为本地选择。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/timerids.c -luser32 -o ids-%a.exe
for %a in (x86_64 i686) do ids-%a.exe > ids-%a.txt
for %a in (x86_64 i686) do ids-%a.exe --dispatch > dispatch-%a.txt
~~~

只做一轮，间隔一分钟，取号最多十秒，随后撤销。若 failed=0 且 count 小于 32769，表示先到了题设时限，不能当作系统上限。

## self-b-007（B199）

据 Window/be_transparent、ro_mono 和 al_to_mono。原题分别问了彩色抠色、单色来源和 BitBlt 的单色目标。
请在真 Windows 的仓库根用 cmd.exe 跑[彩色抠到单色](../../tools/nt-answers/transmono.c)，保留两种位数各六行。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O2 -Wall -Wextra -Werror -static tools/nt-answers/transmono.c -o transmono-%a.exe -lgdi32 -lmsimg32
for %a in (x86_64 i686) do transmono-%a.exe > transmono-%a.txt
~~~

目标高四位初值 20 和 d0 互补。透明色依次选右两点、左两点、图外的颜色。左两点 RGB 等于来源背景色，最高字节分别是 00、ff。
TransparentBlt 是否成功？哪些位保留原值？转成黑白时是否也像 BitBlt 那样比较最高字节？error 的预置值为 57005。
## self-a-007（B172）

微软《GetQueueStatus》《PeekMessageW》《MsgWaitForMultipleObjectsEx》区分 QS_POSTMESSAGE 和 QS_ALLPOSTMESSAGE。
真机 Window/seam_peek_* 问的是投递和重画，没单问第二个投递标记。[补题](../../tools/nt-answers/postmask.c)只给本线程投一条。
请在隔离 Windows 桌面的仓库根用 cmd.exe 跑，保留系统版本、位数和两份原始输出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/postmask.c -luser32 -o postmask-%a.exe
for %a in (x86_64 i686) do postmask-%a.exe > postmask-%a.txt
~~~

刚投递、按消息号范围看但没找到、看到了没取走、只查过第一种、只查过第二种，各自还剩哪些标记？
status 是同时查两种的高低字。wait 和 available 各先等第一种、再等第二种，后者带 MWMO_INPUTAVAILABLE，均等零毫秒。
每个读数重投一条，收尾取走核对；0 是醒了，258 是超时。若没出 END，请一并留标准错误。
## keycreate（B137⑤）

微软《ZwCreateKey》的 Disposition 可以省略，《OBJECT_ATTRIBUTES》的 SecurityDescriptor 给新对象。
[这份题](../../tools/nt-answers/keycreate.c)要核对的是两种位数的实际回显。省略处置时建键、再带另一份权限打开、子进程重新打开，三次的保护位、ACE 次序和权限字串各是什么？第二次处置是否为 2？
在一次性测试用户的 Windows Server 2025 上串行跑，保留原输出。只在 HKCU 的 Software 下新建带进程号的临时键，同名则退出，正常结束时清理。

```bat
x86_64-w64-mingw32-gcc -O1 -static -municode tools/nt-answers/keycreate.c -o keycreate64.exe -ladvapi32
i686-w64-mingw32-gcc -O1 -static -municode tools/nt-answers/keycreate.c -o keycreate32.exe -ladvapi32
keycreate64.exe > keycreate64.txt
keycreate32.exe > keycreate32.txt
```

## self-a-008（B133）

微软《PeekMessageW》《GetMessageW》按 IsChild 收子孙消息。原题 Window/last_filter_parent 问过重画。
[补题](../../tools/nt-answers/childfilter.c)把线程消息、另一顶层窗、有主人的弹窗排在子孙前面，再插入另一消息号。
请在隔离 Windows 桌面用 cmd.exe 在仓库根执行，保留系统版本和两份原始输出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/childfilter.c -luser32 -o childfilter-%a.exe
for %a in (x86_64 i686) do childfilter-%a.exe > childfilter-%a.txt
~~~

look 两次只看能否都看见孙窗 G？take 首次分别用 PeekMessage 和 GetMessage 取走，再用 PeekMessage 取下一条。
换消息号后 other 是谁，left 还剩哪些？只等父窗的 WM_TIMER，先取到孙窗的 1 号还是父窗的 2 号？字母见[实测](child-filter.md)。

## self-b-008（B195）

依据微软「SetWorldTransform」「PlgBlt」「StretchBlt」「StretchDIBits」和 Window/sh_map_turned、sc_draw_turned。
真机原卷只用了几种颜色，同色相邻时看不出边界上的点来自哪一行、哪一列。请在 Windows 上跑[编号图](../../tools/nt-answers/skewblt.c)的两种位数，保留系统版本和两份输出。

1. 同一个矩形，先给三个角（box）和给宽高（stretch、dib）会取不同的点吗？第 1 组旋转后，第 2、3 组再分别挪 1/16、半个像素。和第 4 组斜切、第五组直角旋转对照。
2. 三个角本来就不成直角的 skew，旋转后边界的点归谁？mask 请求的来源四周各多一格，掩码也从第 1 列起读，返回值和留下的点各是什么？

在仓库根编，再在真机的 cmd 下运行。每份 36 行，返回值后是 22×18 个点，斜线分行，点号 1～9、a～c 是来源的三行，句点是原底色，问号是其他颜色。

```bat
x86_64-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/skewblt.c -o skew64.exe -lgdi32
i686-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/skewblt.c -o skew32.exe -lgdi32
skew64.exe > skew64.txt
skew32.exe > skew32.txt
```
## self-a-009（B139）

微软《LVN_BEGINLABELEDIT》《LVN_ENDLABELEDIT》《LVM_GETEDITCONTROL》和真机 ansiold 的 Label 覆盖普通改名。
[补题](../../tools/nt-answers/labelagain.c)问的是通知还没返回就重开、销毁的情形。请在隔离 Windows 桌面的仓库根用 cmd.exe 跑，记录系统版本和四份原始输出。某组提前退出时保留最后一行和退出码。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-windres tools/nt-answers/labelgone.rc -O coff -o again-%a.o
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/labelagain.c -lcomctl32 -o plain-%a.exe
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/labelagain.c again-%a.o -lcomctl32 -o six-%a.exe
for %a in (x86_64 i686) do for %v in (plain six) do %v-%a.exe > again-%v-%a.txt
~~~

next 在第一行结束通知里对第二行发 LVM_EDITLABEL。能否打开，外层返回后是否还活着、是否仍是当前框（second 的三位）？
两个通知各来了几次（notify），两次回车后各存了什么（rows）？edit 在开始通知里只销毁编辑框，begin、end 在相应通知里销毁列表。
开始请求是否返回非空（first），列表还在时最后能否查到编辑框（left）？尾号 0、1 表示拒绝、允许第一项。详见[底座实测](label-again.md)。

## self-a-011（B187）

依据微软 SetWindowPos、WM_WINDOWPOSCHANGING 和 MonitorFromWindow。[挪窗题](../../tools/nt-answers/multi.c)在隔离的 Windows 测试桌面跑。
要主屏左右已有不同缩放的相邻屏，竖着共边至少 160 像素。只挪测试自己的隐藏窗口。没有 pos 行表示没有合适的接缝。
在仓库根用 cmd.exe 运行，记录两屏缩放、系统版本和完整输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O2 tools/nt-answers/multi.c -luser32 -lgdi32 -o pos-%a.exe && pos-%a.exe --pos > pos-%a.txt)
~~~

请求位置在接缝左边 60 像素、共同顶边下方 40 像素。直接移动（0）最后的矩形和 DPI 是什么？
在窗口过程改到同一点（1、2）、加 SWP_NOSIZE（3）、重入改宽（4）、撤掉 SWP_NOSIZE 指定新宽（5）是否一致？
特别看主屏两倍、右屏一倍时的左上角。[底座实测](windowpos-dpi.md)只比走法，绝对落点待答。

## self-a-012（B180）

据微软 ShowWindow、WINDOWPLACEMENT 和原卷 Window/state_normal_11、zm_forcemin。前者记了取消息后的样式，
后者旁边还有另一扇窗口，只记了返回时的样式。请在隔离的 Windows 测试桌面仓库根用 cmd.exe 跑[补题](../../tools/nt-answers/forcemin.c)。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror tools/nt-answers/forcemin.c -luser32 -o force-%a.exe && force-%a.exe > force-%a.txt)
~~~

Force/ 后三项依次是旁边有没有另一扇窗口、起始状态（0 普通、1 最大化、2 已最小化、3 隐藏、4 最小化再隐藏再还原）、是否连调两次。
看 now 和 then 两段的样式、活动窗口、焦点和收到的消息。单窗返回时 WS_VISIBLE 还在吗？双窗取消息后主窗是否重新可见并最小化？
对照 0 和 4，看以前最小化过有没有影响。连调第二次答什么、收到几次 WM_SIZE？[底座实测](force-minimize.md)待对。
## self-c-008（B137）

据微软 Component Table、MsiQueryComponentStateW 和 [M10 第十二段](../../tools/milestones/install/keep.windows-2025.txt)。
[补题](../../tools/nt-answers/msitransitive.c)把同一条件给文件部件 B、空目录部件 E，二者都带 Transitive。
修复使条件从真变假以后，两者还登记着吗？查询答什么状态，E 的登记值是空串还是不存在？补装和不给条件卸载以后呢？
[底座实测](msi-transitive.md)只改了执行动作和找路径，登记格式没改。

只在能安装每机器 x64 包的空白 Windows 测试机上做。每种位数各用一份干净快照，记录版本、退出码和原始输出。
在仓库根目录用 cmd.exe 跑，另一份把 x86_64 改成 i686。用 M10 测试产品号、目录和类名，勿在日用机跑。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static -Wall -Wextra -Werror tools\nt-answers\msitransitive.c -o mt.exe -lmsi -ladvapi32
mt.exe --isolated > mt.txt
~~~

退出 2 是没指定隔离测试，3 是已有产品或目录、不能建测试目录。退出 0 只表示问完，还要看每次安装、修复和卸载的返回码。

## self-a-013（B133）

据微软 PeekMessageW、KillTimer 和 Window/timer_kinds，PM_QS_POSTMESSAGE 能取到计时器。
单独把 QS_TIMER 放到高字，真机接受吗？按父窗和按子窗有区别吗？同时到点的两个号各派发几次？
先投一条 9 号 WM_TIMER 时先取哪条？请在隔离 Windows 桌面仓库根用 cmd.exe 跑[补题](../../tools/nt-answers/timerpick.c)。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/timerpick.c -luser32 -o pick-%a.exe && pick-%a.exe > pick-%a.txt)
~~~

保留版本和七行输出。first、next 是撤销前两次看到的号，left、more 是撤销后，0 表示没有，-1 表示消息不合题意。
calls 是 1、2 号各回调几次。quick=0 表示取消息用时达到一整个周期，请复跑。[底座实测](timer-pick.md)。
## self-b-012（B196）

依据微软「CreateBitmap」「BITMAP」「GetBitmapBits」「SetBitmapBits」。Window/bitmap_bits 只写了 32 位的两个整点。
[设备相关位图补题](../../tools/nt-answers/ddbrows.c)在 Windows 仓库根用 cmd.exe 跑，记录系统版本和两份原始输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/ddbrows.c -lgdi32 -o ddbrows-%a.exe && ddbrows-%a.exe > ddbrows-%a.txt)
~~~

末位 1 在建图时给像素，0 在建好以后整张写。实际位数、行距和两次 read 各是什么？特别是 16 位建图能否直接给像素、按什么格式解，
部分写只给第二行第一个字节时 part 是多少，余下通道、第三行、单色和 24 位的行尾填充、16 位最高位怎么读回？
[底座对照](ddb-rows.md)只说明改前改后一致，没按推断改这些行为。
## self-c-009（B207）

微软 TASK_CREATION 和 IRegisteredTask::Enabled。[taskrace.c](../../tools/nt-answers/taskrace.c) 用两个 MTA 线程，
每轮新建带进程号的独立目录，登记的任务没有触发器，不运行。只在一次性 Windows 测试账号下串行跑，保留两份原始输出。
同名 TASK_CREATE 失败的一方答什么？更新动作同时禁用，两个调用是否都成功，保存的参数是哪份？删目录和登记一起做，失败的一方各答什么？
每组首轮和不符合预期的轮次印 HRESULT，saved 为 0 没读到预期参数、1 原动作、2 新动作。退出 1 也请留原文，退出 2 先查准备或清理。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static tools/nt-answers/taskrace.c -o pair64.exe -lole32 -loleaut32 -luuid
i686-w64-mingw32-gcc -O1 -static tools/nt-answers/taskrace.c -o pair32.exe -lole32 -loleaut32 -luuid
pair64.exe
pair32.exe
~~~

## self-b-013（B136）

依据微软「GetFontUnicodeRanges」「GLYPHSET」「WCRANGE」和 Window/memfont_remove。
[补题](../../tools/nt-answers/glyphs/ranges.c)在有 MinGW-w64 的 Windows 仓库根用 cmd.exe 跑，记系统版本、两份原始输出。
资源 1 是仓库自制的 KQone。即使末行不是满分也留整份输出，各机的字体文件可能不同。

~~~bat
echo 1 RCDATA "base/crates/host/src/fonts/kqone.ttf" > ranges.rc
for %a in (x86_64 i686) do (%a-w64-mingw32-windres ranges.rc -O coff -o ranges-%a.o && %a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/glyphs/ranges.c ranges-%a.o -lgdi32 -o ranges-%a.exe && ranges-%a.exe > ranges-%a.txt)
~~~

库存点阵字体 stock 有表吗？Symbol 的前几段是否同时列出低位别名和 U+F000 区，extra、missing 各多少？
坏 DC 的错误码、tiny 的 flAccel 和卸载后 held 的结果如何？[本地记录](font-ranges.md)。

## self-b-014（B136）

据 OpenType cmap、maxp 和 Window/memfont_glyph。[补题](../../tools/nt-answers/glyphs/cmaplimit.c)只用仓库自制的 KQone。
原版空格、A、B 对应 1、2、3。第二次把 A、B 的字形号各加一，重算校验和，字形总数仍为 4。
真 Windows 是否接受第二份？选中后逐字查 B 的答案和范围表是否一致，A 的号有没有变？
在有 MinGW-w64 的 Windows 仓库根用 cmd.exe 跑，记系统版本和两份输出。错误码只在接口失败时作参考。

~~~bat
echo 1 RCDATA "base/crates/host/src/fonts/kqone.ttf" > cmaplimit.rc
for %a in (x86_64 i686) do (%a-w64-mingw32-windres cmaplimit.rc -O coff -o cmaplimit-%a.o && %a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/glyphs/cmaplimit.c cmaplimit-%a.o -lgdi32 -o cmaplimit-%a.exe && cmaplimit-%a.exe > cmaplimit-%a.txt)
~~~
## self-a-015（B180）

真 Windows 2025 的 Window/zn_min_place 在最小化后挪到 (77,88)，仍报 WM_MOVE，实际矩形和还原位置不变。
[补题](../../tools/nt-answers/minpos.c)在隔离 Windows 桌面仓库根用 cmd.exe 跑，记系统版本、缩放和四份输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/minpos.c -luser32 -o minpos-%a.exe && minpos-%a.exe > min-%a.txt && minpos-%a.exe --normal > normal-%a.txt)
~~~

MinPos/ 后依次是最小化窗或普通隐藏窗、位置编号（0 对照、1 横轴最大、2 纵轴最大、3 两轴最小）、
给位置的方式（0 直接、1 窗口过程调完 DefWindowProcW 后写回）、标志（1 不改大小、2 不挪、3 两者都有）。
直接给和写回时 46、47 各带什么坐标？是否有 3（WM_MOVE）？same、normal 分别是窗口矩形、还原矩形是否保持。
普通窗的右、下边超出 LONG 时怎么落位？[底座记录](minpos.md)只跑了最小化组。

## self-a-016（B139）

[langtype.c](../../tools/nt-answers/langtype.c) 的旧卷是在系统代码页 1252 上给进程换清单问的。
请在系统代码页已经是 936、950、932、949 的 Windows 测试机上分别跑，记版本和两份输出，无需改系统设置。
在仓库根用 cmd.exe 执行

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -static tools/nt-answers/langtype.c -lgdi32 -ladvapi32 -o title-%a.exe && title-%a.exe --titles > title-%a.txt)
~~~

tail_create、tail_Edit、tail_Static、tail_Button 最后一个字是否与 tail_convert 一样？日文的三个 _len 是否都是 4 5？
prefix_0 到 prefix_4 逐字节加长，convert 后的数含结尾零，create 后的数是建成与否。两边的字是否一致，
尤其是繁中的 a4a4 和只留下一个字节的 a4？[底座记录](ansi-title.md)。
## self-c-012（B208）

依据微软 IPropertyStore、IPersistFile、[MS-SHLLINK] 的 PropertyStoreDataBlock、[MS-PROPSTORE] 的整数属性号和 [MS-OLEPS] 的 TypedPropertyValue。
在隔离的 Windows 测试目录放 [linkprops.c](../../tools/nt-answers/linkprops.c)，用两种 MinGW 各编、跑一遍。不双击链接，保留系统版本、位数、完整输出和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static linkprops.c -o link64.exe -lole32 -luuid
i686-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static linkprops.c -o link32.exe -lole32 -luuid
link64.exe
link32.exe
~~~

1. 刚写 AppUserModelID、再添 PreventPinning、删 ID 后，三组 keys 和 id 各多少？同一对象连续 Load 时旧值还在吗？
2. 手列的 A.B 能读回吗？删除再重建后属性块是否仍在末尾，是否多了自动生成的项？tail 比较只判底座生成的最小样本，Windows 多出其他块时保留差别。另请两边互读对方生成的链接，核对中文标识和布尔值。
3. 坏块及短读的 Load、GetValue 和 vt 各是什么？观察题还把原类型换成 VT_BLOB，核对更新同组另一项后能否原样写回。未据底座错误码推定 Windows 的答法。

## self-a-017（B187）

据微软 WM_GETDPISCALEDSIZE、WM_DPICHANGED、WM_DPICHANGED_BEFOREPARENT 和 GetDpiForWindow。
在已有两块缩放不同的屏幕、逐屏感知第二版可用的隔离 Windows 桌面，在仓库根用 cmd.exe 跑[隐藏窗口题](../../tools/nt-answers/multi.c)。
不改显示配置。请保留系统版本、两屏缩放和两份输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror tools/nt-answers/multi.c -luser32 -lgdi32 -o nested-%a.exe && nested-%a.exe --nested > nested-%a.txt)
~~~

0 直接挪到终点，1 在询问尺寸时再挪自己，2 在子窗前通知里挪父窗，3 两窗互挪至多六次。1、2 的 at 和 offer 跟 0 相同吗？
3 的 ask、peak 分别是多少？4 回原屏后再试，5 在询问里销毁，msgs 三个数（子窗前通知、父窗变更、子窗后通知的次数）各是多少？
6 由第二扇改第一扇的宽高，7 第一扇直接改自己，均改成 104×72 并给询问答 222×144。是否再次询问、是否采用建议尺寸？
[底座第 7 组](dpi-reentry.md)的父子窗仍报旧 DPI。真机 dpi 三个数（第一扇、子窗、第二扇）各是多少？
## self-b-017（B154）

据 PNG 的 Adam7 和微软 IWICBitmapSource::CopyPixels，矩形内的样本、每行所占的字节数可以直接核对。
本地对截断流和换宽的检查见[实测](wicpacked.md)。另问真 Windows 在哪一步发现截断，换了内容后是否还沿用原先解出的画面。
在隔离的 Windows 测试目录放 [wicadam.py](../../tools/nt-answers/wicadam.py) 和 [wicadam.c](../../tools/nt-answers/wicadam.c)，用 Python 3 和两种 MinGW 在 cmd 里运行。

~~~bat
python wicadam.py .
for %a in (x86_64 i686) do (%a-w64-mingw32-windres wicadam.rc %a.o && %a-w64-mingw32-gcc -O1 -Wall -Werror -static wicadam.c %a.o -lole32 -lwindowscodecs -lshlwapi -luuid -o adam-%a.exe && adam-%a.exe > adam-%a.txt)
~~~

请保留系统版本、位数、完整输出和退出码。adam4 到 adam9 的 712 个矩形能否都取到？adam7 在换流后 resize 是多少？
两张 cut 是建帧就失败还是两次取点都失败？换流和截断的判分是底座自检，真机若答成功也保留原样。

## self-b-018（B196）

据微软 SetDIBitsToDevice、Window/dib_to_device 和 al_setdev_rgb，已知部分扫描线的行序、纵坐标起点和 32 位最高字节。
[离屏题](../../tools/nt-answers/dibscans.c)另问极远来源在真 Windows 上的返回值、最后错误和实际改动点数。请在 Windows 的仓库根用 cmd 运行，保留系统版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/dibscans.c -lgdi32 -o scans-%a.exe && scans-%a.exe > scans-%a.txt)
~~~

rows 的 420 组里，给图的中间几行又挖掉一个矩形，有哪组返回条数或像素不同？三行 far 的 ret、error、changed 各是多少？
最后一组来源从图的下边界往外延伸，仍只给一张 2×2 的图。底座按几何交集保护目标，未对这些输入另定 Windows 错误码。

## self-a-019（B180）

据微软 BeginDeferWindowPos，分配失败答 NULL。真机 Window/layout_defer_zero 能开空批次，two/full 的 1158 测的是窗口。
[另题](../../tools/nt-answers/deferfull.c)先开一批准备移动隐藏窗口，再开空批次。默认共四批，
`--full` 遇到失败就停，最多开 32769 批。只在无人使用的隔离 Windows 桌面跑，可能暂时用完窗口管理器资源。
在仓库根用 cmd.exe 分别跑两种位数，保留系统版本、完整输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools/nt-answers/deferfull.c -luser32 -o batch-%a.exe && batch-%a.exe > few-%a.txt && batch-%a.exe --full > full-%a.txt)
~~~

open 的 stopped 为 1 时，开到几批、错误码多少？为 0 只说明本题没碰到上限。交还一批后能否再开？
结束最早一批时，WM_WINDOWPOSCHANGING 里再开空批、结束它能否成功，旧窗口是否仍到 (70,80)，其余各批能否收完？
## self-b-020（B195）

据 Window/stretch_mirror、stretch_rop、stretch_dibits 和 sc_draw_half，翻转、裁掉越界部分和缩一格的两种取样已有依据。
[离屏题](../../tools/nt-answers/stretchclip.c)先用 mirror 和 shrink 核对取样，再问来源整块在图外时两个入口各答什么。
在 Windows 的仓库根用 cmd 运行，保留版本、位数、完整输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/stretchclip.c -lgdi32 -o clip-%a.exe && clip-%a.exe > clip-%a.txt)
~~~

两种位数的 left、right、below、same、negative 是否都不改目标？ret 和 error 各是多少？底座只防止坐标运算溢出，沿用无交集时的返回值。

## self-a-020（B139）

真 Windows 2025 的 [Restyle/nocaption_pump、shift](../../tools/nt-answers/repaint/windows-2025.tsv)
只量了没系统菜单的重叠窗口。去掉标题栏、保留粗边框后，取消息和平移都没改变客户区大小。
[补题](../../tools/nt-answers/reframe.c)问客户区原点和每一段的消息数。请在隔离 Windows 桌面仓库根用 cmd.exe 跑，记系统版本、缩放和两份输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror tools/nt-answers/reframe.c -luser32 -o reframe-%a.exe && reframe-%a.exe > reframe-%a.txt)
~~~

每段依次是相对窗口的客户区原点、宽高，斜线后是 WM_WINDOWPOSCHANGING、WM_NCCALCSIZE、WM_WINDOWPOSCHANGED、WM_SIZE 次数。
plain 的 later 和 styled 原点一样吗？保留或同时去掉系统菜单、只留 WS_BORDER 或 WS_DLGFRAME、改成弹窗、临时加粗边框时，
哪几组在明确给 SWP_FRAMECHANGED 之前就收到了 WM_NCCALCSIZE？shift 的平移会不会改变结果？
## self-b-021（B139）

据微软 [ExtCreateRegion](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-extcreateregion) 和
[XFORM](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-xform)，传矩阵时按每个矩形变换。
[原题](../../tools/nt-answers/w_region.h)的 rgn_ext_create 只传空指针。
[新题](../../tools/nt-answers/extregion.c)在 32、64 位分别记录有无句柄、最后错误、外框和所有分带。

- 四块围成一个有孔的框。镜像、横竖互换和直角旋转后，边界是否仍在变换后的整数坐标上？空输入和不传变换时各答什么？
- 平移正负半格、差一点到半格、奇数坐标缩小一半，边朝哪头取整？平移恰好抵消半格时呢？
- 斜切和转过非直角后怎样分带？压成线、压成点、变换到最大坐标和刚越界时，返回值和错误是什么？

在真 Windows 上用 MinGW 编，保留两份原始输出。只建内存区域。

```bat
x86_64-w64-mingw32-gcc -std=c11 -O2 -static tools/nt-answers/extregion.c -o extregion64.exe -lgdi32
i686-w64-mingw32-gcc -std=c11 -O2 -static tools/nt-answers/extregion.c -o extregion32.exe -lgdi32
extregion64.exe > extregion64.txt
extregion32.exe > extregion32.txt
```

## self-a-022（B133）

微软《KeyboardProc》说钩子能阻止这条按键往下送。[Window/hook_keyboard_noremove、hook_keyboard_block](../../tools/nt-answers/window/windows-2025.tsv)
分别问过只看和拦键。两者合在一起，回调里又投递、再取或要求退出时，真机返回哪条、还剩哪条？

[补题](../../tools/nt-answers/keyagain.c)只装本线程 WH_KEYBOARD，给前台子窗送 F23。请在隔离 Windows 桌面的仓库根用 cmd.exe 跑，
中途不要切窗口或碰键鼠，记系统版本、两份输出和退出码。正常跑完每份六行。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/keyagain.c -luser32 -o keyagain-%a.exe && keyagain-%a.exe > keyagain-%a.txt)
~~~

K 是 F23 按下，P 是回调投给子窗口的 WM_KEYDOWN，Q 是退出码 37，- 是没有。calls 只数 F23 的 HC_NOREMOVE。
先看 pass、block。post 按父窗看，direct 直接看子窗，两者的 seen、left 是否都包含 P？again 在回调里取一次，第二个按下还在吗？
quit 不限窗口，退出消息是本次就看到了，还是下次才看到？[底座前后对照](key-again.md)。

## self-d-088（B141）

微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION 和 Server 2025 的 [Window/watch_pending、watch_room_*](../../tools/nt-answers/window/windows-2025.tsv)
给了七字名实交 26 字节、空间不足时交零字节的答案。[打包复测](notify-pack.md)保留了原容量判断。
[补题](../../tools/nt-answers/two-files/watchroom.c)只听新文件名，给 25、26、27、28 字节，哪一档开始拿到一条完整的 one.txt？
头一次就给这一档（warm0），和先用 64 字节接过一次 ab（warm1），结果一样吗？warm1 每行前一组是 ab，后一组才是 one.txt。
请在真 Windows 的空闲本地卷仓库根用 cmd.exe 跑，记文件系统、系统版本、退出码和各八行输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/two-files/watchroom.c -o watchroom-%a.exe && watchroom-%a.exe > watchroom-%a.txt)
~~~
## self-c-020（B208）

[Server 2025 的管道题](../../tools/nt-answers/pipes/windows-2025.tsv)里，anon_write_3 写 3 字节后还可写 4093，
full_shape 写过配额以后可写 0。第 24 类 FilePipeLocalInformation 在两端同时写、各自配额不同时怎么扣？
收到 3 字节只取走 1 字节，字节管道和消息管道各归还多少？消息头占不占配额？

[补题](../../tools/nt-answers/pipequota.c)在同一进程里建两条管道，各查空管、双向写入、读一字节、读完一边、两边读完。
server、client 各列可读量和可写余量。请在 Windows 验收副本根目录用 cmd.exe 跑，记系统版本、退出码和两份输出。每份应有十行。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/pipequota.c -o pipequota-%a.exe && pipequota-%a.exe > pipequota-%a.txt)
~~~

[本轮实测](pipe-quota.md)只改字节管道。消息管道等答卷。

## self-a-024（B187）

微软《TrackPopupMenuEx》定义了居中、靠右和靠下。[Window/menutall_pop_work_edge、pop_up、pop_neither_bottom](../../tools/nt-answers/window/windows-2025.tsv)
问过默认对齐刚好到工作区下边和改向上弹等情况。换成 TPM_VCENTERALIGN，菜单高为奇数时哪一边多一行？
若居中后伸出工作区一行，菜单下边对着原点、工作区下沿，还是另有落点？靠下、靠右时点在左上角又怎样？

[小题](../../tools/nt-answers/menuedge.c)在每台显示器开一扇小窗，先量菜单高度，再按实测高度算点。WM_ENTERIDLE 读矩形后关菜单。
请在隔离 Windows 桌面的仓库根用 cmd.exe 跑。最好有左边或上方的副屏，不必改布局。不要碰键鼠，记系统版本、缩放、退出码和每屏九行。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/menuedge.c -luser32 -o menuedge-%a.exe && menuedge-%a.exe > menuedge-%a.txt)
~~~

work 给工作区，at 是指定点，rect 和 item 是菜单和第一项的屏幕坐标。fit、short 对照默认对齐，middle-fit、middle-short
用高度减去向下取整的半高来算点，是否正好贴底要看实际矩形。[本轮只合并现有算法](menu-edge.md)，这些落点等答案再定。

## self-d-090（B140）

Server 2025 的 [notconn](../../tools/nt-answers/notconn/windows-2025.tsv) 里，没绑定的 IPv4 TCP 用 recv 答 10057，recvfrom 不取来源地址答 10022。
[补题](../../tools/nt-answers/notconn/entry.c)换成取地址或 WSARecvFrom 还一样吗？IPv6 和 IPv4 在这四种状态下逐项相同吗？监听端 FIONREAD 也答 0 吗？
在启用双栈的真 Windows 仓库根用 cmd.exe 跑。每题新开一只，串行，只绑本机。记系统版本、两份各 48 行、标准错误和退出码。先用原卷核对其中 12 行。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/notconn/entry.c -lws2_32 -o entry-%a.exe && entry-%a.exe > entry-%a.txt)
~~~
## self-b-025（B154）

据 PNG 扫描线、Up 滤波和 WIC CopyPixels 已能核对有效位。用[原命令](#self-b-017b154)和更新后的 wicadam.c、wicadam.py，另收 rows11～14、rows12-cut 五行。
前三张每行补齐后比 128 MiB 多 16 KiB，第四张正好 128 MiB。两种位数各能否读完 712 块？流只留前一半时，是在建解码器、取帧还是读末点时报错？
请带回系统版本、位数、退出码和完整输出。截断题连续取两次末点失败是[底座自检](wicrows.md)，真机有不同也原样保留。

## self-a-026（B133⑤）

真机 [Window/popup_click_outside、menutall_right_outside、menutall_pick_last](../../tools/nt-answers/window/windows-2025.tsv)
已分别答过窗外取消和滚后选项。[补题](../../tools/nt-answers/menuhit.c)问自绘项只有一截露出来时，鼠标从这一截拖到窗外松开，
菜单会立即关、还是继续等？WM_MENUSELECT 报哪几项？在窗口下边外点下去和在露出的部分点下去，返回值各是多少？

在隔离 Windows 桌面、主屏 100% 缩放、仓库根目录的 cmd.exe 运行。每个程序各跑三次，分别保留输出。

```bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/menuhit.c -luser32 -lgdi32 -o menuhit-%a.exe && for %n in (1 2 3) do menuhit-%a.exe > menuhit-%a-%n.txt)
```

每次先短点一次下箭头。若没露出黑条，记下画面情况，按 Esc，别把这一轮当作命中结果。
第一轮点黑条，第二轮在黑条正下方、菜单窗口下边往外约 10 像素的灰底上点一下。
第三轮在黑条按下，迅速拖到第二轮的位置松开，记下是否又滚动。若菜单仍开，保持鼠标位置，按 Esc，并注明是手动关的。
每轮 20 秒超时。draw4 是第四项重画时的上下边，from_bottom 是结束时鼠标离菜单窗口下边多远，正数在外。ret 只记录，不执行。
## self-b-026（B154）

据 PNG 的 PLTE、tRNS 和 WIC CopyPalette，反排索引和颜色表后，解出来的颜色应当不变。已建帧后改写同一个内存流，真 Windows 如何处理？
用[原命令](#self-b-017b154)和更新后的 wicadam.py、wicadam.c 收 palette15～19，保留系统版本、位数、完整输出和退出码。
15、16 反排，17 首色变透明，18 显式写不透明，19 颜色表缩到三项。请看 fresh 和回读的 pixel 是否仍是同一个颜色、read 的返回值及换回后能否读。
[本地判分](wicpalette.md)要求换表被拒、等价表可用。真机若缓存原图或给了别的结果，保留原样，mismatch 后仍继续下一题。

## self-c-023（B141⑮）

据 [Server 2025 的 save 原卷](../../tools/nt-answers/two-files/save.windows-2025.txt)，开着的名字不能盖，另一个硬链接名能盖。
请在真 Windows 的 NTFS 临时目录，用两种位数的 [save.c](../../tools/nt-answers/two-files/save.c) 加 `--moved`。
开着 1200 个文件，另开 dir\doc，给它加名 bak，再开一次 dir\doc 和一次 bak。三个句柄都共享读写删。
子进程把 dir\doc 搬到 doc，原位置建 next。分别留下早开的写句柄和添名以后开的写句柄。另一名 bak 全程开着。

- 两行的 move、cover、retry 各答什么？关掉最后一个写句柄前后，doc、bak、new 和 dir\doc 分别读到什么？
- 保留系统版本、退出码、原输出。incomplete 表示没走完全程，保留已答的部分，不算通过。Win32 命令提示符在题目目录执行

~~~bat
for %a in (x86_64 i686) do @%a-w64-mingw32-gcc -std=c11 -O1 -static -municode -Wall -Wextra -Werror save.c -o save-%a.exe
save-x86_64.exe --moved
echo %errorlevel%
save-i686.exe --moved
echo %errorlevel%
~~~

## bigreview-b（B230）

据微软 [PeekMessageW](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew)、
[SetParent](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setparent)、
[MsgWaitForMultipleObjectsEx](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-msgwaitformultipleobjectsex)
和真机 PK/peeked、Window/accel_typeahead、destroy_tree、timer_other_thread。请在隔离的 Windows 桌面用 cmd.exe 从仓库根运行，
记录系统版本和原输出。packetfocus 会激活自己的窗口并发一次 Unicode 按下和松开，运行时不要切窗口或碰键鼠。
计时题请空闲时重复三次，记录毫秒数，不要求每次一样。

~~~bat
for %a in (x86_64 i686) do for %t in (packetfocus destroybranch timerwake) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/%t.c -luser32 -o %t-%a.exe
for %a in (x86_64 i686) do (packetfocus-%a.exe & destroybranch-%a.exe & for /L %n in (1,1,3) do @timerwake-%a.exe)
~~~

- [packetfocus](../../tools/nt-answers/packetfocus.c) 只看按下，翻译后焦点从父窗 P 移到子窗 C。按 P 取消息，100、102、101 的归属和次序如何？
- [destroybranch](../../tools/nt-answers/destroybranch.c) 第一位收到 2 或 82 的孩子把兄弟改挂到自己（1）或另一个顶层窗（0）。
  改挂是否成功？被挪走的窗口从此以后各收几次 2 和 82？旧父窗销毁返回时它还在吗？82 组不计改挂前的 2。
- [timerwake](../../tools/nt-answers/timerwake.c) 第一只计时器到点后问过状态。等 QS_TIMER 时另一线程撤掉它，第二只何时叫醒，取到哪个号？

[treeend](../../tools/nt-answers/treeend.c) 据微软 TVM_ENDEDITLABELNOW 和 TVN_ENDLABELEDIT。
确认、取消、回车、退出键、移走焦点、通知里改焦点六组，分别有几次开始、结束和非空文字？结束后原编辑框还在吗，树项读回什么？
ansiold 的 Mdi 只记有没有结束。用同一隔离桌面，在仓库根用 cmd.exe 再跑两版控件。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-windres tools/nt-answers/labelgone.rc -O coff -o label-%a.o
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static tools/nt-answers/treeend.c -lcomctl32 -o treeend-%a.exe && treeend-%a.exe)
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static tools/nt-answers/treeend.c label-%a.o -lcomctl32 -o treeend6-%a.exe && treeend6-%a.exe)
~~~

## clean-a

B126 的[补题](../../tools/nt-answers/clean/README.md)单独收，不改上面的编号。在新目录运行 run.cmd，两种位数分卷。下列结果未收前不定实现。

| 题 | 问题 | 答后核哪里 |
|---|---|---|
| core、fixed、large | 主映像可移动和固定、32 位大地址，最高字节后一查和共享页两侧的状态、保护、区域长有何分别？主线程、子线程和 APC 的实际栈区与公开上下界相合吗？ | H/low、H/thread、host/build.rs |
| zero、exception | 开本进程线程时 ZeroBits 从 20 到 23、30 到 33 的状态和句柄写回？自抛异常给 15 和 16 个参数各收到几项，末项和顺序呢？ | H/calls、N/lib、N/exception |
| text、objects | 截断的补充平面字符替换几次？缺契约与缺普通库、重开后查名各报什么？同名映射重开加长后能否映射全长，最后一柄关后跨类型重建呢？ | H/nls、H/api_sets、H/calls |
| dispatch、messages、child | 只看时改的消息下一取还在吗？无上下文查名的错误？组合框信息短一字节、同线程和跨线程回写、两次恢复和子进程优先级的结果？ | N/hook、H/calls/narrow、H/child |
| devices、system | 主机名短一、无效索引回写、未连接与关后接收、目录掩码、重定向、两次取消各自错误？第 23、28 类多一字节与再次查询，长度、尾部和变化呢？ | N/adapters、N/socket、N/console、N/listing、N/info、H/parked |
| graphics、已有 vktri.c | 按有无运行时分组，哪些模块能开，精确名和变体各能查到吗？另在有设备的真机收 vktri 的 device 和默认组，分开记实例、设备、读回与失败阶段。 | H/opengl、H/vulkan、N/bundled |
| <a id="stubsb209"></a>80 | 2×2 | [stubedges](../../tools/nt-answers/stubedges.c)、[stubassoc](../../tools/nt-answers/stubassoc.c)、[stubreflection](../../tools/nt-answers/stubreflection.c)、[stubhard](../../tools/nt-answers/stubhard.c) | 均无，勿加夹具宏 | 前题 iphlpapi user32 ole32 shlwapi wtsapi32，第二题 shlwapi ole32 advapi32，第三题 advapi32，末题无 | 桌面、普通未打包进程，本地 NTFS 临时空目录。缩写和带主机位的 IPv4 前缀、鼠标设备矩形和显示范围、空 PIDL 流的字节、URL 歧义及短缓冲、远程标志宽度、常见扩展名的类别和标志、共享键查询反射时的状态和输出呢？单名和双名硬链接的首项、短读后续项、所需长度和前导反斜线呢？ | B209 P0621、P0632、P0634～0635、P0638、user32、shlwapi、kernelbase |
## gap-b（B231）

[shaperoom](../../tools/nt-answers/shaperoom.c) 只记容量和字形数。希伯来字母后面连四个 U+05B0，要八格才放得下，最后只报三个字形。
[shapepile](../../tools/nt-answers/shapepile.c) 再问一到六个附标，单独、跟在字母后面、两种交错时，哪些合并了，原来的字指向哪个簇？
阿拉伯文换成叠音符是否也不插圈？泰文和老挝文拆字、僧伽罗文和它拿文报缺字，和字体里有没有原字、部件、虚线圆有什么关系？
据微软 ScriptShape、ScriptBreak、GetGlyphIndicesW。只用内存 DC。另在真 Windows 的 cmd.exe 中从仓库根运行，回传两份文本。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/shapepile.c -lgdi32 -lusp10 -o shapepile-%a.exe && shapepile-%a.exe > shapepile-%a.txt)
~~~

[sidegap](../../tools/nt-answers/glyphs/sidegap.c) 接 [edit/margin](../../tools/nt-answers/edit/margin.c)。
Courier New 右边距不同，SimSun 设字体和恢复默认又是两对值。选到的字体、字符集、最小左右边距和两种留白各是多少？
只读 OpenType hhea 的两个度量。与原题相同的英文桌面上运行，记录缩放和系统语言。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/glyphs/sidegap.c -lgdi32 -luser32 -o sidegap-%a.exe && sidegap-%a.exe > sidegap-%a.txt)
~~~

[键帽](../../tools/nt-answers/glyphs/keycaps.c) 接 glyphs/families 的 icons_map 和 icons_fall。微软 IDWriteFontFallback::MapCharacters、IDWriteFont::HasCharacter。
同一个 U+20E3，单独问、少了选择符、跟着字母、数字、井号或星号，分别和谁同段？选中的字体本身有这个附标吗？换语言和原字体呢？

[调色板](../../tools/nt-answers/palreduce.c) 接 paletteuse 的 read_0_2_4、read_0_2_1。微软 GetDIBits、GetNearestPaletteIndex。
把真彩读成调色板下标时，选中 16 项和 256 项的表答得不同。从几项起变？精确命中、稍有色差、交换相邻像素顺序时，8、4、1 位各怎么选、怎么打包？

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/glyphs/keycaps.c -ldwrite -luuid -o keycaps-%a.exe && keycaps-%a.exe > keycaps-%a.txt)
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/palreduce.c -lgdi32 -o palreduce-%a.exe && palreduce-%a.exe > palreduce-%a.txt)
~~~

[刚删的 GDI 句柄](../../tools/nt-answers/gdilast.c) 接 dcmem 和 Window/memdc_delete_dc。微软 GetObjectType、GetObjectW、DeleteDC、DeleteObject。
真机已答刚删的内存 DC 还能问出 3、位图是 7，释放屏幕 DC 后是 0。再删一次、再建一个同类对象后，原句柄还能问到什么？错误码变不变？DIB section 也一样吗？

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdilast.c -lgdi32 -luser32 -o gdilast-%a.exe && gdilast-%a.exe > gdilast-%a.txt)
~~~

## self-b-028（B232）

据微软 Graphics::EnumerateMetafile、Unit 和 Metafile::PlayRecord。[gdipenum.c](../../tools/nt-answers/gdipenum.c)
在内存录一张 32×24 的 EMF+。单点指定左上角，截取 (4,3) 起 16×12，普通目标和改成 192×144 DPI 后各画多大？
看 origin、point 和 point_mm 的颜色计数与像素摘要。两点或零点的三点入口返回几，提前停止后还能不能从头读？
普通 EMF 的六种只读枚举各回调几次？无参数和 --dpi 都存原样输出，diff 是和底座离屏计算的差异，勿拿 --check 当真机答案。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipenum.c -lgdiplus -lgdi32 -o gdipenum-%a.exe && gdipenum-%a.exe > gdipenum-%a.txt && gdipenum-%a.exe --dpi > gdipenum-%a-dpi.txt)

## bigreview-d（B212）

[gdipalpha.c](../../tools/nt-answers/gdipalpha.c) 的 `--layout` 按 Graphics::DrawString 与 StringFormatFlagsNoClip 出题。
短框、NoClip、短框与 SetClip 相交三组相对长框各差几处？画完后底层 DC 的可见点是否恢复？请保留 ink 上下两段计数和提示编号。
[wicleft.c](../../tools/nt-answers/wicleft.c) 的 `screen` 按 GIF89a 的逻辑屏幕和图像位置出题。首帧、中帧、末帧移位时，
WIC 在哪一步决定画布大小？有 7 字节前缀、第二帧扩宽、第三帧扩高时能否保留前缀和所有像素？若报 mismatch 或失败也请保留完整输出。
在 Windows 仓库根的 cmd 中分两种位数执行，不用打印机或显卡。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -static tools/nt-answers/gdipalpha.c -lgdiplus -lgdi32 -luser32 -o layout-%a.exe && layout-%a.exe --layout > layout-%a.txt)
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -static tools/nt-answers/wicleft.c -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o screen-%a.exe && screen-%a.exe screen > screen-%a.txt)
~~~

## gap-a（B221）

两种位数分别问。用一次性 Windows 2025 桌面，100% 缩放，记系统版本。先在 Mac 仓库根编，带二十二个 exe 到 Windows，latepaste 按下文在隔离桌面运行，其余逐个运行，标准输出按程序名各存一份。

~~~sh
set -eu
mkdir -p target-cx/gap-ask
for cc in x86_64 i686; do
    for q in combofollow innerfollow linecapacity framefollow glassbounds mdifollow pointerbounds richtiming edit/latepaste edit/stepcaret edit/wordrange; do
        "$cc-w64-mingw32-gcc" -O1 -static "tools/nt-answers/$q.c" -o "target-cx/gap-ask/${q##*/}-$cc.exe" -luser32 -lgdi32 -lcomctl32 -ldwmapi || exit 1
    done
done
~~~

- [combofollow](../../tools/nt-answers/combofollow.c) 接 edit/top、comboitem。第 5 版带粗框的组合框，换 WS_EX_RIGHT 后哪一步重新摆按钮、编辑框和凸边？看每步外框、客户区、按钮和实际子窗。对照 P0526、N/window。
- [innerfollow](../../tools/nt-answers/innerfollow.c) 接 procinner。属性页和外层分别用 A 或 W 建，外层、页、按钮、标签控件各算哪一版？扩展组合框用三种样式，问里面的组合框类型、CBEM_GETEDITCONTROL 是不是里面的编辑框、给外层设字后哪层能取到。
- [linecapacity](../../tools/nt-answers/linecapacity.c) 接 ansimap 的 Line/WA。请另在已有的日文或中文系统跑这题，记 GetACP。给 A 过程多少字节，超过 7fff 以后是清零还是回绕？看 calls、room 和开头两格。对照 P0528。
- [framefollow](../../tools/nt-answers/framefollow.c) 接 movepaint 的 clean_calc100、200、300。WM_NCCALCSIZE 答 WVR_HREDRAW 等以后，子窗位置是否相对原来的整窗左上角？区分屏幕坐标、客户区坐标和欠画区，再决定怎么搬子窗。
- [glassbounds](../../tools/nt-answers/glassbounds.c) 接 glass 的 *_bounds。另找已有高缩放桌面复问。工具窗口、普通窗口，隐藏、显示、扩展玻璃和最大化的可见外框各比窗口矩形少几像素？
- [mdifollow](../../tools/nt-answers/mdifollow.c) 接 ansiold 的 Mdi。32 位的 subW 两行都答 A，是否和之前曾装过 A 版有关？在新客户窗口上独立改变先前版本、当前版本和转交函数。
- [richtiming](../../tools/nt-answers/richtiming.c) 接 richsmall。第 50 版什么时候决定显示竖条？比较 MoveWindow 当场和取消息后的 pos、moved、size 和样式前后，数字是嵌套深度和竖条位。
- [edit/latepaste](../../tools/nt-answers/edit/latepaste.c) 接 around 的 paste sel。只在一次性 Windows 桌面、已断开剪贴板共享且剪贴板本来为空时，带参数 --isolated 运行。题目会放临时文字并清掉。请对照延迟渲染前后、重选时和撤销后的文本、选区和修改状态。
- [edit/stepcaret](../../tools/nt-answers/edit/stepcaret.c) 接 edit/caret 的第 5 版 single_auto vis0。EM_SETSEL、EM_SCROLLCARET 之间就看插入符和文字原点，分清哪一步真的滚了、哪一步摆光标。换宽度看右端夹在哪。
- [edit/wordrange](../../tools/nt-answers/edit/wordrange.c) 接 edit/breakproc 的 insert。改在换行处及前后，断词过程从哪里开始重问，何时停，原来问的三种宽度都留。
- [pointerbounds](../../tools/nt-answers/pointerbounds.c) 接 pointers。请在没有触屏的机器上记录屏幕大小，比较鼠标、无效句柄的设备矩形，方形和凹多边形中心在外、触点范围相交时的分数和校正点。

## self-b-030（B233）

据微软 Encoder.Quality、JPEG Format Overview 和 ISequentialStream::Write，补问 [0599](wicjpeg.md) 没有真机对照的部分。
两种位数用 MinGW-w64 在 tools/nt-answers 编，分别在一次性 Windows 的 cmd 运行。图像和模拟写满都在内存里，不用真的填满磁盘。

~~~bat
gcc -std=c11 -O1 -static wicjpeg.c -lgdiplus -lwindowscodecs -lole32 -loleaut32 -luuid -o wicjpeg.exe
gcc -std=c11 -O1 -static wmpfail.c -lwindowscodecs -lole32 -loleaut32 -luuid -o wmpfail.exe
wicjpeg.exe > jpeg.txt
wmpfail.exe --jpeg --trace > write.txt
wmpfail.exe --jpeg --retry --trace > retry.txt
~~~

- [wicjpeg](../../tools/nt-answers/wicjpeg.c) 不带 --check。五个编码器各答参数区多大、几项、什么类型和范围？JPEG 的默认值、质量 0 和 100 在两条路径上量化表总和、采样和误差相同吗？改完属性包后哪一档生效？440 和关闭 APP0 配合 Exif 能否写出？
- [wmpfail](../../tools/nt-answers/wmpfail.c) 的 --jpeg。磁盘满、短写分别在写行、提交帧还是提交编码器时报错，报什么码？重试会继续写吗？若中途跳到清理，frame 栏为最先报错那一步，encoder 的 8000000a 表示没调。请保留非零退出时的输出。
## self-a-028（B221）

[showclip.c](../../tools/nt-answers/showclip.c) 接 movepaint 的 fresh_clip_none 和 MoveKidClip/fresh_plain_none。
三位依次是父窗裁子窗、子窗裁孙窗、子窗裁兄弟。P、C、G 是父、子、孙，nc* 表示 WM_NCPAINT 的 wParam 为 1。
竖线隔开 ShowWindow 当场、返回时的可见性与三层待画标记、取消息时。请在一次性 Windows 桌面从仓库根用 cmd.exe 跑

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/showclip.c -luser32 -o showclip-%a.exe && showclip-%a.exe)
~~~

- 0、1 随父窗显示。父窗擦背景时藏起孩子（1），后面还给谁发边框和背景？连续两层裁剪时孙窗何时画？
- 2～5 单独显示孩子。父窗分别还没取消息、已画完、只欠左上角、重新标了整个客户区。是否只有第一次整块欠画才提前擦孩子？带 WS_CLIPSIBLINGS 的一样吗？

## self-b-031（B234）

据微软 ISequentialStream::Write、IWICStream::InitializeFromIStreamRegion 和两层 Commit，补问[保存多帧 GIF](wicgif.md)。
在一次性 Windows 的 tools/nt-answers 目录用两种位数的 MinGW-w64 各跑一遍，分开留输出。用内存流，无须填满磁盘。

~~~bat
gcc -std=c11 -O1 -static wmpfail.c -lwindowscodecs -lole32 -loleaut32 -luuid -o wmpfail.exe
wmpfail.exe --gif --trace > gif.txt
wmpfail.exe --gif --trace --retry > gif-retry.txt
~~~

[三帧题](../../tools/nt-answers/wmpfail.c) 的第二、三帧分别加宽、加高。真机是否回填，流不能定位但三帧一样大能否写？子流只差尾标、少两个字节或只能装一半，各在哪一层报什么错？
请保留非零退出时的输出。frames 是已提交帧数，hr 是当次帧结果，encoder 是首次封尾的结果。重试或再建帧能成功吗，是否会继续写？以真机实际调用次数为准。
## self-a-029（B209）

微软 SHGetPropertyStoreForWindow 和 IPropertyStore 说明了按窗口存取、枚举、清空属性。
[windowprops.c](../../tools/nt-answers/windowprops.c) 只建自己的两个隐藏窗口。真机不定义 WINDOWPROPS_FIXTURE。
在一次性 Windows 桌面，从仓库根用 MinGW-w64 的 cmd.exe 跑，保留系统版本和两份标准输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static tools/nt-answers/windowprops.c -lshell32 -lole32 -luuid -luser32 -o windowprops-%a.exe && windowprops-%a.exe --probe)
~~~

- 空表取第 0 项返回什么？第二个接口在第一个接口 Commit 前是否已能读到值？空表和清空后是否都列出零项？
- 清空再销毁窗口，原接口 GetCount 的返回码和计数各是多少？用旧句柄再请求接口呢？不要在两次调用之间另建窗口。

## self-b-032（B177）

微软 OffsetClipRgn 的位移按逻辑单位给。[旧题](../../tools/nt-answers/w_region.h)量了整格平移，
[补题](../../tools/nt-answers/clipshift.c)把水平比例改为 1.5，改变方向、半格原点和斜切。
位移含半格时如何取整？连续两次和一次移两倍是否相同？请对照 clip 的左边、meta 的边界和 row 的可见点。
只用内存 DC。在真 Windows 的 tools/nt-answers 目录用两种位数的 MinGW-w64 各跑一次，分开保留 24 行。

~~~bat
gcc -std=c11 -Wall -Werror -O1 -static clipshift.c -lgdi32 -o clipshift.exe
clipshift.exe
~~~

## systools（B240）

微软 Windows Commands 的 [where](https://learn.microsoft.com/windows-server/administration/windows-commands/where)、
[findstr](https://learn.microsoft.com/windows-server/administration/windows-commands/findstr)、
[robocopy](https://learn.microsoft.com/windows-server/administration/windows-commands/robocopy) 和
[certutil](https://learn.microsoft.com/windows-server/administration/windows-commands/certutil) 没列全这些边界的退出值。
用 [systools.c](../../tools/nt-answers/systools.c) 问真 Windows。普通账号，英文系统，在空文件夹运行两种位数。
每份只交标准输出，记系统版本。每行给题名、进程退出值（八位十六进制）、标准输出字节数。create 表示程序没起，wait 时先等程序退出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Os -Wall -Wextra -Werror -static systools.c -o systools-%a.exe
for %a in (x86_64 i686) do systools-%a.exe > systools-%a.tsv
~~~

- where 混合命中和未命中、无扩展名、非法开关，findstr 找不到文件、无换行、非法参数时各答多少？核 where.c、0780。
- robocopy /L 首次只列、缺源目录，xcopy 无匹配和 /L，分别算不算成功或已复制？核 robocopy.c、0781。
- 重定向输入时 timeout /t 0 和 choice /t 1 的状态怎样？certutil 省算法时，abc 的摘要是哪种？缺文件、第二次编码同一目标如何报错？
- 已存在文件的 fsutil、文件缺失的 icacls、服务缺失的 sc、任务缺失的 schtasks、LIST 加 /NH 的 systeminfo 返回哪一个完整状态？核 0782、0784、0785 和 icacls.c。
## self-a-030（B221）

[真机 ncclip](../../tools/nt-answers/ncclip/windows-2025.tsv) 有第一次激活和竖条换位置时改动的总点数。
[补题 ncparts.c](../../tools/nt-answers/ncparts.c) 把箭头、槽、交角分开数。请在隔离 Windows 桌面、100% 缩放下，从仓库根用 MinGW-w64 的 cmd.exe 跑，保留系统版本和两份输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/ncparts.c -luser32 -lgdi32 -o ncparts-%a.exe && ncparts-%a.exe > ncparts-%a.txt)
~~~

- on、again、off 连续激活两次再取消，分别画了哪里？quiet 带 -1 不重画，仍问图标吗？owner 的 measure、draw 次数和普通菜单差多少？
- h、v 各自从 40 到 70，箭头和槽各动几个点？same 再设 70、page 改页长、pos 用 SetScrollPos 改到 20，另一条和交角也画吗？
## self-b-033（B235）

据 ISequentialStream::Read、Write 和 IStream::Seek，传输可能只完成一部分。真 Windows 的 WIC 写多页 TIFF 时，
读回上页目录、回填、写 Exif 和末页分别在哪一步？失败时帧和文件各报什么码，能否重试？GDI+ 的状态码呢？
[内存流题](../../tools/nt-answers/wmpfail.c) 只用内存。请在真 Windows 的 tools/nt-answers 下用两种位数的 MinGW-w64 各跑一次，分别保留输出，包括非零退出时的记录。

~~~bat
gcc -std=c11 -O1 -Wall -Werror -static wmpfail.c -lwindowscodecs -lole32 -loleaut32 -luuid -o wmpfail.exe
wmpfail.exe --single --trace > single.txt
wmpfail.exe --tiff --trace > pages.txt
wmpfail.exe --tiff --retry --trace > retry.txt
wmpfail.exe --plus --trace > plus.txt
~~~

frames 是已提交页数，hr 是建流或写帧这一路的结果，encoder 为 8000000a 表示还没提交文件。abandon 有意省略最后的提交，
stale 数归还最后一份流引用以后的读、写和定位。底座的故障位置、返回码和重试限制不当作真机答案。

## self-b-034（B236）

据微软 Metafile 构造函数、ENHMETAHEADER、ISequentialStream::Write。请在一次性 Windows 测试目录，用 64、32 位 MinGW-w64 各编一次[录制题](../../tools/nt-answers/gdiprecord.c)，分别保留三份输出。文件题用 GetTempFileNameW 新建，跑完删除。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdiprecord.c -lgdiplus -lgdi32 -lole32 -luuid -o gdiprecord.exe
gdiprecord.exe > record.txt
gdiprecord.exe --edges > edges.txt
gdiprecord.exe --bounds > bounds.txt
~~~

- 主卷的 dst=0、1、2 分别为内存、文件、流。unit=0 表示不传矩形。说明「画图」在文件头里占几格，是否含应用名？自动框和显式框如何取整？模式 1、2、3 依次少写一字节、报满、写零字节。请对照开始、画图、结束三步的状态和实际长度。模式 4 不取画布就释放，是否写流？
- edges 问非法单位、独占文件、没取画布就释放时的返回值和头尾。bounds 只用普通 EMF 的 GetDC 画 Rectangle(2,3,24,20)，不传框。底座六种写法都答 bounds=0,0,-1,-1，frame=0,0,-26,-26。PatBlt 同位置有范围。待核真机画笔边界和右下角取法，未改 GDI。
- bad、complete 和退出码是本地自验条件。请保留非零退出时的输出。--reenter 专供底座检查重入保护，不用在真机上跑。

## self-a-031（B139）

[Shape/mirror](../../tools/nt-answers/shape/windows-2025.tsv) 有客户原点和可见的边界，[edit/comboitem](../../tools/nt-answers/edit/comboitem.windows-2025.txt) 有编辑子窗映回的矩形。
[mirrorclient.c](../../tools/nt-answers/mirrorclient.c) 把中间几步分开问。请在隔离 Windows 桌面、100% 缩放下，从仓库根用 MinGW-w64 的 cmd.exe 跑，保留系统版本和两份输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/mirrorclient.c -luser32 -lgdi32 -o mirrorclient-%a.exe && mirrorclient-%a.exe > mirrorclient-%a.txt)
~~~

- out、in、both 各映一个点、一个矩形、三个点。两头都镜像时偏移量和横坐标的次序怎样？直接用 ScreenToClient 的 back 和 MapWindowPoints 是否相同？
- 父窗带和不带 WS_EX_NOINHERITLAYOUT 时，比较 style、zero、hits。ChildWindowFromPoint 在两端的哪一列换窗口？
- size 只改子窗宽、grow 只改父窗宽。各发哪些 WM_MOVE 和 WM_WINDOWPOSCHANGED，标志、normal 和窗口左右端怎样变？
- 窗口改成只剩右 60 列以前和以后，GetDC 和 GetWindowDC 的布局是否相同？第 0 列和裁剪框分别在哪？
## gap-d（B213）

[infobounds.c](../../tools/nt-answers/infobounds.c) 接 classes、nolen 和 conopen。前两卷在 80 到 8192 字节之间没有取样，成功也不一定写满。
请在有控制台的 Windows Server 2025 的 cmd 里跑两种位数，保留原卷和退出码。只查本进程和本线程，作业是题里新建的。

| 原题 | 要问的边界 | 拿到答案先看 |
| --- | --- | --- |
| CL/process_66、67，CL/thread_39 | 每 8 字节问一次，到哪里开始拒绝？能查的几类实际碰了哪些字节？ | H/calls/tuning |
| CL/job_5、9、10、11、14，NL/set_job_15 | 传大结构时多的字节是原样还是清零？初次清零、设置后清零和再清一次的状态相同吗？ | N/job、H/calls/job |
| ConOpen/new/conout_overlapped | 用同步、异步句柄写零字节却不给 OVERLAPPED，各答什么错误和计数？往输入端 WriteConsoleW 是否保留计数？ | N/file、P0649 |

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/infobounds.c -o infobounds-%a.exe && infobounds-%a.exe > infobounds-%a.txt)
~~~
## self-b-035（B237）

据微软 Bitmap::Clone、Image::RotateFlip、RotateFlipType、Bitmap::LockBits。请在一次性 Windows 测试目录用两种位数的 MinGW-w64 各编一次[裁剪和旋转题](../../tools/nt-answers/gdipturn.c)，分别带回系统版本、位数、两份输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipturn.c -lgdiplus -lole32 -luuid -o gdipturn.exe
gdipturn.exe > turn.txt
gdipturn.exe --busy > busy.txt
~~~

- 主卷用 120×144 DPI 建图，旋转、复制、裁剪后是否维持或调换？1、4 位图是否保持像素格式、调色板和重复颜色的索引？裁成 ARGB、用负行距和由调用方提供内存时，out、raw、rgb、pal、changed 各答什么？8 位以上也问旋转。请保留不支持的格式和非零差值。
- busy 在 LockBits 读、写、读写期间要求转 90°，不解引用可能已经失效的指针。旋转答什么，图宽变不变，解锁再试是否成功？底座保住了借出去的扫描线，具体错误码待对。--stream 只在底座检查释放流的回调。

## self-a-032（B139）

[Events/edit](../../tools/nt-answers/events/windows-2025.tsv) 记了普通单行框的异步通知。[edit/events.c](../../tools/nt-answers/edit/events.c) 只听自己当前线程，问当场回调能看到什么。请在隔离的 Windows 桌面上从仓库根用 MinGW-w64 的 cmd.exe 跑，保留 Windows 版本、两份输出及退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/events.c -luser32 -lgdi32 -o edit-events-%a.exe && edit-events-%a.exe > edit-events-%a.txt)
~~~

- 每段是事件号/对象号，后跟文字长度、选区起止和是否有焦点。v5、v6 的单行和多行各报几次值变化？对比 set、same、replace、undo、full、clear 和 unfocused。尤其看第六版换整串是一次还是两次，装满时没放进去的字报不报。
- 800e 是值，8003、800b、8002 是插入符的藏、挪、显。在其中第一次同步通知里销毁编辑框、重选、转移焦点、换字体再藏一层、重新设字，外层还发哪些通知？加号是内层。换字体的行到 reveal 才主动显示，之前是否已经显示？
- fired 表示回调里做了指定动作。最后列窗口是否仍在、焦点和插入符归不归它、文字和选区。请保留提前结束时的最后一行。
## self-b-036（B238）

据微软 Bitmap::LockBits、UnlockBits、ImageLockMode、BitmapData 和 Graphics::DrawImage。请把[局部锁图题](../../tools/nt-answers/gdiplock.c)放进一次性 Windows 测试目录，分别用 64 位、32 位 MinGW-w64 执行，带回系统版本、位数、三份输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdiplock.c -lgdiplus -o gdiplock.exe
gdiplock.exe > lock.txt
gdiplock.exe --draw > draw.txt
gdiplock.exe --reuse > reuse.txt
~~~

- 1、4、8 位索引图，起点或终点在字节中间时，读、写、读写分别给什么 status 和 stride？同格式和转 24 位 RGB、32 位 ARGB 的支持范围怎样？调用方给正负行距的缓冲区时是否不同？请保留所有错误行。
- 主卷从选区行首的高位开始数，写满最后一个字节。outside 是选区外变了多少点，guard 还查行填充、前后两行和调用方给的缓冲区。真机如何处理同字节里的邻点？--draw 按像素绘制同样选区，--reuse 连改十次，每次用 GetPixel 查整图。请比对错点数和首次出现的步骤。

## self-d-093（B200）

已答（2026-12-30，两种位数一样）：只要还映射着，按名字盖写都拒绝，NtCreateFile 答 C0000243，CreateFileW 答 1224，长度不变，状态块不动；
全放掉以后能截到零。答案在 [mapresize/windows-2025.txt](../../tools/nt-answers/mapresize/windows-2025.txt)，底座已照做。

据 [q_section.h](../../tools/nt-answers/q_section.h) 的 file_smaller 和 [q_eof.h](../../tools/nt-answers/q_eof.h) 的 eof_mapped_shrink，
小映射保留原文件，按句柄截短已有映射的文件会失败。原卷没问按另一个硬链接名覆盖，不能照搬改尾的状态码。

在临时目录位于 NTFS 的 Windows Server 2025 上跑 [mapresize.c](../../tools/nt-answers/mapresize.c)，留两份原卷和退出码。
MapSize/前一位 0～3 依次为已释放、仅映射对象、对象和视图都在、仅视图。后一位 0 先建小映射，核对大文件的尾字节，再用 SetEndOfFile 截短。
1～3 用 NtCreateFile 的 FILE_SUPERSEDE、FILE_OVERWRITE、FILE_OVERWRITE_IF，4～5 用 CreateFileW 的 CREATE_ALWAYS、TRUNCATE_EXISTING。
哪些被拒绝，Win32 错误、NT 状态和状态块各是什么？经原句柄看到的长度如何，全部释放后再试能否截到零？55555555 是预填值。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -std=c11 -static -Wall -Wextra -Werror tools/nt-answers/mapresize.c -lntdll -o mapresize-%a.exe && mapresize-%a.exe overwrite > mapresize-%a.txt && echo %a ok)
~~~

## self-a-033（B221）

[edit/around.c](../../tools/nt-answers/edit/around.c) 的 focuscolor 只记第一次上色，转移焦点时下一扇是按钮。
[edit/focuspaint.c](../../tools/nt-answers/edit/focuspaint.c) 按微软 WM_CTLCOLOREDIT、WM_CTLCOLORSTATIC、EN_SETFOCUS、GetGUIThreadInfo 再问。
请在一次性 Windows 桌面、窗口没有被遮住时，从仓库根用 MinGW-w64 的 cmd.exe 跑，带回系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/focuspaint.c -luser32 -lgdi32 -o focuspaint-%a.exe && focuspaint-%a.exe > focuspaint-%a.txt)
~~~

- start、上色（edit 或 static）、kill、set、end 各记焦点和插入符的归属（e 本框、o 另一个编辑框、p 父窗口、- 无）、本框是否还在、选区、右侧是否已画成回调的颜色（-1 取不到）。set 是父窗口接到 EN_SETFOCUS。此前是否已画？中途有 WM_PAINT 吗？
- other 把焦点移到另一单行框，back 又移回来。两框谁留插入符，颜色和通知各来几次？change 同时改字、反选和换字体，destroy 在上色中销毁。请保留提前退出前最后一行。
- 比较普通、只读、隐藏、多行、有边框和空文本的控件。隐藏时只看通知，不按像素判定。
## self-b-037（B239）

据微软 Image::SetPropertyItem、RemovePropertyItem、Clone、SelectActiveFrame 和 WIC 原生元数据查询表。把[照片属性题](../../tools/nt-answers/gdipprops.c)复制到一次性 Windows 测试目录，用 64 位、32 位 MinGW-w64 分别执行，保留系统版本、位数、输出和退出码。不加底座的 --check 和 --nested。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprops.c -lgdiplus -lwindowscodecs -lole32 -luuid -o gdipprops.exe
gdipprops.exe > props.txt
~~~

- 对 WIC 造的 JPEG、TIFF，input 里能查到哪些属性？逐个 set 后、删一半、删完、在原图释放后读副本，各阶段 count、n、bytes、listed、found、size 怎样变化？两页 TIFF 切到第二页再回第一页呢？
- 保留全部 wic 和 reopen 行。同格式保存与互转各保留了哪些字段？特别看方向、作者、版权和两种 Exif 时间。默认末尾的 failed 是同本地预期的差数，不能用来丢掉不一致的行。
- 字符串没有终止零、类型不符、删除不存在的编号分别答什么？从内存新建的位图能否设置和删除作者？请保留失败时的最后一行。
## self-d-094（B200）

据 [q_write.h](../../tools/nt-answers/q_write.h)、[q_section.h](../../tools/nt-answers/q_section.h) 和 [q_lock.h](../../tools/nt-answers/q_lock.h)，
单独追加会写到末尾，建小映射不会截短文件，另一把句柄锁住的字节不能写。三种条件碰在一起时的实际结果还没问过。

在临时目录位于 NTFS 的 Windows Server 2025 上跑 [mapwrite.c](../../tools/nt-answers/mapwrite.c)，保留两份输出和退出码。
MapWrite 的 0～3 依次为当前位置 20、指定偏移 20、指定文件尾、只有追加权。每组 64 回，两条线程经同一文件的两个硬链接写 16 字节和建 9 字节映射。
fixed 数完整写到 36 的，before、after 数完整追加到 21、25 的，bad 数长度不在这几种内或尾部读回不符的。两种追加能看到哪几种长度？有没有失败？
MapLock 的 0、1 分别指定文件尾和只有追加权。在第 9 个字节偏移处锁住一字节，追加报什么错，写入量和长度怎么变？解锁后再试呢？

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -std=c11 -static -Wall -Wextra -Werror tools/nt-answers/mapwrite.c -o mapwrite-%a.exe && mapwrite-%a.exe > mapwrite-%a.txt && echo %a ok)
~~~

## self-a-034（B221）

[edit/around](../../tools/nt-answers/edit/around.c) 的 cut destroy 看不出回调期间何时清空，也分不清旧字拿不到和剪贴板打不开。
[edit/clipgone](../../tools/nt-answers/edit/clipgone.c) 据微软 EmptyClipboard、WM_DESTROYCLIPBOARD、WM_RENDERFORMAT 和 GetOpenClipboardWindow 补问。
只在断开剪贴板共享、剪贴板为空的一次性 Windows 桌面运行，会写入并清除测试文字。仓库根用 MinGW-w64 的 cmd.exe 分别跑，带回系统版本、退出码和输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/clipgone.c -luser32 -o clipgone-%a.exe && clipgone-%a.exe --isolated > clipgone-%a.txt)
~~~

- empty 直接调用，copy、cut、paste 用控件号 23 的单行编辑框。0 不销毁，1 销毁编辑框，2 销毁后用另一窗口重开、放 NEW，3 只销毁旁边的窗口。
- in、gone、again、out 分别在回调入口、销毁后、重开后、原调用返回后。两个字母依次是打开窗口、所有者（e 编辑框、p 父窗口、o 另一窗口、- 无），后面是格式数和序号增量。旧字在哪一步消失？重开的板是否仍开着，最后读回什么？
- 请保留 ret 的返回值和错误码、400 和 300 通知的控件号、提前退出前最后一行。成功时错误码只作记录。单行粘贴时重选和撤销另见 [latepaste](#gap-ab221)。

## self-b-038（B154）

据微软 IWICBitmapFrameEncode::WritePixels、Commit 和 BITMAPV5HEADER。在一次性 Windows 目录用两种位数的 MinGW-w64 分别编[行题](../../tools/nt-answers/wicbmp.c)和[写流题](../../tools/nt-answers/wmpfail.c)。记系统版本、位数、标准输出和退出码。不给 --check，底座的超宽题不在真机上跑。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wicbmp.c -lole32 -loleaut32 -lwindowscodecs -luuid -o rows.exe
gcc -std=c11 -O1 -Wall -Werror -static wmpfail.c -lole32 -loleaut32 -lwindowscodecs -luuid -o stream.exe
rows.exe > rows.txt
stream.exe --bmp --trace > stream.txt
stream.exe --bmp --trace --reenter > nested.txt
~~~

- short、overlap、extra、empty 各答什么？前两行已写时，异常返回后还能补写剩下三行吗？核对紧排行、末行不含填充、WriteSource 裁剪是否有 mismatch。V5 的 profile、size、reserved 只记是否为非零。
- 流写满、短写或不能定位时，两层提交分别答什么？同一线程写入回调中再次提交同一帧和编码器时，有无重复写或提前成功？重入单独跑，若停住请记录最后一行。判分按本地约定，真机请保留全部差异。
## gap-c（B241）

接 [gap-c 的真机对照](gap-c.md)。在有 MinGW-w64 的 Windows 空目录，把下面五份源文件放在一起。
普通权限，用 cmd 编两种位数并运行，记录系统版本、位数、退出码和每份标准输出。机器分支拒绝写入时保留错误码，无需提权。

~~~bat
for %a in (x86_64 i686) do for %q in (pipestat pipenow wowsteps gapacl toktail) do %a-w64-mingw32-gcc -std=c11 -Os -Wall -Wextra -Werror -static %q.c -o %q-%a.exe -ladvapi32 -lntdll
for %a in (x86_64 i686) do for %q in (pipestat pipenow wowsteps gapacl toktail) do %q-%a.exe > %q-%a.tsv
~~~

- [pipestat.c](../../tools/nt-answers/pipestat.c) 续 piperoot。根目录、NUL、监听和连接后的两端、匿名管道的 4、5、6、18 类各填什么？内部号是否相同？第 18 类给 99、100 字节时写到哪里？另用自己的程序和临时文件区分 PI/disk、PM/disk 的第 23、24 类失败时是否改 IO_STATUS_BLOCK。临时文件只用 CREATE_NEW，关掉后删除。
- [pipenow.c](../../tools/nt-answers/pipenow.c) 续 pipewait 的 nowait_*。配额为零、两笔合计刚好装满或差一字节、已有一笔读在等且余下部分差一字节时，字节和消息管道各写入多少？读到多少、留下多少？和 [pipequota.c](../../tools/nt-answers/pipequota.c) 的第 24 类对照。
- [wowsteps.c](../../tools/nt-answers/wowsteps.c) 续 wowmark 的 tags_made_machine_node_classes。把路径拆成相对和全名，中间键已有或缺失，末段叫 Classes 或 Item，哪一步多 0x200？创建、再打开、复制三次的第 7 类是否相同？只在用户和机器的 Software\\Classes 下新建带进程号的临时树，检查两行 clean，已有同名树不碰。
- [gapacl.c](../../tools/nt-answers/gapacl.c) 续 secdirs、secdup。普通账号下进程和线程的默认 DACL 是哪几条？五个目录的属主和组是哪类身份？只读，输出身份类别、标志和掩码，不输出账号或 SID。另记 TokenElevationType，便于区分 CI 和本机的令牌。
- [toktail.c](../../tools/nt-answers/toktail.c) 续 toksec 的 removed_before。返回缓冲区分别给 4、16、28、40 字节，移除、禁用、重复或带未知号时，条数后面哪些字节会清掉？每次只改本进程令牌的新副本，用完即关。
## self-a-035（B221）

[breakclass](../../tools/nt-answers/edit/breakclass.c) 只问了第五版的多行编辑框，登记自己的类后没有再换过程。
[bufferclass](../../tools/nt-answers/edit/bufferclass.c) 据微软 EM_SETWORDBREAKPROC、EM_GETHANDLE、EM_SETHANDLE 和 CallWindowProc 补问。
在一次性 Windows 桌面仓库根用 MinGW-w64 的 cmd.exe 跑。若另有中文或日文系统，在原有代码页下各跑一遍，保留 ACP 行。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -O1 -static tools\nt-answers\edit\breakclass.c -lgdi32 -o breakclass-%a.exe && breakclass-%a.exe matched > matched-%a.txt)
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\edit\bufferclass.c -luser32 -o bufferclass-%a.exe && bufferclass-%a.exe > bufferclass-%a.txt)
~~~

- v5、v6 后两个字母依次是登记和建立版本。0 不换，1 用登记的另一版装子类并按该版转交，末字母是发送消息的版本。
- unicode 是 IsWindowUnicode，word 是首次问分隔符时的位置、长度和前四字节，get 是文字句柄的前十字节。换过程后 word 和 get 是否仍按建窗版本？第六版是否总交宽字？
- set 是换入同一块 `hi x` 宽串后的长度，edit 是把首字换成 AB 后的长度和 UTF-16。两种消息版本是否都保留余下的字符？另请用两种位数跑原题的 matched 参数核对十行。

## self-b-039（B238）

据微软 Bitmap::ConvertFormat、DitherType、Pixel Format Constants 和 BitmapData，问[格式转换题](../../tools/nt-answers/gdipformat.c)。
在一次性 Windows 目录用 64 位和 32 位 MinGW-w64 分别运行，带回系统版本、位数、两份输出和退出码。不要加底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipformat.c -lgdiplus -lole32 -o gdipformat.exe
gdipformat.exe > format.txt
gdipformat.exe --edges > edges.txt
~~~

- 哪些来源和目标接受 None、Solid？同格式、负行距、外部 Scan0 转后再改一个点，原缓冲区、调色板、DPI 和 flags 如何变？锁着图转换、解锁、重试各答什么？
- sweep 按能否整除分组。两种 555 补位和 PARGB 转 RGB、ARGB 在 LockBits 与 ConvertFormat 中是否一致？非整除时 diff_floor 有多少？
- edges 用透明黑和不透明白，透明阈值 50%，给 127、128 两个近白点。不同抖动下，1、4、8 位和 ARGB1555 接受哪些组合，色表和五点各答什么？
## self-a-036（B221）

[breakproc](../../tools/nt-answers/edit/breakproc.c) 的 hebrew_* 用隐藏多行框，问了字符位置和第一行每隔六点的命中。
据微软 EM_POSFROMCHAR、EM_CHARFROMPOS、GetCaretPos、GetUpdateRgn，[bidiedge](../../tools/nt-answers/edit/bidiedge.c) 换可见框再问。
在一次性 Windows 桌面仓库根，用 MinGW-w64 的 cmd.exe 跑，保留两种位数各 48 行。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\edit\bidiedge.c -lgdi32 -o bidiedge-%a.exe && bidiedge-%a.exe > bidiedge-%a.txt)
~~~

- 第五、第六版各问拉丁、混排、纯希伯来文、带元音点、阿拉伯文和空行。尾号 0、1 为宽 48、72 的多行框，2 从第 5 点开始，3 为单行。
- lines 是每行第一个字的索引和横坐标。caret 是选在开头的插入符。hit 是排版区左边界前、当中、后一像素的 EM_CHARFROMPOS 原值，带组合符时会停在字中间吗？
- home 是从索引 2 按 Home 后的 EM_GETSEL。换第一个 UTF-16 单元后，左边界和右移 12 点在重画区里吗（dirty）？首字新位置（new）和原来差多少？

## self-b-040（B238）

据微软 Bitmap::ApplyEffect、Graphics::DrawImage、ColorLUTParams、ColorMatrixEffect 和 Pixel Format Constants，
问[位图调色题](../../tools/nt-answers/gdipeffect.c)。请在一次性 Windows 目录用两种位数的 MinGW-w64 各跑一次，带回系统版本、位数、退出码和两份输出。--check 只供底座自测。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipeffect.c -lgdiplus -lole32 -o gdipeffect.exe
gdipeffect.exe > effect.txt
gdipeffect.exe --edges > edges.txt
~~~

- bitmap 的第一个数字 0 是查表，1 是矩阵。第三个数字 0 改原图，1 另出新图。负行距、越界选区、锁图后重试各答什么？新图的宽高和 used（来源坐标）是否对应？不接收 used 会影响结果吗？
- draw 和先调色再绘制相比差几处？preserve 把预乘色红通道清零，蓝和绿会不会受影响？indexed 用 1、4、8 位来源生成新图，是否接受？
- edges 的 copy 后是状态、格式、左上角色，apply 后是状态和头四字节。空框、反向框、越界、低位深各怎么处理？parameters 的第二个数字 0 是没给参数，1 是指定查表或带 0.5、0.3、0.75 的矩阵。小数怎么舍入？

## self-c-025（B141）

据微软 MoveFileExW、CreateHardLinkW 和 [Swap 原卷](../../tools/nt-answers/swap/windows-2025.tsv)，补问[整路径覆盖](../../tools/nt-answers/two-files/cover-parent.c)。
原卷按目录句柄改名。两条整路径写同一个父目录，另一个线程同时搬走该目录、搬入另一目录，是否会跨目录取稿？两份 doc 是硬链接时有区别吗？
每组最多 500 回或 12 秒。swapped 是两次目录改名都成功的次数，A、B 是在各自目录内盖成的次数，failed 是失败且两份都未动，其他组合看 other 和 detail。
请把这份 C 文件复制到一次性 NTFS 短路径空目录，两种位数各跑一遍，带回系统版本、输出和退出码。只问这一组合，不据本机次数设底。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static cover-parent.c -o cover-%a.exe
cover-x86_64.exe
echo %errorlevel%
cover-i686.exe
echo %errorlevel%
~~~
## self-b-041（B154）

据微软 IWICBitmapFrameEncode::WriteSource、WritePixels 和两层 Commit，问[按矩形取图保存](../../tools/nt-answers/wicsource.c)的次序。
在一次性 Windows 目录用 64 位和 32 位 MinGW-w64 各跑一次，保留系统版本、位数、完整输出和退出码。不给底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wicsource.c -lole32 -loleaut32 -lwindowscodecs -luuid -o wicsource.exe
wicsource.exe > source.txt
~~~

- mode 0 整图、1 选区、2 分两次送图，calls、peak、equal 各是多少？色表、跨字节的 1、4 位图和 RGB 转 BGR 有没有不同？
- mode 3 来源只接受至多 1 MiB 或一个超宽行，4 第二次取图报 STG_E_READFAULT，5 先写七行再多给一行。各容器取几次、在哪一步报什么错？能否补送剩下的行？
- gif pages 写完第一帧，第二帧分两次送。第二次取图失败，先后提交帧和文件各答什么？原帧补齐后再提交呢？ok、bad 是与底座策略的差数，不是 Windows 判分标准。
## self-a-037（B221）

微软 EM_SCROLLCARET 要把插入符滚进视野，EM_POSFROMCHAR 给标准编辑框的两个坐标各留 16 位。
[farcaret](../../tools/nt-answers/edit/farcaret.c) 接 [scrollmargin](../../tools/nt-answers/edit/scrollmargin.c)，
问第五、第六版控件内部怎样处理远处的字。用一次性 Windows 桌面，在仓库根用 MinGW-w64 的 cmd.exe 跑，保存两种位数的原始结果。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\edit\farcaret.c -lgdi32 -o farcaret-%a.exe && farcaret-%a.exe > farcaret-%a.txt && farcaret-%a.exe steps > steps-%a.txt)
~~~

- 无参数各 158 行。每行一万个等宽字。sel 后还没要求滚动，show 后点插入符能命中原索引吗？left 是第一个字的打包横坐标按有符号短整数读。mark、reverse 各选两字，ink、mark 分别看内存位图上有没有色差、插入符旁有没有选区底色。
- 没滚到选区时按上下键和翻页键，换行后在哪一列？再放 4100 行短字，below、visible 问竖向相隔 65536 像素时插入符在哪，end、above 问选到视野上方后按 End、Home 落在哪行。
- steps 各 444 行。多行框宽 48～84，零边距，带和不带客户区凹边，三种字号。unit 为相邻两字的距离，rect 为排版区左右边。每次跳转后记首字和插入符横坐标。相同排版宽度、不同边框时，往左和往右各在哪一步多滚一格？

## self-b-042（B154）

据微软 ISequentialStream::Write、IWICBitmapFrameEncode::WritePixels 和两层 Commit，问 [PNG 写到一半再试](../../tools/nt-answers/wmpfail.c)。
在一次性 Windows 目录用两种位数的 MinGW-w64 各跑一次。用 cmd 直接执行下列命令，记录系统版本、位数、完整输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Werror -static wmpfail.c -lole32 -loleaut32 -lwindowscodecs -lshlwapi -luuid -o wmpfail.exe
wmpfail.exe --png --trace
wmpfail.exe --png --retry --trace
wmpfail.exe --png --adam7 --retry --trace
wmpfail.exe --png --indexed --retry --trace
wmpfail.exe --png --indexed --adam7 --retry --trace
~~~

- mode 1 写满、2 少收一个字节，哪一步第一次报错？part 1、2 是两批行，3 是帧提交。第一次失败、重试、最终帧和文件各答什么，是否继续写？成功文件的字节和块检查怎样？
- 正常组先少报一个输入字节再改正。第一批和第二批都能接着写吗？限长子流少一字节时，错误在哪一步返回？
- 另给上述四个 --retry 命令加 --reenter，写流回调里能否提前提交？若重入不返回，记录是哪组。退出码按底座检查条件给出，真机保留原始输出。

## self-d-098（B141）

据微软 MoveFileExW、Server 2025 的 rename_exists 和 [Swap](../../tools/nt-answers/swap/windows-2025.tsv)，
给[换目录题](../../tools/nt-answers/two-files/cover-parent.c)加 `--new`。原目录的 doc 空着，不给覆盖标志。
同时另一线程搬走整个目录、换入另一目录。occupied=0 时两边都能改名，是否出现跨目录搬稿？occupied=1 时换来的 doc 已有内容，是否始终保留？
A、B 记各自目录里改名成功的次数，failed 是失败且两边保持原状。其他组合看 other 和 detail。swapped 是两次目录改名都成功的次数。
每组最多 500 回或 12 秒。请复制到一次性 NTFS 短路径空目录，在 cmd 跑两种位数，带回系统版本、输出和退出码。无参数仍是 self-c-025 的覆盖题。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static cover-parent.c -o new-%a.exe
new-x86_64.exe --new
echo %errorlevel%
new-i686.exe --new

## self-c-026（B208）

据微软 RmRegisterResources、RmGetList 和 RM_UNIQUE_PROCESS，[rmfiles.c](../../tools/nt-answers/rmfiles.c) 只列举，不要求关程序。
请在一次性 NTFS 短路径空目录用普通账号分别跑，带回系统版本、完整输出和退出码。
重点看本进程独占与子进程独占、硬链接、只剩复制句柄、重复登记、起时差一格、登记文件夹、会话结束后的返回码。
短表的 count 和 reason、程序类型、状态和可重启位也要比。child 输出 pid 和 start 各为 1 表示对上创建时取得的身份。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static rmfiles.c -lrstrtmgr -o rmfiles-%a.exe
rmfiles-x86_64.exe pair
echo %errorlevel%
rmfiles-i686.exe pair
echo %errorlevel%
~~~
## self-a-038（B221）

真机 [sequence](../../tools/nt-answers/edit/sequence.windows-2025.txt) 的 sc4 r10、s4 r12 在末尾 LF 后继续输入仍有两行，
[ends](../../tools/nt-answers/edit/ends.windows-2025.txt) 的 s1 一次设入带 LF 的整串只有一行。
[reflow](../../tools/nt-answers/edit/reflow.c) 追问各行内容、撤销和重排。请在一次性 Windows 桌面的仓库根用 MinGW-w64 的 cmd.exe 留卷。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\edit\reflow.c -lgdi32 -o reflow-%a.exe && reflow-%a.exe > reflow-%a.txt)
~~~

- End 的四个数依次为控件版本、自动横滚、前缀编号、是否先插 LF 再打 xy。前缀依次为空、abc、abc 加 CRLF、abc 加 CRCRLF、aa bb cccc。方括号里是反查行号、行首索引和行内容，R、N 分别代 CR、LF。撤销、再撤销和重设全文各有几行？换行符算在哪一行？
- Word 依次为版本、有无随前文变化的断词、宽度、有没有下一段。每次记录位置、动作和返回值。插字后会问到下一段吗？和全部重设的行首是否相同？换插字位置另见 [wordrange](../../tools/nt-answers/edit/wordrange.c)。
- Reset 在插字后第一次问分隔符时把全文改成 ok。还会收到哪些调用（later 的位置、长度、动作）？最终选区和行表是什么？
## self-b-043（B238）

据微软 Pixel Format Constants 和 WIC 的 wic2 答卷，RGB 分量有确定的先后次序。GDI+ 打开和另存时的实际格式另问真机。
把 [gdipwide.c](../../tools/nt-answers/gdipwide.c) 放进一次性 Windows 目录，在两种位数的 MinGW-w64 下分别用 cmd 跑，记版本、位数、完整输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipwide.c -lgdiplus -lwindowscodecs -lole32 -luuid -o gdipwide.exe
gdipwide.exe
gdipwide.exe --check
~~~

- 48 位 PNG、TIFF 读回的 gdip 和 pixel 各是什么？复制后改末点、换容器另存，和直接给正负行距的内存图，type、first 各是什么？type 0～3 依次是 WIC 的 48 位 RGB、64 位 RGBA、24 位 BGR、32 位 BGRA，4 是其他。能否保留低字节？
- 64 位 RGBA 的 PNG 和 TIFF 是否同样处理透明度？四页交替时，切回原页后格式和颜色有没有变？浮点灰度和 CMYK 的 WIC、GDI+ 有何色差？记默认颜色配置的公开名称即可。
- 限长输出和原图已锁时 short、locked 各答什么？能否另存到新流？--check 按底座现有精度和保护条件判，真机即使非零也请保留输出。

## self-c-027（B137⑨）

据微软 Environment Table、WriteEnvironmentStrings、RemoveEnvironmentStrings 和 Rollback Installation，
[msienv.c](../../tools/nt-answers/msienv.c) 复用 [keep.c](../../tools/milestones/install/keep.c) 生成每机器 x64 包。
请在一次性 Windows 测试机的管理员命令提示符从仓库根运行，每组从干净快照开始。勿在日常使用的环境中安装。
题只用 KeainieEnvTest_ 开头的变量，拒绝已占用的题目录、产品号和变量名。还会写 M10 留底包的键和文件。
请带回两种位数的系统版本、退出值和原始输出。若取消时机未到，请保留现场，用新快照继续。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools\nt-answers\msienv.c -lmsi -ladvapi32 -o msienv-%a.exe
msienv-x86_64.exe --isolated cycle
echo %errorlevel%
~~~

把末两行的 x86_64 换成 i686，各自再把 cycle 换成 abort（装时取消）、cancel（卸时取消）。
重点看 + 遇到已有值、! 在缺值、匹配、不匹配、空列时各怎样，=* 在卸载时会不会留下。
普通值里有分号、用户后来把普通值写成列表时，卸载按整串还是按一段？
首段原来没有列表时带不带分号，末段移除后余下什么，REG_EXPAND_SZ 类型、原文和两次取消能否还原？

## self-a-039（B221）

真机 [around](../../tools/nt-answers/edit/around.windows-2025.txt) 的 line paste sel 从 6～9 改选 1～3，
结果是 `helLATElo  world`，光标在 7。两次改字隔开时，[nested](../../tools/nt-answers/edit/nested.windows-2025.txt)
的 multi paste 1 sel14 只撤回插入。单行延迟粘贴也这样吗？

在断开剪贴板共享、剪贴板为空的一次性 Windows 桌面，仓库根用 MinGW-w64 的 cmd.exe 跑。
题目会清空剪贴板。原 [latepaste](#gap-ab221) 六行仍可单跑，新增的 [扩展题](../../tools/nt-answers/edit/latepaste.c) 含两版控件。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\edit\latepaste.c -luser32 -o late-%a.exe && late-%a.exe --isolated --more > late-%a.txt)
~~~

- Late 第一位 0 单行、1 多行。末位 0 不动、1 改选、2 只挪插入点、3 反选、4 重叠、5 移到末尾、6 和 7 换等长或更短的全文后重选、8 和 9 限长 12 或 14 再重选。
- render 时原选区还在吗？return 后落点按哪端算？400、300、501 分别为更新、改变、超限，斜线后是此时打开剪贴板的是不是编辑框。请保留每行的通知次序。
- after、undo、redo 各是什么字、选区、修改和可撤销标记？尤其看 1 撤销会不会恢复 big、5 到底插在哪里、8 放不下时能否撤回。rendered 应为 1。
## self-b-044（B234）

据 GIF89a 第 18、20、23 节，逻辑屏幕与帧矩形各有尺寸，处置只作用于当前矩形。GDI+ 如何把透明背景和选帧状态交给调用者，另问真机。
把 [gdipgif.c](../../tools/nt-answers/gdipgif.c) 放进一次性 Windows 目录，在两种位数的 MinGW-w64 下各用 cmd 跑，记版本、位数、完整输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipgif.c -lgdiplus -lole32 -o gdipgif.exe
gdipgif.exe
gdipgif.exe --check
~~~

- 每行颜色按行从左到右，ARGB 十六进制。首帧只有 3×2、位置 (2,1)，图像宽高是多少？局部色表与全局表不同时，首帧外和恢复背景后是什么颜色？首帧有透明索引时呢？倒放、跳帧、连续两次选同帧是否一样？
- past 选第六帧、locked 借着首帧的行切到第二帧各答什么，原图还在吗？held 第二项只在换帧被拒后读取。五种 ConvertFormat 之后再切帧，fmt 和像素是什么？没有此入口时题答 -1。
- 位置 40000 的横、竖两张，各报多大？每行只取原点、右下角、第二帧左上角。--check 按底座保护条件和背景策略计数，真机即使非零也请留原答。
## self-d-100（B141⑦）

[deleting 第 10～13 行](../../tools/nt-answers/deleting.windows-2025.txt)在同一进程里拿着映射删自己的副本。
[第 51 题](#映像删除)的 --peer 运行副本本身。另用 [held-image.c](../../tools/nt-answers/two-files/held-image.c)
把映射和删除分在两个程序里，副本本身不运行。依据微软 CreateFileMappingW、MapViewOfFile、DeleteFileW。
在一次性 Windows 的本地 NTFS 盘上，把题放到空目录，用两种位数的 MinGW-w64 分别在 cmd 跑，留原输出、系统版本、位数和退出码。

~~~bat
gcc -std=c11 -Wall -Wextra -Werror -O1 -static -municode held-image.c -o held-image.exe
held-image.exe
echo %errorlevel%
held-image.exe --pair
echo %errorlevel%
~~~

section 只留可执行映像的映射句柄，both 另有视图，view 只留视图，data 用普通只读映射和视图。都已经关闭文件句柄。
del、held 是映射还在时删、查名的错误号，after、retry 是释放后再查、再删的错误号。两轮各四行和 END。
--pair 每行须 ready=1 live=1 done=1。两轮在哪些情形下不同？原名没了和释放后能再删分开记。
## self-c-028（B141）

依据微软 CopyFileW、MoveFileWithProgressW 和 CopyProgressRoutine。[move-copy.c](../../tools/nt-answers/two-files/move-copy.c)
先在临时目录复制到自己和硬链接，再覆盖别的文件。另给两个目录时，跨盘移动普通稿、只读稿，最后在第一次块完成回调里把原稿另存并新建同名稿。
请在一次性 Windows 测试机上把临时目录设在 NTFS，另备两个不同卷的可写测试目录，下面用 C:\trial 和 D:\trial。两次都从仓库根运行。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static -municode tools\nt-answers\two-files\move-copy.c -o move-copy-%a.exe
for %a in (x86_64 i686) do move-copy-%a.exe --local
for %a in (x86_64 i686) do move-copy-%a.exe C:\trial D:\trial
~~~

请带回 Windows 版本、两个卷的格式、两种位数完整输出。复制到自己和硬链接的错误相同吗？回调里能改名吗？
若能，原名、备份名、目标各是哪份？callback=0 表示没问到换稿。题只动自己新建的目录，出错提前退出可能留下 move-copy-*。

## self-b-045（B154）

据 TIFF 6.0 的 PlanarConfiguration、RowsPerStrip 和 TileLength，按平面存的图，末条只存余下的行，边块要补齐。
底座可按规范核对颜色，真机 WIC 接受哪些位深、给哪种像素格式、何时报错还要另量。
把 [wicplanes.c](../../tools/nt-answers/wicplanes.c) 放进一次性 Windows 目录，用两种位数的 MinGW-w64 各跑一遍，记系统版本、位数、输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wicplanes.c -lgdiplus -lwindowscodecs -lole32 -luuid -o wicplanes.exe
wicplanes.exe
wicplanes.exe --check
wicplanes.exe --large
~~~

- 默认宽 17、高 19。planes=1 是分平面，0 是交错，rows=0 是 16×16 分块。1、4 位分量、预乘透明度、灰度加透明度和浮点图各答哪种 fmt？fmt 记 GUID 的首段和末字节。与底座格式不同时不按原行宽读像素。
- 普通图的六个返回值依次为首行、末行、首行、整图、内部跨界矩形、右下点。cut 的最后一个平面缺一字节，首行、末行、首行各答什么？GDI+ 的 plus 能读全图吗？
- --check 按底座格式和失败保护计分。--large 交替取两条的末行，记 hr、reads 和 bad。即使非零退出也请保留原答。

## self-a-040（B221）

真 Windows 2025 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 的 multi paste 1、2 copy
在删除 big 的通知里改选 0～2 并复制，结果为 `hehello  world`。3、4 copy 已插入 PST，仍是 `hello PST world`。
[补题](../../tools/nt-answers/edit/pasteagain.c) 问新字更长、复制后再操作和限长时怎样选字、撤销、重做。

只在断开剪贴板共享、剪贴板为空的一次性 Windows 桌面运行。题目会改写并清空剪贴板。
在仓库根用带 MinGW-w64 的 cmd.exe 跑，保留每份 64 行及退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools\nt-answers\edit\pasteagain.c -luser32 -o again-%a.exe && again-%a.exe --isolated > again-%a.txt)
~~~

- Again 后是控件版本、在第几次通知里动作、动作号。0 复制 he，1 反选，2 复制 hello，3 复制后把光标移到 7，4 先复制 he 再复制 world，5 空选区，6 复制后限长 14，7 复制后改全文。
- 400、300、501 分别是更新、改变、超限，斜线后及 copy 后是编辑框是否仍开着剪贴板。第一次复制关掉了吗？再复制时改用哪一份？插入位置按哪一端算？
- 后三组为粘贴、撤销和重做各自的正文、选区及能否再撤销。末尾 clip 是读回的剪贴板文字。限长时是先裁后换，还是先换后裁？
## self-c-029（B209）

微软 CopyFileExW、CopyProgressRoutine 说明取消、停止和静默的含义。[copy-progress.c](../../tools/nt-answers/two-files/copy-progress.c)
另问取消标志预置、在回调中改标志、空文件和最后一块返回停止。请在一次性 Windows 的 NTFS 空目录放这份 C 题，
用 MinGW-w64 的命令提示符跑两遍，不加 KEAINIE_TEST。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static copy-progress.c -o progress-%a.exe
for %a in (x86_64 i686) do progress-%a.exe
~~~

请带回系统版本和两边各 15 行。from、to 是核过内容的长度，-1 表示没了，-2 表示打不开或内容不符。
pre-existing 的三字节旧稿在吗？flag 和 quiet-flag 留不留目标？empty 收到哪种回调？stop-last 是否成功？
starts、chunks 各数流开始和块写完的次数，last 是最后进度，bad 是参数或顺序异常次数，inner 是回调内再复制是否成功。

再按[上一题的双卷命令](#self-c-028b141)重编 move-copy.c。新增 cancel、stop 两行，在跨盘移动第一块写完时取消或停止。
请一并带回是否成功、错误号、源文件是否完整、最后进度和目标长度。若整件一块写完，换一份更大的测试数据再问。
## self-b-046（B154）

据微软 IWICBitmapFlipRotator、WICBitmapTransformOptions 和 IWICBitmapSource::CopyPixels，单项翻转或旋转可逐点核对。
还要问真 Windows 的组合顺序、低位深格式和错误码。在临时 Windows 目录用两种位数的 MinGW-w64 分别编译 [wicturn.c](../../tools/nt-answers/wicturn.c)，记系统版本、位数、退出码和原始输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wicturn.c -lwindowscodecs -lole32 -luuid -o wicturn.exe
wicturn.exe > turn.txt
~~~

- 9×5 图，bits=1、2、4 是索引，8 是灰度。op 用十六进制，低两位为顺时针转几个直角，08 左右翻，10 上下翻。09、11 先转还是先翻？整图和从 (1,1) 开始的内框，低位图能原格式取吗？每行最后一个字节的空位是什么？data 去掉了行距的填充。
- invalid=0～3 分别少给一个字节、行距少一字节、起点为负、超出右边一列。实际留足空间，touched 记有无改写。各答什么 hr？若报错前已经写了部分，哪些操作会这样？
- --check 另有底座的批次、失败和重入测试，分批上限不作真机标准。默认不跑重入。

<a id="self-d-101b141"></a>

## self-d-101（B141⑩）

[keep 第十七段](../../tools/milestones/install/keep.windows-2025.txt)答过普通和只读文件跨盘移动。
[move-copy-locks.c](../../tools/nt-answers/two-files/move-copy-locks.c)据微软 ReadFile、LockFile、MoveFileExW 和 LPPROGRESS_ROUTINE，
补问字节锁、只读硬链接和复制进度中换源。一次性 Windows 上用两个已有的本地 NTFS 卷，两个测试目录都要新建成功。
在 `tools\nt-answers\two-files` 下分别用两种位数的 MinGW-w64 在 cmd 运行，第二轮换空目录。记录系统、位数、完整输出和退出码。不要带 --fixture。

~~~bat
gcc -std=c11 -O1 -static -municode -Wall -Wextra -Werror move-copy-locks.c -o move-copy-locks.exe
mkdir C:\mc-from && mkdir D:\mc-to && move-copy-locks.exe C:\mc-from D:\mc-to
echo %errorlevel%
~~~

- first、late、two、locked、partial、write 的错误号和两头内容如何？没有文件为 -，空文件 empty，只写了旧稿的前缀为 part。
- link 留下的另一个名字 alias 是否仍为 old.ro？移动后新卷上是否只读？
- progress 在进度回调里先将源改名为 saved，再放上只读新稿。callback 的 tried=1 且 away=back=0 才算换成了。原名和 saved 各剩哪一份？
  能否在读之前换稿、能否在写入中换目标目录仍要另测，不能由回调推断。核对 [0789](../../base/wine-patches/0789-kernelbase-copy-move.patch)。
## self-b-047（B154）

据微软 IWICBitmapScaler 和 WICBitmapInterpolationMode，最近邻只选一个像素。请在临时 Windows 目录用两种位数的 MinGW-w64 分别编译 [wicscale.c](../../tools/nt-answers/wicscale.c)，记版本、位数、退出码及原始输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wicscale.c -lwindowscodecs -lole32 -luuid -o wicscale.exe
wicscale.exe > scale.txt
~~~

- 8 位灰度图由 sample(x,y,0) 给出。mode=0～4 依次问最近邻、线性、三次、Fant 和高质量三次。各能初始化吗？仍答 8 位灰度吗？最近邻是从边界还是中心算位置？两点正中取哪边？缩成一点选谁？
- 每个结果先列 HRESULT 再列字节。0 取整图，1 从 (1,1) 取到右下角（单点图跳过），2 末行少给一字节。行距为目标全宽加三，预填 cd。局部和整图同一位置的点是否一致？少给一字节答什么，是否改了缓冲？
- 只跑默认问卷。`--check` 和 `--large` 核对底座原取整、分批上限和重入保护，不能替代真机答案。

## self-a-041（B221）

真机 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 的 multi sendlimit 4 destroy 在改变通知里销毁后还报超限，
原题没记控件号。[around 的 32 位卷](../../tools/nt-answers/edit/around.windows-2025-32.txt) 的 multi full 里，第五版后续通知带原号，第六版为零。
[补题](../../tools/nt-answers/edit/insertid.c) 问限长截短和回车放不下是否一样，同号重建是否影响剩余通知。

在一次性 Windows 桌面用带 MinGW-w64 的 cmd.exe 从仓库根跑。原题有些格子会崩，按号分进程，保留每格输出和退出码。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools\nt-answers\edit\insertid.c -luser32 -lgdi32 -o insert-%a.exe
for %a in (x86_64 i686) do @for /L %i in (0,1,47) do @cmd /v:on /c "insert-%a.exe %i & echo exit=!errorlevel!" > insert-%a-%i.txt
~~~

- op 0 正常插入，1、2 限长只收两个字，分别允许、不允许撤销，3 在两行里插回车。at 指第几次通知时销毁，new1 表示马上建同号框。
- 通知记十六进制代号、十进制控件号、原框 A 或新框 B、句柄是否有效。del 和 new 后记操作成败，alive 是原框是否还在，fresh 是新框是否仍为原文。

## self-c-030（B209）

微软 [CopyFile2](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfile2) 和
[COPYFILE2_MESSAGE_ACTION](https://learn.microsoft.com/windows/win32/api/winbase/ne-winbase-copyfile2_message_action)
说明回调动作。请在一次性 Windows 的 NTFS 空目录放 [copy2.c](../../tools/nt-answers/two-files/copy2.c)，
用 MinGW-w64 的 cmd 编两种位数，不加 KEAINIE_TEST。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static copy2.c -o copy2-%a.exe
for %a in (x86_64 i686) do copy2-%a.exe
~~~

请带回系统版本和各 18 行。from、to、saved 是与源前缀一致的字节数，-1 不存在，-2 读不到，-3 内容不符。
stream 和 chunks 分别记开始、结束次数，last 是完成块的字节数之和，errors 记次数、阶段和 HRESULT。
bad 是不符合单流顺序复制的次数，不能据此判断真机出错。inner 看嵌套取消或换名是否成功。

- before 已置取消时是否保留三字节目标，flag 和 quiet-flag 留不留半件？empty、exact 各收到几次消息？
- stop-begin、stop-end、pause-end 各留什么，是否有流结束？pause-complete 的 HRESULT 是什么？若只有一块，把数组扩大后再问。
- exists 和 missing 会不会回调，错误的阶段是什么？swap 能否在回调里换掉目标，取消时删哪个名字？
## self-b-048（B154）

据微软 IWICBitmapClipper 和 IWICImagingFactory::CreateBitmapFromSourceRect，前者的局部矩形用有符号数，后者四个输入都是 UINT。
请在临时 Windows 目录用两种位数的 MinGW-w64 分别编译 [wiccrop.c](../../tools/nt-answers/wiccrop.c)，记系统版本、位数、退出码和原始输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wiccrop.c -lwindowscodecs -lole32 -luuid -o wiccrop.exe
wiccrop.exe > crop.txt
wiccrop.exe --files
~~~

- 17×11 灰度图先取 (3,2) 起的 11×8，再取 (3,2) 起的 7×5。对这张小图，第三次裁剪初始化、直接取点、工厂复制的 HRESULT 分别是什么？
  负起点、空框和越过右下角时读到了什么？first 是预填 55 的首字节。create 那列的 -1 传入的是 UINT_MAX，超出原图的宽高会截短吗？
- fixed=0、1、2 是 BGRA 转 16 位定点灰度、48 位定点 RGB 和 BGR。direct 给足末行行距，create 由工厂自己分配。宽 1、2 是局部，宽 17 是整图，是否都能复制？
- --files 用内存流编解码，释放来源后核对四份副本。--check 的分批上限、重入时谁先交付和 --edges 的空指针保护是底座自测，真机不用跑。

## self-c-031（B141⑩）

微软 [CopyFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-copyfileexw)
和 [CreateHardLinkW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-createhardlinkw)
说明隐藏、只读和同一文件的多条名字。请在一次性 Windows 的 NTFS 空目录放
[copy-target.c](../../tools/nt-answers/two-files/copy-target.c)，用 MinGW-w64 的 cmd 运行。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static copy-target.c -o copy-target-%a.exe
copy-target-x86_64.exe
echo %errorlevel%
copy-target-i686.exe
echo %errorlevel%
~~~

带回版本、退出码和各 22 行。前 11 行问 CopyFileExW，后 11 行见[下面的 CopyFileW 题](#self-d-103b141)。前一组的 new、old、empty 分别代表三字节源稿、九字节旧稿和空文件，- 表示缺名。
attr 只列只读 1、隐藏 2、系统 4 三个位之和。alias、hidden-alias 的目标就是源的第二个名字，分别答什么错？
system 能否覆盖，hidden-src 是否把隐藏位带给已有目标？other-name 覆盖后，目标的另一个名字读到哪一稿？
## self-a-042（B221）

真机 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 的 line delscroll 只问了先横滚、再把选区收在第 3 格的情况。
第五版在 EN_UPDATE 或 EN_CHANGE 里重选后还会删一次，第六版保留。多行框在更新时撤销删字，第六版先恢复文字再报横滚。
[补题](../../tools/nt-answers/edit/deleteagain.c) 问不滚、已有选区、第二次重选、切换只读、换字、销毁和竖滚。

在一次性 Windows 桌面用带 MinGW-w64 的 cmd.exe 从仓库根跑，勿按修饰键。若 all 中断，按 Del/ 后的号单跑并记退出码。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools\nt-answers\edit\deleteagain.c -luser32 -lgdi32 -o del-%a.exe
for %a in (x86_64 i686) do @for %m in (all vertical) do @del-%a.exe %m > del-%a-%m.txt
~~~

- all 共 192 格。view 0、1 为宽框和窄框，2、3 先滚到末尾，再移到 3 或 12。x 记首字和删除点的实际横坐标。sel1 先选两字。
- at1 在更新时动，at2 在改变时动。act0 反选 4 到 1，1 顺选 3 到 5，2 在第二轮再选，3 重选后设只读，4 换正文再重选，5 在第二轮销毁。
- vertical 共 16 格。多行框滚到末行后把选区放回首行，删字通知里撤销。view0 只需竖滚，view1 同时横滚。y 是首个可见行号，换行两字记作两个点。
- 400、300、601、602 是更新、改变、横滚、竖滚，+ 是回调中又收到的通知。记文字、选区、能否撤销，等号后是按键返回值和连续两次撤销。

<a id="self-d-103b141"></a>

## self-d-103（B141⑩）

微软 CopyFileW 规定碰到只读或隐藏目标报拒绝访问。Server 2025 的 q_eof.h 里只建区段、还没映进地址空间也不让截短。
沿用[上一题](#self-c-031b141⑩)的源码和命令，不加 KEAINIE_TEST。以下问 CT/ 开头的 11 行，old 是八字节的 original。

- mapped 的复制是否失败，报什么错？system 只有系统位，hidden、readonly、from-readonly 各保留哪些位？attrs 是十六进制。
- links 盖掉一个名字后，alias 读到 old 还是 new？same 把源复制给它的另一个名字，报什么错？deny-write 和 keep 的原文还在吗？
- 本题没有安排别的进程换稿。写打开前被换、文件号查不到时如何报错仍待另测。底座的保护性失败不算真机答案。

## self-b-050（B154）

据微软 IWICPalette::InitializeFromBitmap、WICBitmapPaletteTypeMedianCut 和 GDI+ PaletteTypeOptimal，
同一份 8×8 样本铺成大图后，生成的颜色数、表项次序和各通道值是否变化？纯白图是否取到纯白？
请在临时 Windows 目录用两种位数的 MinGW-w64 分别编译 [wicquant.c](../../tools/nt-answers/wicquant.c)，记录系统版本、位数、退出码和原始输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wicquant.c -lwindowscodecs -lgdiplus -lole32 -luuid -o wicquant.exe
wicquant.exe > quant.txt
wicquant.exe --files
~~~

- case 0～3 是不同大小的白图，4、5 是七白一黑，6、7 经 8 位索引转换。small、large 各列出前两项，n 是实际长度。要求两色且留透明项时，透明项放在哪？
- plus 行列出 16 色请求。b 为每点字节数，neg 为负行距，a 为留透明项。竖图和倒序图是否成功，首项和数量是否相同？
- fault 的来源在第二次取图时报错。真机如果一次取完，记调用次数即可。若触发，旧表还在吗？--files 对照右下角一块回读后的 BGRA。错误计数按底座自测条件，只带回输出，不据此判真机对错。

## self-c-032（B137⑥）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)、
[CreateHardLinkW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-createhardlinkw)
和 M10 keep 第一段。请在能装每机器 x64 包的一次性 Windows 测试机上，用 NTFS 盘和两种位数 MinGW-w64，
从仓库根编 [msialias.c](../../tools/nt-answers/msialias.c)。每次运行从干净快照开始，记版本、位数、退出码和原始输出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools\nt-answers\msialias.c -lmsi -ladvapi32 -o msialias-%a.exe
msialias-x86_64.exe --isolated cancel
msialias-x86_64.exe --isolated commit
msialias-i686.exe --isolated cancel
msialias-i686.exe --isolated commit
~~~

等安装器写了 solo.ini 才从 b.txt 的另一名设只读。取消和提交分别答什么，两名各读到什么，哪些仍只读？
original、alias 各与装前比卷号和文件号，1 同、0 不同、-1 查不到。marked=0 表示没等到写入。
这份题只碰测试包和用户文件。base/tests/msi-backup.c 是底座夹具，不能拿去改 Windows 安装器的留底。
## self-b-051（B238）

据微软 Bitmap::GetHistogram 和 HistogramFormat，预乘色直方图统计乘过透明度的颜色。请在带 GDI+ 1.1 的临时 Windows 目录用两种位数的 MinGW-w64 分别编译 [gdiphist.c](../../tools/nt-answers/gdiphist.c)，带回系统版本、位数、退出码和原始输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdiphist.c -lgdiplus -lole32 -o gdiphist.exe
gdiphist.exe > hist.txt
gdiphist.exe --edges > edges.txt
~~~

- fmt=0e200b 是 32 位 PARGB，mode=1、ch1 的四个红色值是 0、3、9、127 吗？fmt=1c400e 每通道 16 位，高低字节相同。创建是否成功，降位后是否还落在相同的桶？
- fmt=26200a 是 32 位 ARGB。请比 mode=1 的预乘舍入和 mode=3 的灰度桶。四点按内存顺序是 BGRA，头两点为 (3,6,9,10)、(1,2,3,128)。
- --edges 的四点索引为 0、1、2、1。调色板只给两项时，SetPalette、GetPixel 和 GetHistogram 各答什么？增加第 3 项再改一次后，红色 48 和 64 各有几个点？bad 只反映底座自测条件。
## self-d-105（B141⑭）

据 Server 2025 的 Rename/other_name_3、link_then_rename 和 Swap/rename_across，分别知道合并名字、再改名和按目录句柄换名的结果。
[merge-parent.c](../../tools/nt-answers/two-files/merge-parent.c) 把几件事连起来问。请在空的 Windows NTFS 临时目录用两种位数的 MinGW-w64 各跑一次，带回系统版本、位数、原卷和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static merge-parent.c -lntdll -o merge-parent.exe
merge-parent.exe > merge.txt
echo %errorlevel%
~~~

- merge/ 三位依次表示普通替换或第 65 类标志 3、换入的 doc 是独立的 B 或同一文件 A 的另一个名字、后续动作。0 用原源句柄再改名，1 用原目标句柄，2 源关时删，3 同 2 但另开目标，4 仅原目标关时删。
- first、again 是两次改名的 NT 状态，shift、swap 是搬走目标目录和搬入另一目录的 Win32 错误。没做的填 ffffffff。left 依次读 tmp、dst\\doc、moved\\doc、other\\doc、alias、next。减号为没有，问号为读不到。
- 目标已开和关时删时能否合并？合并后能搬走目录吗？原目标句柄再改名动了哪个名字？此题在第一次改名返回后才搬目录，不能重现 Mac 内部改名和登记的间隔。

## self-c-033（B141⑩）

据微软 [MoveFileExW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefileexw)
和 [MoveFileWithProgressW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefilewithprogressw)，
请用两种位数的 MinGW-w64 编[跨卷移动题](../../tools/nt-answers/two-files/move-copy-locks.c)。
在一次性 Windows 测试机上给两个不同 NTFS 卷的专用空目录，记录系统版本、位数、卷类型、退出码和原始输出。别带 --fixture。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -municode -Wall -Wextra -Werror tools\nt-answers\two-files\move-copy-locks.c -o move-locks-%a.exe
for %a in (x86_64 i686) do move-locks-%a.exe C:\move-test D:\move-test
~~~

through 和 move、through-lock 和 partial 各自只差 MOVEFILE_WRITE_THROUGH。第二块有独占锁时错误号和两头正文有区别吗？
比较 progress 和 through-progress，回调里能否移走源件、放回另一件，最后各名是哪份？看紧接着的 callback 行，tried=0 表示没试成。
正常返回和读回不能证明断电持久性。through-deny 是底座本卷夹具，真机不改句柄。

## self-b-052（B238）

据微软 LinearGradientBrush 的角度构造函数、RotateTransform、MatrixOrder 和 PathGradientBrush::SetTransform。
请在临时 Windows 目录用两种位数的 MinGW-w64 分别编译 [gdipgradient.c](../../tools/nt-answers/gdipgradient.c)，带回系统版本、位数、退出码和完整输出。只跑默认卷。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipgradient.c -lgdiplus -lole32 -o gdipgradient.exe
gdipgradient.exe > gradient.txt
~~~

- 40×20 的矩形取 30°、45° 时，是否随矩形缩放会怎样影响矩阵 m？整数与浮点矩形在五个角度下是否全图相同（diff=0）？
- 在带平移和错切的画刷上旋转 90°，order=0、1 的平移项分别是多少？用矩阵直接旋转后设置到画刷是否有不同的像素？
- path=0 将中心从 (23,20) 平移到 (43,30)，path=1 绕原点转 90° 再平移。世界矩阵开关各一次。与预先移动各顶点和中心的画法相比，覆盖数和边界颜色有差别吗？p、q 依次取 (25,20)、(43,30)，斜线后是对照图。
- tiles 把 80×64 的线性渐变分成 27×19 的块重画。和一次画满相比，diff 是多少？--check 的极大坐标只在底座做保护检查。
## self-a-043（B221）

真机 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 的第五版多行框在删字通知里销毁，sendlimit 后报更新，sendfull 后报超限。
两版单行框的 pastelimit 在超限时销毁仍报更新和改变，sendlimit 没有。原题没记控件号，也没问通知里再改限长。

[补题](../../tools/nt-answers/edit/insertid.c) 加 replace。请在一次性 Windows 测试桌面的仓库根用 cmd.exe 跑。
会替换剪贴板内容，关闭剪贴板同步。每格单起，个别格真机可能崩，保留题号、最后一行和退出码。原来不传 replace 的 48 格不变。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools\nt-answers\edit\insertid.c -luser32 -lgdi32 -o replace-%a.exe
for %a in (x86_64 i686) do for /L %i in (0,1,191) do cmd /v:on /c "replace-%a.exe replace %i & echo %a %i exit=!errorlevel!"
~~~

- 0～95 用第五版，96～191 用第六版。每八格一组。选中 abcd 中的 bc，限长 4 能放 XY，限长 2 一个也放不下。
- send、sendlimit、sendfull、paste、undo、enter 分别问多行替换、截短、放不下、粘贴、撤销替换和回车。
  linepaste、linefull、linesend 问单行粘贴截短、粘贴放不下、替换截短。末三组问多行清除、粘贴放不下和输入普通字。
- at1、at2 在第一、二次通知里销毁。mode0 只销毁，1 重建同号框，2 先把限长改成 2（原来是 2 就改成 8），3 先把旧框的编号改成 91。后三种都会重建编号 73 的框。
- 每次记通知码、控件号和句柄。A 是旧框，B 是新框，后跟 IsWindow。400、300、501 分别是更新、改变和超限。fresh1 表示新框内容仍是 fresh。
  请核对改限长的时机，特别是 Replace/10、18，以及单行粘贴 Replace/49、145 的控件号。第六版多行框删字时销毁有无能答的组合？
## self-c-034（B141⑩）

据微软 [MoveFileWithProgressW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-movefilewithprogressw)
和真机 basic_nomtime_then_write。请用更新的[跨卷题](../../tools/nt-answers/two-files/move-copy-locks.c)，
在一次性 Windows 机的两个不同 NTFS 卷上各备一个专用空目录。用 MinGW-w64 在仓库根的 cmd 运行，不带 --fixture。记录系统版本、位数、退出码和原始输出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -static -municode -Wall -Wextra -Werror tools\nt-answers\two-files\move-copy-locks.c -o move-locks-%a.exe
for %a in (x86_64 i686) do move-locks-%a.exe C:\move-test D:\move-test
~~~

edit-source、edit-target、edit-through 在最后一次块进度里另开源或目标，改头六个字节并恢复写入时间，第三项要求刷盘。
tried 为 1 才进过这一步，edit、restore 为 0 才分别写成、核对成功，4294967295 表示没有做完。
能否重开写入？写成后是否仍删源，目标留哪一份，带刷盘有何差别？edited 表示只有那六个字节不同。

## self-b-053（B238）

据微软 Pixel Format Constants、Bitmap::SetPixel、LockBits 和 Clone。wic2 的两份真机卷给出了 64bppPBGRA 和 BGRA 的换算。
请在一次性 Windows 目录用两种位数的 MinGW-w64 各编一次 [gdipwords.c](../../tools/nt-answers/gdipwords.c)，带回系统版本、位数、退出码和完整输出。只跑默认卷。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipwords.c -lgdiplus -lwindowscodecs -lole32 -luuid -o gdipwords.exe
gdipwords.exe > words.txt
~~~

- 1c400e 是 64 位 PARGB。能否在外部缓冲区创建，写入 80804020 的四个 WORD 和读回的颜色各是什么？seed 行与 WIC 反算有差别吗？
- 34400d 是 64 位 ARGB，10300c 是 48 位 RGB。锁选区和复制选区后再锁，哪些组合成功？特别是转入 1c400e，失败在复制还是锁图？row 是输出首行原字节，互转能否保留低字节？
- 从预乘图保存到内存流，PNG、TIFF 都是 32 位 BGRA 吗？正负行距下的 file 是否与 first 相同？errors 包含不支持的组合，wrong 只对照底座选用的换算，不作真机判分。

## self-b-054（B238）

据微软 PathGradientBrush 的 SetInterpolationColors、SetBlend、SetBlendTriangularShape 和 SetBlendBellShape。
请在一次性 Windows 目录用两种位数的 MinGW-w64 各编一次 [gdipstops.c](../../tools/nt-answers/gdipstops.c)，带回系统版本、位数、退出码和默认卷完整输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipstops.c -lgdiplus -lole32 -o gdipstops.exe
gdipstops.exe > stops.txt
~~~

- 每行从矩形左边向中心取九个点。colors 的蓝绿黄红各落在哪一点？alpha 只变透明度，四个指定位置和中间点怎样取整？many 的 257 色能否存入并读回？
- triangle 和 bell 的 focus 取 0、1/4、1/2、3/4、1 时，读回多少项，峰值落在哪一点？edges 左边两端异色，中心比例为 1/4 时中心取什么颜色？
- both 先设比例再设颜色，reverse 相反。画出来跟哪一行相同？repeat 把中间两色都设在 1/4 处，设置、取回或绘制报错吗？同一位置取哪一色？
## self-c-035（B208）

据微软 Rollback Installation、MoveFile Table、MsiSetExternalUIW 和真机 M10 keep 第一段。
[换目标题](../../tools/nt-answers/msitarget.c)只动自制包和应用目录。用全新的一次性 x64 Windows 快照，
确认没有 M10 的文件和产品。每种位数、每个参数各还原快照一次，在仓库根用 MinGW-w64 的 cmd 运行，不定义 KEAINIE_TARGET_TEST。
下面以 64 位 links 为例，另编 i686，分别换成 plain、missing、commit。保留版本、原始输出和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static tools\nt-answers\msitarget.c -o msitarget.exe -lmsi -ladvapi32
msitarget.exe --isolated links
~~~

moved=1 才表示看到了新版并完成换名。取消后，新建、覆盖、改写 ini、MoveFiles 的两头各还剩什么？
换入只读硬链接时另一名的内容和只读位还在吗？plain 在移出的源名另存文件，撤销会覆盖它吗？
missing 留空，原文件和移走的文件各回到哪里？commit 正常提交，换进来的名字是否还在？

## self-a-044（B221）

真 Windows 2025 [nested](../../tools/nt-answers/edit/nested.windows-2025.txt) 的 multi scrollcaret 1 clear5
比 linescroll 1 clear5 在更新前多报一次竖滚。两行高的框滚到末页后删首行，这次通知里看到的首行从 4 变成 3 吗？
[scroll](../../tools/nt-answers/edit/scroll.windows-2025.txt) 的 multi_none 按五次向下、End、两次退格，插入符回到第三行。
原题没有选区和正文，不能确定第四、五次向下、End 各自停在哪一行。

[补题 lastpage](../../tools/nt-answers/edit/lastpage.c) 在一次性 Windows 测试桌面的仓库根用 cmd.exe 跑。每格单起，保留退出码和崩溃前输出。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\edit\lastpage.c -lgdi32 -luser32 -o page-%a.exe
for %a in (x86_64 i686) do for /L %i in (0,1,239) do cmd /v:on /c "page-%a.exe %i & echo %a %i exit=!errorlevel!"
for %a in (x86_64 i686) do page-%a.exe keys
~~~

- Page 的 0～119 用第五版，120～239 用第六版。view0、1 先滚两行、三行，2、3 先滚到末尾，3 带竖条。
  cut0～4 分别删开头三个字、首行、前三行、全部、末尾换行和最后一行。602、400、300 是竖滚、更新、改变。
  y 是从零数的首行，n 是行数，l 是字数，随后是选区。点表示第一次竖滚里的操作完成，等号后是清除结果，再撤销一次。
- mode0 不干预，1 移到末尾，2 换字，3 再清前五字，4 撤销，5 销毁并重建同号框。更新前滚和更新后滚，各自怎样影响重选和再次删字？销毁后还有几条通知？
- Keys 的四列是版本、自动竖滚开关、向下次数和从零数的步骤。向下之后按 End，再退格三次。坐标后跟首行、行数、字数、选区和正文，点代替回车或换行。请核对隐藏插入符时逐步移动和实际删掉的字。

## self-b-055（B238）

据微软 ImageAttributes::Reset、ClearColorMatrix、SetToIdentity 和 SetThreshold。请在一次性 Windows 空目录里用
两种位数的 MinGW-w64 各编一次 [gdipadjust.c](../../tools/nt-answers/gdipadjust.c)，带回系统版本、位数、退出码和默认卷完整输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipadjust.c -lgdiplus -lole32 -o gdipadjust.exe
gdipadjust.exe > adjust.txt
~~~

- bitmap、clear、reset 和 identity 第一色各是什么？identity2 把包含灰度矩阵和颜色映射的类别设成单位矩阵，映射还在吗？inhibit 暂停默认类，对单设的位图有无影响？
- clear-first 在没有单独设置过的文字类清除伽马，是否仍继承默认映射？invalid 用类别总数当类别号，返回什么？画刷色表有无变化？
- kind 从 0 到 5 依次为单用阈值、透明色键、映射、换通道矩阵、附带灰度矩阵、伽马。reverse 为 1 时先设另一项。比较 half 与 after，调色次序随设置顺序变化吗？
- equal 在 128/255 处怎么分 127 和 128？zero、one 的两端如何处理？最后两个半透明和全透明点是否改变透明度？
## self-c-036（B208）

据 Server 2025 两种位数的 Pipes/full_waits、big_cancel_peek。原卷只问了撤销时还剩本笔数据的情况。
[混排题](../../tools/nt-answers/pipebacklog.c)在同进程的 4096 字节管道上连续异步写两笔或三笔各 4000 字节。
先读走 0、1000 或 4000，撤第二笔，记录每次读到的第一、二、三笔字节数。未读完第一笔时，取消会只留下第一笔吗？
第三笔何时可见，什么时候完成？刚好剩 4000 字节时第二笔可能已完成，保留 cancel、wait 和各笔 end 的原始结果。

在真 Windows 上的仓库根用 MinGW-w64 的 cmd 运行，另把 x86_64 换成 i686 再编一份，各跑三次。保留系统版本、位数、输出和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static tools\nt-answers\pipebacklog.c -o pipebacklog.exe
pipebacklog.exe
~~~

## self-b-056（B197）

据微软 CustomLineCap::GetStrokeCaps、SetStrokeCaps、SetStrokeJoin 和 AdjustableArrowCap::SetFillState。
请在一次性 Windows 空目录里用 64 位、32 位 MinGW-w64 分别编[线帽题](../../tools/nt-answers/gdipcaps.c)，带回系统版本、位数、退出码和默认卷完整输出。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipcaps.c -lgdiplus -lole32 -o gdipcaps.exe
gdipcaps.exe > caps.txt
~~~

- read 每组先读线帽副本，再读复制画笔后取出的线帽。两次都能按设置顺序取到起点、终点吗？箭头改实心后还能读到原来的设置吗？
- bar 把平头和方头分配给不同端，probe 看伸出一个像素处是否有墨。first=1 把线帽放在主线起点。起止顺序会反过来吗？
- pair 两段分开、mixed 一闭一开、loops 两个闭环。中间有没有连线？curve 和 corner 的 ink 与独立描边的 ref 差多少点？diff 为两图在线帽一侧不相同的点数。
- arrow 复制空心箭头，再把副本改成实心并设中间凹口。old、new 分别读回什么？与直接创建的实心箭头相比，整幅图是否相同？

## self-b-057（B236）

据微软 TextureBrush、Pen、Graphics::EnumerateMetafile 和 [MS-EMFPLUS]。请在一次性 Windows 空目录用 64 位、32 位 MinGW-w64 分别编[纹理题](../../tools/nt-answers/gdiptexture.c)，带回系统版本、位数、默认卷完整输出和退出码。--check 只验底座所选的写法。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdiptexture.c -lgdiplus -lgdi32 -lole32 -o gdiptexture.exe
gdiptexture.exe > texture.txt
~~~

- rect、ellipse、path 以及相应的笔画入 EMF+ 后，object 的标志、长度和回放状态各是什么？src 为半透明、倒序 24 位、4 位索引和换色表四种，画刷选区从 (1,2) 开始。矩阵和平铺变了以后，逐点和直接画相比差多少？
- sheet 的 edge 单问设置非零边界外颜色、夹取模式、图案平移到画布外时的录制返回值。随后 168 个格子全部覆盖旧画面，改用四种平铺模式，type=4、5 各写出多少个对象，编号复用几次，回读有多少错点？这题不能判断边界外颜色实际是否保留。
## self-c-037（B208）

据微软 RmGetList、LoadLibraryW、CreateFileMappingW 和真机 [deleting.c](../../tools/nt-answers/deleting.c)。
删除卷能区分映像占用和数据映射，没问安装器会列出哪些。请把 [rmfiles.c](../../tools/nt-answers/rmfiles.c)
和 [rmimage.c](../../tools/nt-answers/rmimage.c) 放进一次性 NTFS 短路径空目录，用普通账号在 MinGW-w64 的 cmd 运行。
再换成 i686，在另一空目录重做。记录系统版本、位数、每次的输出和退出码。只列举，不请求关停程序。

~~~bat
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -shared -static rmimage.c -o rmimage.dll
x86_64-w64-mingw32-gcc -O1 -Wall -Wextra -Werror -static rmfiles.c -lrstrtmgr -o rmfiles.exe
rmfiles.exe images
echo %errorlevel%
rmfiles.exe image-pair
echo %errorlevel%
~~~

登记原名再经硬链接装入，名单与直接装原名一样吗？只剩最后一份加载、只剩 SEC_IMAGE 的区段句柄或视图时各列几人？
普通数据映射的两行是否也上名单？再看主程序、子进程装入和退出后的身份、短表所需项数、reason 及程序类型。
## self-d-110（B141⑧）

据微软 CreateFileW、SetFileAttributesW 和 Server 2025 的 Linkroot/whole_delete_read_only。
[只读和关时删](../../tools/nt-answers/two-files/protect-open.c)问三种次序。0 是新建时同时给只读和关时删，
1 是旧稿已只读，2 是拿到关时删句柄后才设只读。第二列为 CreateFileW 的创建方式，末列 1 多要 GENERIC_WRITE。
新建拒绝时名字留下吗？旧稿被截短吗？拿到句柄后还能设只读吗，最终名字和属性怎样？成功时 last 只看文档规定的情形。
请在一次性 NTFS 空目录放这份 C 题，用 MinGW-w64 的 cmd 跑下列命令，再把 x86_64 换成 i686。请保留版本、位数、18 行输出和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static -Wall -Wextra -Werror protect-open.c -o protect-open.exe
protect-open.exe
echo %errorlevel%
~~~
## self-a-046（B172）

据微软 PostMessageW、PostThreadMessageW 和 PeekMessageW。请在默认投递额度的隔离 Windows 桌面，用 MinGW-w64 的 cmd 在仓库根逐种位数跑[投递题](../../tools/nt-answers/postlimit.c)，带回系统版本、退出码和两行或三行原文。无需改登记项。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror -static tools/nt-answers/postlimit.c -luser32 -o limit-%a.exe && limit-%a.exe && limit-%a.exe --peer)
~~~

- 两扇消息窗口和线程混投后，window、peek_thread、null 都是 1816 吗？只看未取能腾出位置吗？
- 取走一条补位，再取走一条让两条线程同时试投，race 会是 1,1 吗？余下顺序和目标都对吗？
- --peer 让另一份自己往满队列投，窗口和线程的两种投法分别报什么？默认轮失败也请单跑 --peer。

## self-b-058（B236）

据微软 Pen::SetDashPattern、SetDashCap、GraphicsPath::Widen 和 [MS-EMFPLUS]。请在一次性 Windows 空目录，用两种位数的 MinGW-w64 分别编[虚线题](../../tools/nt-answers/gdipdash.c)。带回系统版本、位数、默认卷完整输出和退出码。--before 和 --check 只验底座。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipdash.c -lgdiplus -lgdi32 -o gdipdash.exe
gdipdash.exe > dash.txt
~~~

- type=4、5 分别录 EMF+ Only、Dual。宽 1、4，cap=0、2、3 分别为平、圆、三角。笔记录的长度、标志、状态和像素各是什么？index=4 单问奇数项表，index=2 有半格长度，off=1.5 问非零起始偏移。线帽对细线有没有影响？
- segments 用实线分段作参照。bend 为负时是直线，非负时先向下走 bend 再横走。换段正好在折点，或整条线的帽和中间短划的帽不同时，真机两幅图差多少点？请同时保留 diff 为零的行。

## self-d-111（B141⑭）

据 Server 2025 的 link_then_rename、dispose2_link_a 和微软 CreateFileW、MoveFileExW、SetFileInformationByHandle。
[打开后换父目录](../../tools/nt-answers/two-files/open-parent.c)先拿到句柄，再尝试搬走 src、把 other 搬成 src。
题号第一位 0 是打开前已有另一个硬链接，1 是打开旧文件后才加，2 是新建后才加。第二位 0 是按句柄改名，1 是另设删除，2 是开时带关时删。
末位 0 不搬目录作对照，1 尝试搬。另加链接、搬走、换入、原句柄操作分别允许吗？失败码是什么？
结果按十六进制记，ffffffff 表示没做。left 从左到右看 src/doc、moved/doc、other/doc、next，X 是原文，- 是没了，? 是读不出。
这是 Windows 上能排出的先后，不能拆开一次打开来对照宿主内部的换位。
请把这份 C 题放在一次性 NTFS 空目录，用 MinGW-w64 的 cmd 跑下列命令，再把 x86_64 换成 i686。请保留版本、位数、18 行输出和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static -Wall -Wextra -Werror open-parent.c -o open-parent.exe
open-parent.exe
echo %errorlevel%
~~~

## self-c-038（B241）

据 Server 2025 的 [pipewait.c](../../tools/nt-answers/pipewait.c)，同一个同步句柄的查看等读，断开等刷新。
[pipeorder.c](../../tools/nt-answers/pipeorder.c) 换成同一端的第二个句柄。rp 是读和查看，fd 是刷新和断开。
末位 0 不撤，1、2 分别对前、后线程调用 CancelSynchronousIo，3 用第一柄 CancelIoEx 撤全部。
普通用户在一次性 Windows 测试目录的 MinGW-w64 cmd 执行，保留版本、位数、完整输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static pipeorder.c -o pipeorder-%a.exe && pipeorder-%a.exe)
~~~

before 两次等待是否都超时（258）？cancel 是取消操作的错误号，then 是取消后再等第二条线程的结果。
peer 是对端读或写两字节的错误号、字节数，a 和 b 是两笔请求各自的错误号、字节数（查看报可读量）。
撤后一笔会不会影响前一笔？按柄撤时后面排的也撤吗？请多跑两遍，记录任何不同，勿将[本机输出](pipe-order.md)当作真机答案。
## self-b-059（B236）

据微软 PathGradientBrush 的 SetInterpolationColors、SetBlend 和 [MS-EMFPLUS] 2.2.2.4、5、29、30。请在真 Windows 空目录里用两种位数的 MinGW-w64 各编一次[路径渐变录制题](../../tools/nt-answers/gdipradial.c)，带回系统版本、位数、默认卷完整输出和退出码。--check 只验底座。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipradial.c -lgdiplus -lgdi32 -o gdipradial.exe
gdipradial.exe > radial.txt
~~~

- object 行是对象标志、长度和按四字节列出的内容。boundary=0、1、2 分别用四边形路径、椭圆路径、三点数组建画刷，真机给三点数组写路径还是闭合样条？画笔里用哪种？
- blend=1 的四色位置为 0、1/4、7/8、1，blend=2 的比例位置为 0、1/4、1。文件里写的次序和位置如何？请保留画刷和笔的 record、play、diff 和 hash，包括与直接绘制相符的行。
- 末尾八组另问先设颜色再设比例（blend=3）和焦点为 0、3/4（blend=4）。两种文件模式能否录下，选哪张表、有没有焦点段？若设置就报错，请保留 error 行。
## self-a-047（B139⑧）

据微软 GetDCEx、WM_NCPAINT、GetRandomRgn 和 chromium/xdraw 的 dcx_region。在隔离的 Windows 桌面、100% 缩放、窗口无遮挡时，用 MinGW-w64 的 cmd 在仓库根跑[区域题](../../tools/nt-answers/dcxregion.c)，带回系统版本、两份完整输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/dcxregion.c -lgdi32 -luser32 -o dcx-%a.exe && dcx-%a.exe)
~~~

- outside 在同进程也答空吗？top、child、window 依次是顶层客户区、子窗客户区和带边框的子窗整窗。系统区、可见点和实际画白的点是否相符？取交集或扣除空区域时，GetClipBox 各答什么？
- frame 收到的区域和交给 GetDCEx 后的整窗裁剪框一致吗？回调里另建的最后一个区域在消息返回后还在吗？
- move 两行拿着 DC 把窗口向右平移 30 点，原屏幕位置和原客户区位置各能画吗？取交集和扣除时有无差别？
## self-d-112（B141①）

据微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION、MoveFileExW 和 Server 2025 的 WD/save_over。
[同名连存三稿](../../tools/nt-answers/two-files/resave.c)只听文件名，挂一次请求，连续把 tmp 盖到 doc 三次才取回第一批。
known0 在开始盯以后才建第一稿，known1 已有第一稿。斜线后是每次给的字节数。方括号里是一次取回的字节数和动作，quiet 表示等到超时，limit 表示取到 20 批。
4096 字节时第一批到哪条为止？后两稿是否每次都按新增临时名、删除正名、改名旧端和新端排列？
160、80 字节时会给空批、报错还是保留后几条？这题量取回的界线，不用 Mac 上的分批替真机作答。
请把这份 C 题放在一次性 NTFS 空目录里，用 MinGW-w64 的 cmd 跑下列命令，再把 x86_64 换成 i686。请保留系统版本、位数、六行和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static -Wall -Wextra -Werror resave.c -o resave.exe
resave.exe
echo %errorlevel%
~~~

## self-c-039（B208）

据微软 Rollback Installation、IniFile Table、MsiSetExternalUIW 和真机 M10 keep 第一段。
[msiini.c](../../tools/nt-answers/msiini.c) 用同一个自制 x64 包。每一组都从干净的一次性 x64 Windows 快照开始。
在仓库根用 MinGW-w64 的 cmd 执行，不定义 KEAINIE_INI_TEST。另编 i686，各自再换 empty、tail、busy、reader、between、unchanged、commit。
每次还原快照，记录系统版本、编法、输出和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static tools\nt-answers\msiini.c -o msiini.exe -lmsi -ladvapi32
msiini.exe --isolated equal
~~~

edited=1 才表示在看到两份安装稿之后完成了指定操作。equal 把两份配置等长改写并设回原修改时间，empty 清空，
tail 经另一名改已有文件第二块的一个字节。撤销后已有文件、硬链接和新建文件各剩什么？busy 留着共享写者，
reader 留着只共享读的读者，撤销会延期吗？between 在写两个键之间改稿，unchanged 让两次写入照常进行，
下一次动作开始时有无 Extra 键，撤销还原的是哪份？commit 正常提交时两份用户修改都在吗？
[底座的防丢稿措施](msi-ini.md)只作对照，底座预期不当作 Windows 答卷。

## self-b-060（B236）

微软 [MS-EMFPLUS] 2.3.4.14 说格式对象可选，没有说明省略时 FormatID 怎么写。请在真 Windows 的空目录用 64、32 位 MinGW-w64 分别编[图表标签题](../../tools/nt-answers/gdiplabel.c)，带回系统版本、位数、输出及退出码。不要加底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdiplabel.c -lgdiplus -lgdi32 -o gdiplabel.exe
gdiplabel.exe > label.txt
~~~

- manual 在枚举回调里用第 62 号字体、第 63 号格式和第 61 号画刷，奇数长度的串补一个非零码元。格式和绘制各答什么，哪些格子与直接绘制不同？
- file 前五格分别不传格式、只设范围、只设制表位、两表都有、用 GenericTypographic 的副本。请保留 record 行，核对缺省格式编号、两侧留白、字距、两张表和长度补齐。若写的是逐字定位记录，保留 formats、strings 计数和 diff。

## self-a-048（B139②）

据真机 Shape/kid_off、kid_order 扩问[兄弟窗重画](../../tools/nt-answers/shape.c)。在隔离 Windows 桌面、100% 缩放、无遮挡时，用 MinGW-w64 的 cmd 在仓库根运行，带回系统版本、两份各 20 行和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -static tools/nt-answers/shape.c -lgdi32 -luser32 -o shape-%a.exe && shape-%a.exe --edges)
~~~

- off 后两位依次表示父窗口带 WS_CLIPCHILDREN、兄弟窗口在交集外已欠 (60,40) 到 (68,48) 一块。撤掉两条竖带时，兄弟窗口的 WM_NCPAINT（o0085）仍带伸出窗口的部分吗？若已欠一块，是否并进边框区域？
- order 后四位依次表示父窗裁孩子、父窗已经欠左上角一块、子窗有两条竖带、SWP_DEFERERASE。连续两次只换次序，t0014 各在当场还是 later？父窗和两个孩子的更新区各是什么？请保留普通矩形组对照。
## self-b-061（B236）

微软 [MS-EMFPLUS] 的 EmfPlusPointR 允许相对坐标用 Integer7 或 Integer15 表示。请在真 Windows 空目录用 64、32 位 MinGW-w64 分别编[图表点列题](../../tools/nt-answers/gdippoints.c)，带回版本、位数、输出和退出码。不要加底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdippoints.c -lgdiplus -lgdi32 -o gdippoints.exe
gdippoints.exe > points.txt
~~~

- wide=8 和 9 画三点折线，第二点的横向位移分别写成 80 40 和 c0 00（十六进制）。哪一种和向右 64 像素相符？play、draw、diff 和 image_diff 各是多少？
- 4018 只画一部分时，回放和带前后邻点的 AddCurve 是否相同？400c 的自交多边形和交替填充是否相同？400d 的 2000 位是否闭合？
- 带 0800 位的奇数点列在末尾补齐到四字节，两种位数各有哪些行与直接画不符？请保留全部 type 行。
## self-d-114（B141①）

依据微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION、MoveFileExW 和 Server 2025 的 WD/save_over、Window/watch_between。
[交错存盘题](../../tools/nt-answers/two-files/resave.c)沿用同名连存题的取回方法，加 --multi。只听文件名，挂一次请求，依次覆盖 doc、index、index、doc、index 再收，分别用 tmp 和 x.tmp。
known0/together0 每次临存才建，known1/together0 在开始盯前已建好第一对，known0/together1 开始盯后先建好一对再改名。
每种给 4096、160、80 字节。每次拿到哪些动作，第一批在哪断开，第二份临时名的新增排在哪？短缓冲会给空批、报错还是保留末段？
[底座回放](watch-documents.md)只核动作和延迟，不拿它作真机分批的答案。

在一次性 NTFS 空目录里用 MinGW-w64 的 cmd 跑，再把 x86_64 换成 i686。请保留系统版本、位数、九行和退出码。不带参数仍问原来的六行。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static -Wall -Wextra -Werror resave.c -o resave.exe
resave.exe --multi
echo %errorlevel%
~~~

## self-c-041（B208）

据微软 Registry Table、Rollback Installation 和 M10 keep 第一、六段扩问[撤销时值已被改过](../../tools/nt-answers/msireg.c)。
在一次性 x64 Windows 快照中用 MinGW-w64 的 cmd 从仓库根编。每个调用者、每个参数各从干净快照开始，需能写 HKLM 和 Program Files。
只用自制包，取消后也可能留有文件和登记。保留系统版本、位数、输出和退出码。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools/nt-answers/msireg.c -o msireg-%a.exe -lmsi -ladvapi32
msireg-x86_64.exe --isolated edit
~~~

- 另分别跑 clean、restore、remove、commit，换 i686 再做一遍。reached 和 changed 都是 1 才算到题，0 时请保留原输出。两个对照组只查动作已经完成，不改值。
- 安装中改已有值、把新值改成零字节、在新子键改值、默认值只换类型、删值、二进制只改末字节，取消以后各处是新改的、包写的还是原先的？
- 卸载中重建同名值和已删子树下的值，撤销时会盖掉吗？同一子键里的另一值能恢复吗？各判定位按底座防丢设置的目标打印，尚无真机结论。

## self-a-049（B221）

真机 edit/nestedrandom 第 2 段第 479 步在 EN_MAXTEXT 中答 u1，题内模型答 u0，随即重建控件。
[undolimit.c](../../tools/nt-answers/edit/undolimit.c) 保留窗口，解除限长，接着撤销两次。
在一次性 Windows 桌面，用 MinGW-w64 的 cmd 在仓库根运行，带回两份各 60 行、系统版本和退出码。若某格中断，用单个编号代替 all 单跑后续各格。

~~~bat
for %a in (i686 x86_64) do (%a-w64-mingw32-gcc -std=c11 -O1 -static tools/nt-answers/edit/undolimit.c -luser32 -o undolimit-%a.exe && undolimit-%a.exe all)
~~~

- 每 20 格一组，依次为第五版宽字、第五版窄字建窗、第六版宽字。组内 0～9 放回 r，10～19 放回 abc。每十格前五格保留三次插字，后五格只留最后一次。0、20、40 在 501 里选区是 2,2 吗？end、两个 undo 的文字、选区和 u 各是什么？
- 组内编号除以 5 的余数为 0、1、2、3 时，新限长分别比现有字数少六、相等、多一、多三。部分放回时，下一次撤销去掉的是哪段？余数为 4 时少一格，在 501 里查完再清撤销记录，返回后还能撤销吗？

## self-b-062（B236）

据微软 Graphics::SetClip、TranslateClip 和 [MS-EMFPLUS] EmfPlusOffsetClip，请在真 Windows 空目录用 32、64 位 MinGW-w64 分别编[裁剪题](../../tools/nt-answers/gdipclip.c)，带回版本、位数、输出和退出码。不加底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipclip.c -lgdiplus -lgdi32 -o gdipclip.exe
gdipclip.exe > clip.txt
~~~

- offset 行先把世界坐标放大一或两倍，设矩形裁剪，再平移 (3,2)，还原变换后填色。分别原大、放大两倍回放，首个有色点 x、y 和着色点数 ink 各是多少？有无 OffsetClip 记录？
- hrgn 和 graphics 的 v=2、3 先平移再放大，取外部裁剪，再还原变换填色。哪几组与设备坐标推算不一致？空 HRGN 和无限裁剪交替的 tiles 两行画了多少点？
- reset=1 在 Save 和 BeginContainer 里面重置裁剪，依次结束容器、恢复和再次重置。请保留逐条回放和整图绘制的差异，以及 records 两栏（重置数、区域裁剪数）。
## self-d-115（B141⑭）

依据微软 CreateHardLinkW、GetFileInformationByHandle 和 Server 2025 的 [Swap/hard_link](../../tools/nt-answers/swap/windows-2025.tsv)。
原卷用目录句柄。这次[整路径题](../../tools/nt-answers/two-files/cover-parent.c)加 `--link`，原来的无参数和 `--new` 仍问改名。
给 x/tmp 新建 x/doc，另一线程同时尝试把 x 搬成 moved、other 搬成 x。两头都给完整路径，可能取 A 的 tmp 放进 B 的 doc 吗？能否失败却留下链接？
occupied=0 时两个目录各有自己的 tmp，occupied=1 时 B 另有一个 doc，是自己 tmp 的硬链接。已有的两个名字还在吗？
每组最多 500 回或 12 秒。swapped 是两次搬目录都成功的次数，A、B 是在各自目录建成的次数，failed 是失败且两边未动。
其他组合记在 other，头五回 detail 按 A、B 各列 tmp、doc 的内容，links 是分别清理该目录前 tmp 的链接数。两组都请带回系统版本、位数、输出和退出码。
在一次性 NTFS 短路径空目录用 MinGW-w64 的 cmd 跑，再把 x86_64 换成 i686。

~~~bat
x86_64-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static cover-parent.c -o cover-parent.exe
cover-parent.exe --link
echo %errorlevel%
~~~
## self-c-042（B241）

据 Server 2025 的 Pipes/raw_peek_* 和微软 NtFsControlFile、I/O Completion Ports。
[pipepeek.c](../../tools/nt-answers/pipepeek.c) 只开同进程管道。在一次性 Windows 目录下用 MinGW-w64 的 cmd 分别编跑，留系统版本、位数、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static pipepeek.c -o pipepeek-%a.exe && pipepeek-%a.exe)
~~~

- m 是消息，b 是字节。中间的 0、3、6 是头后留几个字节。末位 1 同时给事件和端口，0 两个都不给。
- 五字节没读走时，哪几种答 103？返回时状态块已写好吗？等待后状态、长度和四项头各是多少？next 是尾后一个字节。
- 事件和端口同用时，短答来什么包？键、字节数和传回的地址对不对？Win32 再看一次拿到什么，有没有多一包？
  extra 为 258 表示当时没有第二包。[底座记录](pipe-peek.md)只用于对照。
## self-a-050（B221）

真 Windows 2025 的 edit/around 两种位数，WM_PRINTCLIENT 问 WM_CTLCOLOREDIT 时改字体，
第五版单行框最右黑点从 121 变成 95，另三组仍是 121。把新字体改成同一字体的大号，再问一次。

[paintfont.c](../../tools/nt-answers/edit/paintfont.c) 每次只画进内存位图。把题复制到隔离的 Windows 空目录，
分别在 64 位、32 位 MinGW-w64 的 cmd 跑，回传两份输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static paintfont.c -lgdi32 -luser32 -o paintfont.exe && paintfont.exe
echo %errorlevel%
~~~

每行先记控件版本、是否多行和做法。0 只换字号，1 在回调里换完字号还没返回就另画一遍，2 放两行。
old、outer、inner、new 分别是对照、外层、内层（没画记 −1）、下一遍的最右黑点。
回调里拿到的 DC 是否已选原字体（seen）？换完左边距（left）是否立即生效，外层和内层各用哪个字号？
刚返回和再画后第 10 号字的位置（x）相同吗，刚返回时反查（hit）答几，当前字体（current）是否已换？

## self-b-063（B236）

据微软 Graphics::DrawImage、Metafile::PlayRecord 和 [MS-EMFPLUS] EmfPlusDrawImage、EmfPlusDrawImagePoints，在真 Windows 空目录用两种位数的 MinGW-w64 分别编[嵌图题](../../tools/nt-answers/gdipembed.c)。请带回版本、位数、输出和退出码，不带底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipembed.c -lgdiplus -lgdi32 -o gdipembed.exe
gdipembed.exe > embed.txt
~~~

- pixel 到 mm 五组用横向 144、纵向 72 DPI 的位图录制。偶数 v 不带图像属性，真机回放看到的 attr 是 ffffffff 还是有效编号？是否把 unit 改为像素？保留 mm 的 src 小数和斜放时的 diff。
- rect、rect16、points、points16、relative 五组手写记录。relative 第三步向左，六字节后补两个零。逐条的 play 和整图的 status、diff 各是多少？v 从 16 起带 4 位调色板和行尾空位，半透明真彩和索引图是否都接受？

## self-d-116（B141①）

依据微软 ReadDirectoryChangesW、FILE_NOTIFY_INFORMATION、MoveFileExW 和 Server 2025 的 WD/save_over、Window/watch_replace。
[轮换临时名](../../tools/nt-answers/two-files/resave.c)用 --rotate。只听文件名，挂好一次请求，依次用 tmp、x.tmp、tmp 覆盖 doc，三次完成才取第一批。
known0/together0 每次现建。known1/together0 监看前建好前两稿。known0/together1 挂好请求后先建两稿再改名。第三稿总是重新建 tmp。
每种给 4096、160、80 字节。每个方括号记一批的字节数和动作。第一批在哪断开？重用 tmp 会合并通知吗？短缓冲时是否留下末稿？
在一次性 NTFS 空目录里用 MinGW-w64 的 cmd 跑，再把 x86_64 换成 i686。请保留系统版本、位数、九行和退出码。

~~~bat
x86_64-w64-mingw32-gcc -O1 -static -Wall -Wextra -Werror resave.c -o resave.exe
resave.exe --rotate
echo %errorlevel%
~~~
## self-b-064（B236）

据微软 Graphics::BeginContainer、EndContainer、Restore 和 [MS-EMFPLUS] State Record Types，在真 Windows 的空目录分别用两种位数的 MinGW-w64 编[容器题](../../tools/nt-answers/gdipcontainer.c)。请带回系统版本、位数、输出和退出码。不要加底座专用的 --check。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipcontainer.c -lgdiplus -lgdi32 -o gdipcontainer.exe
gdipcontainer.exe > container.txt
~~~

- mode 为 0、1、2 时，直接画到 144×72 DPI 位图、逐条回放、整页绘制的 diff 是否都为零？kind 从 0 到 5 依次用整数像素、浮点像素、磅、英寸、文档单位、毫米。尤其请保留负起点和非整数来源的 v=2、6 两组。
- v=2、3、6、7 跨过无参数的内层直接结束外一层。真机录了几条结束记录？v 从 4 起有父层平移和裁剪，退出后绿块的右两列是否仍被裁掉？请保留 stack、play、missing、extra。
## self-a-051（B221）

真 Windows 2025 [hidden](../../tools/nt-answers/edit/hidden.windows-2025.txt) 的第六版 single_auto
藏着打字后原点仍是 −341。原题在显示前又选了一次开头和末尾。直接显示会看到哪几个字？

把 [hidden.c](../../tools/nt-answers/edit/hidden.c) 复制到隔离 Windows 的空目录。
在 64 位和 32 位 MinGW-w64 的 cmd 各跑一遍，回传输出和退出码。会显示测试窗口。

~~~bat
gcc -std=c11 -Wall -Wextra -Werror -O1 -static hidden.c -lgdi32 -luser32 -o hidden.exe
hidden.exe margins
echo %errorlevel%
hidden.exe steps
echo %errorlevel%
~~~

- margins 把单行框边距设成原卷同字体的 2、1，和原卷 24 行是否逐字一样？
- steps 先放二十个空格，再打 X。版本后第一个数为隐藏掩码（父窗 1、自己 2），第二个数为动作。
  0 不干预。1～5 在首次更新通知里分别显示、隐藏控件、显式滚动、再打 Y、销毁。
  6 和 7 只在打字前请求焦点或选末尾五格。focus 记实际是否获焦。
- U、C 分别记 EN_UPDATE、EN_CHANGE 时的首字横坐标。在哪一步滚？通知中显示或隐藏时按哪一刻算？
  show 和 scroll 分别是直接显示和再发 EM_SCROLLCARET 后的首字横坐标。hit 是点 (10,5) 所在的字，
  ink 是画到位图里的黑点数。直接显示就有黑点吗？undo 是撤销后的字数，text1 表示撤销前的正文符合这次输入。

## self-d-117（B141⑭）

Server 2025 的 Swap/rename_across 按目录句柄，Rename/readonly_1 单问只读。两个整路径并发换稿和换目录的顺序尚无答案。
[cover-parent.c](../../tools/nt-answers/two-files/cover-parent.c) 加 `--draft`。微软 MoveFileExW、SetFileAttributesW。
主线程用 x 下的 tmp 覆盖 doc。另一线程先把只读 next 改叫 doc，再尝试把 x 搬到 moved、把 other 搬到 x。
moved、replaced 记两步换目录是否成功。error、next 分别记主线程和只读稿改名的错误号，成功为 0。
ro 记只读稿改名成功后原目录的 doc 或失败后 next 是否只读。A 依次读原目录 tmp、doc、next，B 读邻居 tmp、doc，减号为没有，问号为读或清理失败。
两步都成时，有没有 A 的稿落到 B，或 N 被盖掉？失败时两份 tmp 各还在吗？请保留系统版本、位数、逐行输出和退出码。
在一次性 NTFS 空目录，用 MinGW-w64 的 cmd 跑，再把 x86_64 换成 i686。

~~~bat
x86_64-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static cover-parent.c -o cover-parent.exe
cover-parent.exe --draft
echo %errorlevel%
~~~

## self-b-065（B177）

据微软 Graphics::FillPath、GraphicsPath::SetFillMode 和 [MS-EMFPLUS] EmfPlusPath，请在真 Windows 空目录分别用两种位数的 MinGW-w64 编[路径题](../../tools/nt-answers/gdipprintpath.c)。只录到内存，不创建打印任务。请带回系统版本、位数、标准输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintpath.c -lgdiplus -lgdi32 -o gdipprintpath.exe
gdipprintpath.exe > gdipprintpath.txt
~~~

- explicit=0 时没调 SetPageUnit。GetPageUnit 返回什么？是否仍有 4030 记录，和显式像素单位相比外圈、中心的颜色是否一样？
- 两个矩形同向。winding=1 时录制器怎样保留非零环绕规则？请对照 4008 的坐标、类型和标记、4014 的标记，以及回放的 center。底座打印暂不推断缺省单位或另加环绕标记。
## self-a-052（B221）

[reshape 原卷](../../tools/nt-answers/reshape/windows-2025.tsv)的 Order/_4 只问了 GetRgnBox。
外窗左上角标了 100×100，内窗重算边框。中层和内层收到的 WM_NCPAINT 都从 (0,0) 到 (380,280)。
这两块区域里面哪些点要画？Order/g_5、gp_5 里中层推迟了边框和擦背景，内层原地重算时会先画中层。
改成缩小、推迟或隐藏内窗时呢？

把 [reshape.c](../../tools/nt-answers/reshape.c) 放到隔离 Windows 桌面的空文件夹。
在 64 位和 32 位 MinGW-w64 的 cmd 各跑一遍，回传两份输出与退出码。题会开测试窗口。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static reshape.c -lgdi32 -luser32 -o reshape.exe
reshape.exe order
echo %errorlevel%
reshape.exe detail
echo %errorlevel%
~~~

order 的 24 行复问原卷。detail 有 32 行，g、p 表示外窗、中层分别带 WS_CLIPCHILDREN。
双竖线前是当场，后是取消息。nc1 是整个窗口，nc 方括号是区域外框，r 后面先记 GetRegionData 所需字节数，
再记相对外窗左上角的 (5,5)、(15,15)、(20,160)、(180,160)、(379,160) 是否在区域里。
4、5 同原卷。6～8 把 5 最后的动作依次换成缩小、也推迟擦背景、隐藏。
9～11 把 4 的角换到中央、缩到只碰中层、保留原角连续重算两遍。哪些会共用区域，哪些先发中层的消息？
## self-d-118（B141①）

据微软 ReadDirectoryChangesW、MoveFileExW 和 Server 2025 的 Window/watch_between、WD/save_over。
[预建两稿](../../tools/nt-answers/two-files/resave.c)用 `--reverse`。只听文件名，挂好请求，先建 x.tmp 后建 tmp，先用 tmp 覆盖 doc，再用 x.tmp 覆盖 index 或 doc。
MS 再依次现建临时稿覆盖 index、doc、index，RT 再建 tmp 覆盖 doc。全部改完才取。每组给 4096、160、80 字节，每个方括号记一批字节数和动作。
第一批有两条新增吗？分批和前面同向的 together1 是否一样？短缓冲能否取回后续改名？请保留系统版本、位数、六行输出和退出码。
在一次性 NTFS 空目录用 MinGW-w64 的 cmd 跑，再把 x86_64 换成 i686。

~~~bat
x86_64-w64-mingw32-gcc -std=c11 -O1 -static -Wall -Wextra -Werror resave.c -o resave.exe
resave.exe --reverse
echo %errorlevel%
~~~

## self-b-066（B177）

据微软 Pen::SetDashOffset、Graphics::ScaleTransform 和 [MS-EMFPLUS] 的 EmfPlusPen，请在真 Windows 空目录用 32、64 位 MinGW-w64 各跑一遍[描边题](../../tools/nt-answers/gdipprintpen.c)。只用内存位图和图元文件，不打开打印机。请带回系统版本、位数、标准输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintpen.c -lgdiplus -lgdi32 -o gdipprintpen.exe
gdipprintpen.exe > gdipprintpen.txt
~~~

- unit=0 是世界笔，2 是像素笔。scale 从 1 到 2，dash=0 的 rows 里非空行数和每行墨点数如何变？direct 直画和 replay 回放是否一致？请对照 4008 记录里笔的单位、宽度和变换。
- dash=1 用三格实线、两格空白，dash=2 另设偏移 1。center 每点有墨记 #，无墨记 .。两次第一段起止点差多少，偏移会不会乘笔宽和世界比例？底座打印暂不接非零偏移及带缩放的像素笔。

## self-c-046（B208）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)、CreateHardLinkW 和
[M10 keep 第一段](../../tools/milestones/install/keep.windows-2025.txt)。沿用 [032 的题](#self-c-032b137⑥)，
等写好 solo.ini 后只从自建的另一名把末字节改成 !，保留修改时间。能写成吗？取消、提交后两个名字的内容、卷号和文件号各怎样？
只观察测试包和自己的两个名字，不去找 Windows 安装器的内部文件。底座专用的 msi-backup-content.c 不上真机。

在能装每机器 x64 包的空白 Windows 测试机上，从仓库根用 MinGW-w64 编 [msialias.c](../../tools/nt-answers/msialias.c)。
每次运行从同一干净 NTFS 快照开始，记系统版本、位数、退出码和完整输出。marked=1、error=0 才算改成。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools\nt-answers\msialias.c -lmsi -ladvapi32 -o msialias-%a.exe
msialias-x86_64.exe --isolated edit-cancel
msialias-x86_64.exe --isolated edit-commit
msialias-i686.exe --isolated edit-cancel
msialias-i686.exe --isolated edit-commit
~~~
## self-b-067（B177）

据微软 Graphics::Clear、SetClip、FillRegion 和 [MS-EMFPLUS] 的 EmfPlusRegion，请在真 Windows 空目录用 32、64 位 MinGW-w64 各跑一遍[区域题](../../tools/nt-answers/gdipprintarea.c)，带回系统版本、位数、标准输出和退出码。只画内存图，不打开打印机。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintarea.c -lgdiplus -lgdi32 -o gdipprintarea.exe
gdipprintarea.exe > gdipprintarea.txt
echo %errorlevel%
~~~

- 先涂红整页。layers=0 选矩形，1 挖孔，2 再加回孔内一块。fill=0 设裁剪后 Clear 蓝色，fill=1 直接填蓝色区域。两组的 blue 点数是否一样？row 依次取框外、框内、孔内、加回处。直接画和逐条回放分别是哪几处保留红色？
- 请对照 4008 中区域对象（flags 高字节为 04）第二个 DWORD。三种区域各记多少个子节点？清屏时是否写 4034 后跟 4009，填色时是否写 4013？底座打印暂不接有限裁剪后的 Clear。

## self-a-053（B133）

微软《WM_MEASUREITEM》《WM_DRAWITEM》《InsertMenuItemW》《RemoveMenu》和
[Window/poplook_own_insert、own_again](../../tools/nt-answers/window/windows-2025.tsv)能核对正常量、画、重开。
[menuchange.c](../../tools/nt-answers/menuchange.c) 补问回调里删换菜单项。只在一次性 Windows 桌面跑，不碰键鼠。
把题复制到空目录，分别进 64 位和 32 位 MinGW-w64 的终端，各用一个目录，保留输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static menuchange.c -luser32 -o menuchange.exe
menuchange.exe > answer.txt
echo %errorlevel%
~~~

共 64 行，每项命令号都是 7。m 是量，d 是画，后接 itemData，括号里是画的宽高。星号处改菜单，竖线后重开或重画。
叹号表示此时逐项查已无这份数据。same 删了再插同号同数据项，picture 重设同一个回调位图，两者再量时高从 11 换到 16。
删掉当前项、下一项或插到头部后，剩下的各问几次？换数据、同号重建和重新设图，是本次排版就重问还是下次？
画到一半变更时还画哪些项，用哪个矩形？redraw 在回调里只再调一次 DrawMenuBar，内外两层各看见哪些尺寸？
## self-d-119（B141⑭）

Server 2025 的 Rename/then_rename_old 把源名换掉后，从旧句柄改到空名答 C0000022。
[源名换稿](../../tools/nt-answers/two-files/rename-source.c)先开 tmp，再用第 65 类标志 3 把 incoming 盖到 tmp。
这次从旧句柄不许覆盖，改到空名、只改大小写、改到已有 doc，随后再改到空名 last。重名和源名失效哪个先报？还有 alias 或关时删会影响哪一步？
题号四位依次是用第 65 类还是第 10 类（1 为第 65 类）、是否有 alias、是否关时删、目标（0 空名、1 大小写、2 重名）。
记换稿、两次改名、关后 tmp 首字母和 tmp、incoming、doc、alias、last 五份内容。换稿失败后不再改名。请留系统版本、位数、24 行输出和退出码。
把题复制到一次性 NTFS 空目录，在 MinGW-w64 的 cmd 里跑，再把 x86_64 换成 i686。

~~~bat
x86_64-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static rename-source.c -o rename-source.exe -lntdll
rename-source.exe
echo %errorlevel%
~~~
## self-b-068（B177）

据微软 Graphics::DrawImage、SetInterpolationMode、SetPixelOffsetMode 和 [MS-EMFPLUS] EmfPlusDrawImagePoints，在真 Windows 空目录用两种位数的 MinGW-w64 各跑一次[取样题](../../tools/nt-answers/gdipprintimage.c)。只画内存图，带回版本、位数、标准输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintimage.c -lgdiplus -lgdi32 -o gdipprintimage.exe
gdipprintimage.exe > gdipprintimage.txt
echo %errorlevel%
~~~

- 来源图从左到右是六级灰，取四列放大到十六列，左边从 1 到 1.75 每次挪四分之一格。mode 为 0 时不设插值，为 5 时取最近邻。offset 为 0 时不设偏移，为 4 时设半格。每组的 direct、replay 哪些点不同？左右边缘会不会混进框外的颜色？
- 4008 的图片是压缩流还是原像素？画图是 401a 还是 401b？请留来源框的浮点位形和插值、像素偏移记录。底座打印暂不接小数来源框或显式插值、偏移记录。

## self-a-054（B221）

微软《EM_SETWORDBREAKPROC》《EditWordBreakProc》《WM_NCDESTROY》说明断词过程、下标和窗口寿命。
[编辑框选词题](../../tools/nt-answers/edit/wordselect.c)补问程序在断词函数里换字、重选或销毁的次序。
在一次性 Windows 桌面的空目录里放 wordselect.c，分别在 64、32 位 MinGW-w64 终端运行，各留一份输出和退出码。
题只给自己发消息，临时改自己线程的 Ctrl、Shift 状态。无参数共 216 组，若中断按编号单跑，0 起，第 3 号是嵌套双击。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static wordselect.c -luser32 -o wordselect.exe
wordselect.exe > answer.txt
echo %errorlevel%
wordselect.exe 3
~~~

L、R 后面是位置和长度，星号处动手，加号是内层，叹号是原窗口已不存在。第五版 W、A 和第六版 W 各分单行、多行。
左词界回调换成短串（short）、等长串（rewrite）或只重选（select）后，还问右词界吗？若问，用哪段字和哪个位置？
右词界回调重选、按 Ctrl 或 Ctrl+Shift 加方向键期间重选，回来后留哪段选区？销毁、同号重建和内层双击销毁时还会再问吗？
## self-b-069（B177）

据微软 TextureBrush、ImageAttributes::SetWrapMode、Graphics::EnumerateMetafile 和 [MS-EMFPLUS]，在真 Windows 空目录用两种位数的 MinGW-w64 各跑一次[夹取和错切题](../../tools/nt-answers/gdipprinttile.c)。只画内存图，请带回系统版本、位数、完整输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprinttile.c -lgdiplus -lgdi32 -o gdipprinttile.exe
gdipprinttile.exe > gdipprinttile.txt
echo %errorlevel%
~~~

- 4×3 原图从 (5,2) 铺到 16×7。wrap=4 时图外是透明、延用边缘还是指定的蓝色？记录是否成功，4008 里面有哪些标志，重放有没有保留图外颜色？底座打印暂不接 Clamp。
- wrap=0 和 3 分别平铺、双向翻面。每行向右移 0、半格、两格时，direct 和 replay 的左右边界怎样取色？请另核剪区跨过原点时相邻图案的接缝。底座内存页只核几何位置和 Quartz 回读，未定 Windows 的半格取样规则。

## self-a-055（B133）

微软《EnableMenuItem》《RemoveMenu》《WM_MENUSELECT》和真机 Window/popup_click_grayed 已说明禁用项不能执行。
[menupick.c](../../tools/nt-answers/menupick.c) 补问选中和执行之间改菜单的细节。在一次性 Windows 桌面仓库根用 MinGW-w64 的 cmd.exe 跑。
只给本窗口投键消息，命令只记号。桌面上每轮会打开菜单，请勿操作键鼠。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/menupick.c -luser32 -o menupick-%a.exe && menupick-%a.exe > menupick-%a.txt)
~~~

每份 95 行，先看 failed 是否为 0、seen 是否为 1。seen 表示目标项收到选中通知，open 是子菜单初始化次数。
ret、post 分别看返回命令号和投递，bar 看菜单栏，sub 改子项，parent 改父项。enter 是回车，key 是助记键。
- 灰掉、禁用、改成分隔线后，是立即退出还是又进 WM_ENTERIDLE？题中没键要发时用 EndMenu 收尾，idle 包括这一次。
- 删除后第二项顶上来也是 41，或原位插入 42，第一次选择是否作废？用 ret 和 cmd、count 区分返回、投递和重复投递。
- 重新启用、先禁再启、只禁同号邻项、只打勾各怎样？父项变灰后是否仍有 WM_INITMENUPOPUP？

## self-d-121（B141⑭）

据 Server 2025 的 Swap/rename_across、hard_link 和 Rename/open_1、open_3，补问目录改名和两个硬链接名的组合。
在 NTFS 空目录放 [cover-check.c](../../tools/nt-answers/two-files/cover-check.c)，分别用 64、32 位 MinGW-w64 的 cmd 跑，各留输出和退出码。

~~~bat
gcc -O1 -std=c11 -Wall -Wextra -Werror -static cover-check.c -o cover-check.exe -lntdll
cover-check.exe > answer.txt
echo %errorlevel%
~~~

先开 dst 目录，改成 moved，另建 dst。以原目录句柄为根，给 tmp 改名或添名为 doc。cover/ 后五位依次表示建链接、两个 doc 是硬链接、
占用的是新 dst 下的 doc、设待删、按 POSIX 替换。set、cancel 是第 13 类状态，没调用记零。replace 和 io 是第 65 或 72 类状态及状态块首格。
read 是原打开读出的字母，left 依次为 tmp、moved 下的 doc、新 dst 下的 doc，缺名记 -。
共 32 行。占着另一个硬链接名时哪些允许覆盖？待删和 POSIX 同时给时先查哪个？失败后能否取消删除？本题先换好再打开，没测 Windows 并发换目录。
## self-b-070（B177）

据微软 [MS-EMFPLUS] 2.2.2.24、2.2.2.25 和附录 A 注 13、14，在真 Windows 空目录用 32、64 位 MinGW-w64 各跑一次[线性渐变题](../../tools/nt-answers/gdipprintramp.c)。只画内存图。请带回系统版本、位数、完整输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintramp.c -lgdiplus -lgdi32 -o gdipprintramp.exe
gdipprintramp.exe > gdipprintramp.txt
echo %errorlevel%
~~~

- 16×6 的框从 (4,3) 起。mode 依次为水平、竖直、正斜、反斜，table 依次为默认、混合比例、预设颜色。change=-1 直接画，0 枚举原记录回放。各组 4008 的矩形、标志和局部矩阵怎样记？哪几组同列各行颜色相同？预设色有无覆盖首尾色？请核框外重复边界和框内取样。
- 只在水平比例表一组，change=1、2、3 依次改第一处保留色、第二处、两处，再交给 PlayMetafileRecord。是否仍画？有无错误码？底座仅接明确标为横向且两处保留色都匹配的比例表。
## self-a-056（B185）

微软《GetKeyboardState》写明 AttachThreadInput 连着的线程共享键盘状态。《AttachThreadInput》说调用后重置，没逐项写重复接、断环和线程退出的读数。
[补题](../../tools/nt-answers/keyshare.c) 只改本进程的线程键表，经事件交班。请在一次性 Windows 桌面、英语（美国）键盘布局下，不操作键鼠，在仓库根用带 MinGW-w64 的 cmd.exe 跑。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/keyshare.c -luser32 -o keyshare-%a.exe && keyshare-%a.exe more > keyshare-%a.txt)
~~~

- 每行三串按主线程、线程 1、线程 2 排。每串依次是 Shift、左 Shift、Ctrl、右 Ctrl、Alt、鼠标左键、大写锁、Q、F8 的字节，斜线后是把 A 翻成的 WM_CHAR（00 表示没拿到或字值为零）。看 attach、join、split、end，哪些位保留，哪些清掉？
- twice 是同向再连一次，once 是断掉一次，circle 是把已连通的两头再接上，open 是撤掉这条边。哪一次会丢掉刚设的修饰键？
- exit 是连线中间的线程退出，剩下两条各看到什么 Shift？after 是主线程再写 Ctrl，另一条还能看到吗？带 writer 的行记同组键表不同次数、出字不同次数和组外键表改变次数。请保留退出码和整卷。

## self-d-122（B141⑭）

据 Server 2025 的 SV/that_open_name_covered、other_open_name_covered 和 Rename/open_1，补问按句柄调换两个硬链接名以后再覆盖。
在 NTFS 空目录放 [cover-alias.c](../../tools/nt-answers/two-files/cover-alias.c)，分别用 64、32 位 MinGW-w64 的 cmd 跑，各留标准输出和退出码。

~~~bat
gcc -O1 -std=c11 -Wall -Wextra -Werror -static cover-alias.c -o cover-alias.exe -lntdll
cover-alias.exe > answer.txt
echo %errorlevel%
~~~

共 32 行。alias/ 后五位依次为交换两次（0 为一次）、留开 other 时的句柄（0 留 doc）、设待删、建链接（0 改名）、用 POSIX 替换。
每次 move 是按句柄把 doc 改为 spare、other 改为 doc、spare 改为 other 的第 65 类状态，遇错停在那一步。
换好以后只留一个旧句柄。set、cancel 是第 13 类状态，未调用记零。replace 把 tmp 改名或添名为 doc，read 是旧句柄读到的首字母。
left 按 tmp、doc、other、spare 排，缺名记 -。两个名字都打开时哪步能改？改后占用和待删跟哪一项？按 POSIX 覆盖后旧句柄还能撤销待删吗？
真机题先交换再覆盖，不在调用中途抢时机。

## self-b-071（B177）

据微软 [Graphics.DrawPie](https://learn.microsoft.com/dotnet/api/system.drawing.graphics.drawpie)、[MS-EMFPLUS] 2.3.4 和 2.3.5.1，在真 Windows 空目录用 32、64 位 MinGW-w64 各跑一次[扇形和大图题](../../tools/nt-answers/gdipprintpie.c)。只用内存图。请带回系统版本、位数、完整输出和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintpie.c -lgdiplus -lgdi32 -o gdipprintpie.exe
gdipprintpie.exe > gdipprintpie.txt
echo %errorlevel%
~~~

- kind 0～3 依次填扇形、画弧、实线和虚线画扇形。pass=0 直接画，1 录成单格式再回放。right、down、diagonal 从中心向右、下和右下取点。零扫角有没有墨迹？整圈 DrawPie 在重合半径上有没有线？虚线从中心还是弧线起点开始数？45 度时斜边在哪儿？哪些直接画和回放的结果不同？
- kind 5、6 分别用实线和虚线。直接画扇形，另录一条弧。在枚举回放时照 2.3.4.2 和 2.3.4.12 把 4012 换成 4011，给回题目的起角和扫角，笔号和矩形照旧。replaced 是否为 1，play 是否成功？与 kind 2、3 录到的记录号、三条射线和墨点数是否相同？
- kind=4 录一张 512×512 的自制位图。按 [2.3.5](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/06811d6d-2727-42e2-b45e-6adecbeb0c14) 和 [2.3.5.1](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/978404e2-c994-4e60-bade-cb6ab78e7ffc)，通用头和分段对象图中 DataSize 的位置有歧义。words 从记录偏移 8 起列至多四个小端整数。4008 有没有分段？每段 flags、Size 和头两个数是什么？总长算不算各段的长度字段？末段清不清最高位？段间是否穿插别的记录？
## self-d-123（B141⑭）

Server 2025 的 [Rename/folder_over_file_3](../../tools/nt-answers/rename/windows-2025.tsv) 问了第 65 类标志 3 的目录盖文件。
[SV/other_open_name_covered](../../tools/nt-answers/two-files/save.windows-2025.txt) 问了另一个名字开着时用文件盖文件。
[folder-writer.c](../../tools/nt-answers/two-files/folder-writer.c) 把源换成空目录，分别问第 10 类、第 65 类和同一文件不同名字上的写句柄。
请在 NTFS 空目录分别用两种位数的 MinGW-w64 跑，带回系统版本、位数、原卷和退出码。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static folder-writer.c -lntdll -o folder-writer.exe
folder-writer.exe > folder-writer.txt
echo %errorlevel%
~~~

- 共 24 行。folder-writer/ 后四位依次是改法（0 为第 10 类替换，1、2 为第 65 类标志 1、3）、是否先加硬链接 other、打开哪个名写（0 不开，1 为 doc，2 为 other）、写在改名前还是后（0、1）。写入时把 o 改成 n，允许共享读写和删除。
- 第一列是改名的 NT 状态，io 为状态块和信息量，预填 55。write 为写入错误，0 表示没写或写成。left 按 src、doc、other 顺序列关完句柄后的结果，D 为目录，减号为没有，其余是文件首字节，问号须看退出码。
- 能否替换，原句柄还能写到哪个名字？尚未按组合修改 Windows 的答法。这份题无法观察 Mac 上移开旧稿再改名的中间步骤。

## self-b-072（B177）

微软 [EmfPlusBeginContainer](https://learn.microsoft.com/openspecs/windows_protocols/ms-emfplus/9d8d1b89-349e-42da-aa74-8a68a3401601) 说把第一框变为第二框，[Graphics::BeginContainer](https://learn.microsoft.com/windows/win32/api/gdiplusgraphics/nf-gdiplusgraphics-graphics-begincontainer%28constrectf__constrectf__unit%29) 说把源框变为目标框。请在真 Windows 空目录用两种位数的 MinGW-w64 跑[手写记录题](../../tools/nt-answers/gdipprintcontainer.c)，带回系统版本、位数、输出和退出码。只用内存图。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipprintcontainer.c -lgdiplus -lgdi32 -o gdipprintcontainer.exe
gdipprintcontainer.exe > gdipprintcontainer.txt
echo %errorlevel%
~~~

- pass=0 枚举并逐条回放，1 整图画。与 [064 的录制题](#self-b-064b236)分开，这里用 GdiComment 固定文件内两框的顺序。kind=0 的 4027 第一框是 (48,40,32,32)，第二框是 (32,32,16,16)，画 (36,36,8,8)。box 是有色区域左上和右下开区间。是 56,48,72,64、26,30,30,34，还是其他值？
- kind=1～5 走无参数容器。父层平移并裁剪。1 直接画，2 重置世界变换，3 重置裁剪，4 换成本层的裁剪，5 改父层页面比例为 2。对照微软 [Nested Graphics Containers](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-nested-graphics-containers-use)，父层变换、裁剪和页面比例各保留哪些？请保留 states、play、ink 和 box。
## self-a-057（B209）

微软 IsGUIThread 区分查询和转换。真机 window 的 thr_first_* 已核自己投第一条消息，firefox/xctl 的 gui_own_quiet、gui_own_gone 已核另一条没有队列、已经退出的线程。
[guithread.c](../../tools/nt-answers/guithread.c) 另问哪些调用使线程能接投递。请在同一桌面用普通账号，在仓库根的 cmd 各跑两种位数。pair 只起自己，不给其他程序投消息。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/guithread.c -luser32 -lgdi32 -o guithread-%a.exe && guithread-%a.exe > guithread-%a.txt && guithread-%a.exe pair >> guithread-%a.txt)
~~~

- quiet 不先查，query 连问两次，convert 直接转，guarded 查到没有才转。first 是头一次的答复（没记填 -1），last 是此步后的错误码，after 是再查。other 给 2 时呢？
- 主线程查 info、按宽窄两版各投一次（post，err 只记首次失败），试连再断（link）。工作线程再要求转换（again），看 QS_POSTMESSAGE 低位（new）、按次序取回几条（got）、顺序或内容错几条（extra）。退出后能否再查或投（都不行时 gone=1）？
- info 是工作线程先查自己，send 是先给主线程投一条（back 表示主线程拿到了），dc 建了又删内存 DC，metric 只取屏宽。这四种此时已有队列吗？逐项和 peek 对比。先核 H/calls 的 own_queue 和 P0553。
- pair 两个进程都不开窗口，子进程主线程先 PeekMessage 或 IsGUIThread(TRUE)。父进程能查到队列、投进去吗？exit 是子进程退出码，21 表示取不到原消息。两行和整卷一起回传，核 H/calls/abroad、H/peer。
## self-d-124（B141⑭）

Server 2025 的 [SV/writing_7_posix、other_open_name_covered](../../tools/nt-answers/two-files/save.windows-2025.txt)
分开问过旧句柄写入和另一个名字开着的情形。[cover-writer.c](../../tools/nt-answers/two-files/cover-writer.c)
合起来问，在 doc 或另名 other 打开可读写且共享读写删除的句柄，先删另名或先覆盖 doc，再从原句柄写入和读回。
请在一次性 NTFS 空目录中分别用两种位数的 MinGW-w64 编，带回版本、位数、原卷和退出码。

~~~bat
gcc -std=c11 -Wall -Wextra -Werror -O1 -static cover-writer.c -o cover-writer.exe -lntdll
cover-writer.exe > cover-writer.txt
echo %errorlevel%
~~~

- 共 24 行。cover-writer/ 后四位分别为改名或建硬链接（0、1，第 65、72 类）、普通或 POSIX 覆盖（0、1，标志 1、3）、开 doc 或 other（0、1）、不删 other 或在覆盖前、覆盖后删（0、1、2）。
- remove 是第 64 类标志 3 删 other 的状态，不删填 0，打不开填 ffffffff，关失败填 fffffffe。cover 为覆盖状态，write 为写 W 的错误码，read 为旧句柄读到的首字节。
- left 按 src、doc、other 列关完后的首字节。原件是 D，新稿是 S，减号为没有，问号表示读或清理失败。这些组合未改 Windows 答法。Mac 写者不经底座打开，竞写时的编号副本只在宿主题里检查。

## self-c-052（B208）

据微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)、MsiSetExternalUIW 和
[M10 keep 第一段](../../tools/milestones/install/keep.windows-2025.txt)，在能装每机器 x64 包的空白 Windows 快照里，
从仓库根用 MinGW-w64 编[普通文件题](../../tools/nt-answers/msipayload.c)。不要加底座的夹具宏。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools\nt-answers\msipayload.c -lmsi -ladvapi32 -lcabinet -lole32 -o msipayload-%a.exe
msipayload-x86_64.exe --isolated loose equal
~~~

两种位数各试 loose 和 cab，末项依次用 unchanged、zero、equal、tail、empty、busy、denied、readonly、commit。
每次只跑一组，收完输出和退出码就还原空白快照。程序不清理安装结果，已有同名目录或产品就退出。
请带回系统版本、调用者位数和原文。ready=1 才表示到达干预点。existing、alias、created、other 是与底座保护规则的比较，零也照录。
安装后从另一名等长改字、截空或留写柄，取消会拿回旧稿吗？只共享读写的读者能否挡住恢复？
只读硬链接在恢复后还只读吗？新文件和旧文件的处理、散件和压缩包的处理相同吗？

## self-a-058（B209）

微软 GetGuiResources、User Objects、GDI Objects。请在普通账号的独立 Windows 桌面用 MinGW-w64 的 cmd 从仓库根跑
[guiobjects.c](../../tools/nt-answers/guiobjects.c) 和 [cursoredges.c](../../tools/nt-answers/cursoredges.c) 的跳帧题。只操作自己的对象。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/guiobjects.c -luser32 -lgdi32 -o guiobjects-%a.exe && guiobjects-%a.exe > guiobjects-%a.txt && %a-w64-mingw32-gcc -O1 -static tools/nt-answers/cursoredges.c -luser32 -lgdi32 -lcomctl32 -o cursor-%a.exe && cursor-%a.exe --skip >> guiobjects-%a.txt)
~~~

- first 看第一回查到的 GDI 和 USER 数，err 是十六进制，调用前填 beef。数量为零时改不改？badflag 给 3、null 给空句柄、sync 只有同步权时分别报什么？
- peak 在两次查询间同时持有过 64 支笔、64 个菜单。销毁后才问，两个峰值都至少比起点高 64 吗？tree 把孙菜单摘下再销毁根，剩几个？thread 用只给有限查询权的本进程句柄和伪句柄分别看工作线程的画刷和菜单，是否相同？
- delta 是建好后减去建前，left 是释放后减去建前。重点看批量摆窗句柄、线程钩子、插入符、图标和光标。stock 取库存和系统颜色画刷后数量变吗？Ani/gdi 跳帧后两批各删 32 次有无余量？两卷核 P0554、N/gui、H/gdi。

## self-b-073（B236）

据微软 [Nested Graphics Containers](https://learn.microsoft.com/windows/win32/gdiplus/-gdiplus-nested-graphics-containers-use)，多层裁剪取交集。请在真 Windows 空目录用两种位数的 MinGW-w64 分别跑新版[裁剪题](../../tools/nt-answers/gdipclip.c)，带回版本、位数、退出码和完整输出。不加 --check。只用内存位图和内存 DC。

~~~bat
gcc -std=c11 -O1 -Wall -Wextra -Werror -static gdipclip.c -lgdiplus -lgdi32 -luser32 -o gdipclip.exe
gdipclip.exe > gdipclip.txt
echo %errorlevel%
~~~

- [062](#self-b-062b236) 原来的 reset=1 组保留绘制顺序，绿带预期已按交集重算。reset=2 是新题，draw=0 逐条回放，1 整页，2 直接画。m=0～5 是六种合并，6 重置，7 重置再排除。v 从 4 起用带框容器，越过孙层 Restore。请核对各路的 diff、visibility，以及跳层恢复会不会改变退栈后的蓝带。
- depth=9、17，dc=0 是位图，1 是内存 DC。末层刚进入时 GetClipBounds 的 local 是无限区域、上一层的矩形还是各层交集？GetVisibleClipBounds 的 visible 是否为 12,3,16,25？末层挖孔后平移两格，父层边界是否还在原处？请保留完整输出，尤其是两种画布不同的行。
- ellipse 用兼容位图先画完整椭圆，再分层裁剪重画。两层交集外有没有颜色或透明度残留？
## self-d-125（B141⑧）

据 [Swap/open](../../tools/nt-answers/swap/windows-2025.tsv) 和 [NtCreateFile/overwrite_empties](../../tools/nt-answers/windows/windows-2025.tsv)，
[overwrite-name.c](../../tools/nt-answers/two-files/overwrite-name.c) 先拿 slot 目录句柄，把目录改名为 saved，再建 slot。
按上层句柄给 slot\doc 和按原目录句柄给 doc，截短哪一个？加关时删除或两名其实是同一文件时怎样？
请在一次性 NTFS 空目录中分别用 32、64 位 MinGW-w64 跑，带回版本、位数、原卷和退出码。

~~~bat
gcc -std=c11 -Wall -Wextra -Werror -O1 -static overwrite-name.c -o overwrite-name.exe -lntdll
overwrite-name.exe > overwrite-name.txt
echo %errorlevel%
~~~

- 共 24 行。题号四位依次为上层或原目录句柄（0、1）、不同文件或硬链接（0、1）、覆盖方式（4、5、0 即 FILE_OVERWRITE、FILE_OVERWRITE_IF、FILE_SUPERSEDE）、关时删除（0、1）。
- move 是改目录名的错误码，非零不继续覆盖。status 是 NtCreateFile 的状态，成功另列 info。关完后 slot 和 saved 各列 doc 的首字节，A 为原稿，B 为换入稿，0 为空，减号为缺名，问号为读失败。
- 只问程序能排定的顺序。Mac 端在打开和截短之间改名的时机见[实盘回放](overwrite-name.md)，真机题无法控制这一段。

## self-b-074（B177）

据微软 Graphics::DrawString、StringFormatFlags、StringAlignment，[gdiplabel.c](../../tools/nt-answers/gdiplabel.c) 新增 --paper。只在内存位图画字，不连接打印机。在真 Windows 仓库根的 cmd 跑下列命令，保留系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdiplabel.c -lgdiplus -lgdi32 -o label-%a.exe && label-%a.exe --paper > label-%a.txt)
~~~

- 32 像素通用无衬线字体，每例九种对齐。label=0～5 的墨迹上界、行数、两行之间的空白各是多少？rows 数互相隔开的墨迹带，box 右下界不含末点。请特别核对 3 的不换行截断和 4 的整行限制。
- label=6～8 的宽高同时或单独为零时，是否仍画字？对齐是否生效？9 的 NoClip 在短框下有多少点出框，10、11 是否因计入尾空格而左右移动？零尺寸框暂未接。省略格式对象的编号仍见[录制题](#self-b-060b236)。
## self-a-059（B221）

接 [gap-a 的 framefollow](#gap-ab221)。真机 MovePaint/clean_calc100_taller 的 b.nc 给出子窗与外框的距离，
但整块涂同一种颜色，看不出保留的像素从哪里搬来。按微软 WM_NCCALCSIZE、NCCALCSIZE_PARAMS 和 SetWindowPos，
[framefollow.c](../../tools/nt-answers/framefollow.c) 保留无参数的 24 行，加 again 在 (80,60) 标一点，连续两次只加宽。
请在真 Windows 普通桌面 100% 缩放、不遮住窗口，用 MinGW-w64 的 cmd 从仓库根跑。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/framefollow.c -luser32 -lgdi32 -o follow-%a.exe && follow-%a.exe > follow-%a.txt && follow-%a.exe again >> follow-%a.txt)
~~~

- Follow 的 calc 是默认过程返回后的三个矩形。对照 screen、relative、pending，看不挪、边改边挪，子窗各从哪儿算。
- Again/0 答 WVR_VREDRAW。底座 mark 先到 (77,57) 再到 (74,54)，relative 从 (10,10) 到 (7,7) 再到 (4,4)。真机也连续移动吗？owed 为父窗更新区类型和外框，points 依次问 (10,10)、(192,10)、(10,152) 是否在内。
- 1～3 分别带 SWP_FRAMECHANGED、SWP_NOCOPYBITS、SWP_NOREDRAW。4、5 把目标矩形向右下挪 (4,2)，分别答 WVR_VREDRAW、WVR_VALIDRECTS。6 改客户区左边，7 镜像，8 事先欠一角。哪些改变落点或欠画区？核 H/calls 的 prepare_place、settle 和 H/calls/paint/carry。
## self-d-126（B141⑧）

据 Server 2025 的 [Linkroot/whole_delete_file_link、below_delete_mid](../../tools/nt-answers/linkroot/windows-2025.tsv) 和 [NtCreateFile/overwrite_empties](../../tools/nt-answers/windows/windows-2025.tsv)。
[redirect.c](../../tools/nt-answers/two-files/redirect.c) 从 via 读到 A 后关闭，换成指向 B 的链接。再次打开时清空、关时删或两者都做，各动了哪一项？若 A、B 是同一文件的两个名字，关完还剩哪个？
只问两次打开之间换链接的顺序。Mac 端[打开中途换链接](redirect.md)由宿主测试控制，不能从真机题推断中途哪一步生效。

请在已能以普通用户身份建符号链接的一次性 NTFS 空目录，用 32、64 位 MinGW-w64 分别运行。建不了时只记错误，不更改系统设置。带回系统版本、位数、输出和退出码。

~~~bat
gcc -std=c11 -Wall -Wextra -Werror -O1 -static redirect.c -o redirect.exe -lntdll
redirect.exe > redirect.txt
echo %errorlevel%
~~~

- 共 24 行。五位依次是整路径或目录句柄（0、1）、文件链接或上层目录链接（0、1）、独立文件或硬链接（0、1）、FILE_OVERWRITE 或 FILE_OPEN（4、1）、是否关时删（0、1）。
- status 是 NtCreateFile 状态，成功时 info 是完成信息。A、B 列首字节，0 表示空文件，减号表示缺名，问号表示读失败。link 为 1 表示 via 仍是重解析点。

## self-a-060（B221）

[lines.c](../../tools/nt-answers/edit/lines.c) 原卷 0、1、4、21、55、75、78 问了折行后的行首。
加 edges 固定 Courier New，拆开换标点、空格、制表符和段尾。请在真 Windows 普通桌面 100% 缩放，用 MinGW-w64 的 cmd 从仓库根跑。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/edit/lines.c -lgdi32 -o lines-%a.exe && lines-%a.exe edges > edges-%a.txt)
~~~

每行 Edge/v版号_样本号_w宽度，后面逐行列 EM_LINEINDEX、EM_LINELENGTH 和 EM_GETLINE 的返回值，格式为「行首:行长/取到的字数」。
- 0～9 在换行或回车旁只换一个字。斜线、连字符和叹号对两边折点影响一样吗？换行在开头和中间各算几个字？
- 10～17 比较制表符与空格。第五版的 10 宽 17 时底座答 `0:4/4 4:0/0 7:1/1`，段尾占一空行。换成硬换行或刚好够宽时，空行和行长各怎样变？
- 18～21 问单独回车后接一字再遇段尾，以及连续换行。两版是否都能按行长取全？回查 0555 的 EDIT_WrapAt 和 EDIT_FitLine。未有真机答案，补题不计分。

## self-b-075（B177）

据微软 GradientFill、EnumEnhMetaFile、PlayEnhMetaFileRecord，[printmesh.c](../../tools/nt-answers/printmesh.c) 只用内存 DC。请在真 Windows 仓库根的 cmd 用两种位数的 MinGW-w64 跑，保留版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printmesh.c -lgdi32 -o mesh-%a.exe && mesh-%a.exe > mesh-%a.txt)
~~~

- 前半组 ink、edge、mid 来自直接画，后半组来自只重放 EMR_GRADIENTFILL。请核 records、size、played。rgb 和 alpha 分别数两种画法颜色和最高字节不同的点。直接画能否和单条重放逐点一致？
- kind=0 是沿对角线接合的两片，edge 取顶点、公共边左邻和公共边。1 是同一片异色重叠，2 是第二片两点相同，3 是原片反向，4 是一个顶点在纸外。reverse=1 对调两片。请核异色重叠的先后、退化片的状态以及首点分量低八位参与插值的结果。PDF 没有沿用 DIB 的最高字节作透明度。

## self-b-076（B177）

据微软 ScaleWindowExtEx、ScaleViewportExtEx 和 EnumEnhMetaFile，[printmap.c](../../tools/nt-answers/printmap.c) 接 Window/dc_map_7、8，只用内存 DC、内存 EMF。请在真 Windows 仓库根的 cmd 跑两种位数，带回版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printmap.c -lgdi32 -o map-%a.exe && map-%a.exe > map-%a.txt)
~~~

- Map/模式_缩放视口_题号。0、1 比较正负比例，8 从原模式换到 MM_ANISOTROPIC 再缩放。请核两个 DC 的旧范围、结果范围和点 (100,200)，等比修正何时写回？录下的是改范围还是乘除记录？
- 2、3 会把横向范围除到不足一格，4、5 的分母或分子为零，6 的积越界，7 宽乘后再除回原值。请核 scale 的返回值和末错、old 和两端范围，再看失败时 EMF 里有没有 31 或 32。缺少真机依据的零结果、溢出目前拒绝出页。
## self-a-061（B209）

真机 [Events/errors](../../tools/nt-answers/events/windows-2025.tsv) 的名称变化在撤订后答 0，[Window/we_kinds](../../tools/nt-answers/window/windows-2025.tsv) 有订阅时答 1，最后问 0x7777 也答 1。
请在没有其他无障碍监听程序的隔离 Windows 桌面，从仓库根用 MinGW-w64 的 cmd 跑 [eventquery.c](../../tools/nt-answers/eventquery.c)，保留两种位数的结果。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/eventquery.c -luser32 -o query-%a.exe && query-%a.exe > query-%a.txt && query-%a.exe pair >> query-%a.txt)
~~~

- empty、both、one、gone 各列为事件号、是否装着、错误码。范围 800b～800e 加单个 800c，先卸范围。两侧相邻号 800a、800f 会不会也答真？7777 何时答假？
- inside 在本线程回调里查、卸、再查。撤订是否马上可见？worker 在线程等待时查，exit 在线程退出后查，退出后是否仍有订阅？
- pair 由父进程异步听九种事件，子进程查到有人听才报，孩子号从 501 递增。child 是退出码（9 表示有事件查不到订阅），received 是收到的件数，wrong 计类型或顺序有差。请一并记录有无其他桌面监听程序。
## self-c-055（B208）

据微软 [Shortcut Table](https://learn.microsoft.com/windows/win32/msi/shortcut-table)、[Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation)
和 [M10 静默装卸](../../tools/milestones/install/msi-silent.windows-2025.txt)，请在能装每机器 x64 包的空白 Windows 快照里，
从仓库根用 MinGW-w64 编[快捷方式题](../../tools/nt-answers/msilink.c)。不加底座夹具宏。每次只跑一组，保存输出、退出码后还原快照。

~~~bat
for %a in (x86_64 i686) do %a-w64-mingw32-gcc -O1 -static tools\nt-answers\msilink.c -lmsi -ladvapi32 -lole32 -luuid -o msilink-%a.exe
msilink-x86_64.exe --isolated equal
~~~

两种位数末项依次换成 unchanged、reader、equal、empty、busy、swap、commit、locked、disabled。
只在安装目录写快捷方式，不执行。请带回系统版本、位数和原文。ready 表示干预是否完成，existing、created、alias、control 和底座的保稿规则比较，零也保留。
安装后经另一名等长改参数、截空或留写柄，取消会恢复安装前的文件、删除新文件吗？同内容换件呢？
写前就不共享删除，原稿是否会被改写？禁用回滚后提交和普通提交是否一样？

## self-a-062（B139）

真机 events.c 的 notify_at_once_thread、notify_later_thread 能看出低字代报时有没有送到，没记回调收到的窗口号。
在一次性 Windows 桌面用 MinGW-w64 的 cmd 逐个跑[补题](../../tools/nt-answers/eventowner.c)，不要操作其他窗口。只用异步订阅，不写原始句柄或进程号。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/eventowner.c -luser32 -o owner-%a.exe && owner-%a.exe > owner-%a.txt)
~~~

- full、low、high 依次给完整句柄、低字、改过高字的句柄。low 两种位数都和原卷一样吗？回调给的是原窗口的完整句柄还是低字？
- close 报低字，取消息前销毁，gone 再报一次。各收到几件？回调的线程号还和原窗口相同吗？
- desktop、desktop_low 给桌面和它的低字。只订阅本进程、桌面进程和全部的各收几件？thread 是否和 GetWindowThreadProcessId 相同？
- 另留 Events/top_state 的次序问题。原卷 hide 没报桌面换序，gone 在前台变化和焦点之间报。待分开核对置顶、最小化还原和弹窗归属，本轮没改自动换序通知。

## self-b-077（B177）

据微软 ExtCreatePen、SetBkMode、WidenPath 和 PlayEnhMetaFile，[printdash.c](../../tools/nt-answers/printdash.c) 接 Window/extpen_draw_user、dc_path_widen_3。只用内存位图和内存 EMF。请在真 Windows 仓库根的 cmd 跑两种位数，带回版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printdash.c -lgdi32 -o dash-%a.exe && dash-%a.exe > dash-%a.txt)
~~~

- Dash/几何笔_题号_加宽。0 是原题的 3、1。1 和 4 是奇数项，2 和 3 含零。能否建笔，两轮交界是画还是空，是否跳过零，录下的表是否改变？奇数项和含零表暂不接。
- 5～7 是点线和两种点划线。宽 4、平头的几何笔遇上第 20 点换段会重起吗？看两次 widen 返回、是否录下 WidenPath、直接画和回放的两行。# 为黑，r 为红色背景，点为白，问号为其他颜色。连同 frame 核对贴回的比例。

## self-b-078（B177）

据微软 StretchBlt、StretchDIBits、SetStretchBltMode、EnumEnhMetaFile 和 PlayEnhMetaFileRecord，[printstretch.c](../../tools/nt-answers/printstretch.c) 接 Window/stretch_mirror、stretch_halftone。只画内存 DC，录到内存 EMF。请在真 Windows 仓库根的 cmd 跑两种位数，带回版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printstretch.c -lgdi32 -o stretch-%a.exe && stretch-%a.exe > stretch-%a.txt)
~~~

- Stretch/来源_方式_题号。来源 0 是 StretchBlt，1 是 StretchDIBits。两者都用从上往下的同一张 8×4 图。direct、record 给返回值，blt 或 dib 给实际存下的来源和目标。只重放方式、画刷原点和位图记录，play 给枚举结果。斜线起一行，白色是点，其余为 COLORREF。录制是否会先裁掉越界部分或把负宽高摆正？
- 0、1 在方式 4 下非整倍缩小。像素和整倍的平均有多大差别，回放与直接画是否一致？2～5 两轴反向，6、7 两侧出界。核对从下边量的 y、翻转前后合点顺序和裁掉的目标长度。未推断非整倍半色调滤波核。
## self-a-063（B209）

微软 RegisterTouchWindow、IsTouchWindow、UnregisterTouchWindow 给了登记和查询的用法。现有 pointers.c 只问了另一组指针接口。
在没有触屏的一次性 Windows 桌面，用 MinGW-w64 的 cmd 跑[触控登记题](../../tools/nt-answers/touchwindow.c)。不需要碰鼠标或触屏。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/touchwindow.c -luser32 -o touch-%a.exe && touch-%a.exe > touch-%a.txt && touch-%a.exe pair >> touch-%a.txt)
~~~

- 新窗、撤销过的、已销毁和空窗口上，查不到登记会不会改原值 222？接着撤销答什么，错误码是否还是 777？
- 登记 0、1、2、3 再改回 0，父窗和子窗各读到什么？工作线程能否查同一进程的窗口，改、撤各报什么错？0x4000 是否拒收？
- pair 在父进程登记两位，子进程核对窗口所属进程后只查。reader 是查到的标志加十，9 表示没登记，8 表示两次查询不一致或改了相邻格。两种位数都答 13 吗？

## self-b-079（B177）

据微软 SelectPalette、SetPaletteEntries、ResizePalette、CreateDIBPatternBrushPt、EnumEnhMetaFile 和 PlayEnhMetaFileRecord，[printpalette.c](../../tools/nt-answers/printpalette.c) 接 Palette 和 PalUse。只用内存 DC 和内存 EMF。在真 Windows 仓库根的 cmd 跑两种位数，带回系统版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printpalette.c -lgdi32 -o palette-%a.exe && palette-%a.exe > palette-%a.txt)
~~~

- PrintPalette/操作_录制。操作 0 换默认表，1 改第 3 项，2 缩到两项。各画四列，依次是改前、SaveDC 后改动、RestoreDC 后。录制 0 直接画，1 枚举内存 EMF 并逐条回放。斜线起一行，依次是实色画刷、图案画刷、StretchDIBits、SetPixelV，数值为 COLORREF。
- draw 和 play 之间打印记录类型。39 括号内是画刷号和颜色，94 是画刷号、用法和表头字节数，81 是用法和表头字节数，15 是颜色。记录里保留索引还是转成了 RGB？改变已经选入的表时，有没有 50、51，直接画和回放的最后八列是否相同？若录制阶段已转色，不据此推断手写记录的回放规则。
## self-a-064（B139）

微软 GetGUIThreadInfo、GUITHREADINFO 说明各位和窗口字段的含义。进出菜单、开始和结束移动时，哪条消息里能看到哪一位？
在一次性 Windows 桌面，用带 MinGW-w64 的 cmd 在仓库根跑[菜单和移动题](../../tools/nt-answers/guimode.c)，不要操作键鼠或切换前台。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/guimode.c -luser32 -o mode-%a.exe && mode-%a.exe > mode-%a.txt && mode-%a.exe pair > pair-%a.txt)
~~~

- 每列是十六进制 flags / 菜单主人 / 移动或调整大小的窗口。0 为空，1 为题中主窗，2 为其他。依次是主线程查自己、旁线程查主线程、旁线程查自己。无参数且主窗在前台时，末列另用线程号 0 查。
- cascade 从菜单栏进下拉菜单再退回、caption 在标题栏打开系统菜单，GUI_POPUPMENUMODE、GUI_SYSTEMMENUMODE 分别在哪几行置位？和 popup、quiet 的 WM_MENUSELECT 比，哪几种组合相同？gone 在选中时销毁，销毁前后分别读到什么？
- commit、cancel、grow、restore 在 changed、enterMove、exitMove 时分别还能查到窗口吗？nested 在 WM_MOVING 里再发 SC_SIZE，能否进第二轮？回到外层时 back 答什么？
- pair 只看稳定段。移动和弹普通菜单时另起本题子进程查同一线程。退出码 17 为启动失败，18 为子进程未交回相同读数。请保留两种位数的输出和退出码。

## self-d-130（B141⑭）

据 Server 2025 的 SV/own_on_close_link_over、own_open_deleted_other_moved_in 和 dispose2_link_a，
[close-name.c](../../tools/nt-answers/two-files/close-name.c) 只问用句柄设删除和覆盖的先后，不模拟 Mac 的临时名。
请把这一份复制到真 Windows 的 NTFS 空目录，在该目录的 cmd 跑，带回系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static close-name.c -lntdll -o close-%a.exe && close-%a.exe > close-%a.txt && echo %a OK)
~~~

- close-name/ 后四位依次是删除方式（0 打开即带关时删、1 第 64 类标志 1、2 标志 3）、next 是否为 doc 的硬链接、第 65 类改名是否带 POSIX、打开 doc 时除 DELETE 和 SYNCHRONIZE 外是否多要读属性。
- next 在开 doc 前已打开。开、设删除、改名各答什么状态？先关 next 再关 doc，原名上是哪一份？最后两项依次看 doc、next，横线表示不存在，D 和 N 是原稿和新稿，数字是剩下的链接数。两种权限答法一样吗？

## self-b-080（B177）

据微软 ExtTextOutW、GetGlyphIndicesW、SetTextAlign 和 [Window/text_out_align](../../tools/nt-answers/window/windows-2025.tsv)，[printglyph.c](../../tools/nt-answers/printglyph.c) 只用内存位图和内存 EMF。在真 Windows 仓库根的 cmd 跑两种位数，带回系统版本、输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printglyph.c -lgdi32 -o glyph-%a.exe && glyph-%a.exe > glyph-%a.txt)
~~~

- PrintGlyph/对齐_字距_字形号_录制，共 48 行。对齐 0、1、2 分别靠左、居中、靠右，都带 TA_BASELINE 和 TA_UPDATECP，起点 (150,150)。字距 0 不给表，1 横移合计 109，2、3 加 ETO_PDY，末项纵移分别是 0 和 17。末两组是红底和黑字各自的点数与包围框，含右、下边。
- 相同字体下，原文 HIH 和字形号的落点、背景、当前位置 cp 是否相同？居中时 cp 在哪里，最后一项纵移是否改变它？上下错行时红底是一整块还是逐字挪？
- 录制 1 的 emf 依次是参考点、十六进制选项、字距表偏移和表项。未给字距时有无补表？录制与回放各自的 cp 和直接画有什么不同？只凭录制结果不推定手写流的行为。
## self-a-065（B139）

微软 WM_CANCELMODE 说明 DefWindowProc 取消菜单，真机 Window/ended_again_cancel 记录了关闭次序。
[菜单取消题](../../tools/nt-answers/menucancel.c)补问在同步事件、选中、助记键和自绘里取消。
在一次性 Windows 桌面用带 MinGW-w64 的 cmd 从仓库根运行，不切前台、不操作键鼠。请带回两种位数的输出和系统版本。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\menucancel.c -luser32 -o cancel-%a.exe && cancel-%a.exe > cancel-%a.txt)
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\events.c -lgdi32 -luser32 -o events-%a.exe && events-%a.exe menu > menu-%a.txt && events-%a.exe order > order-%a.txt)
~~~

- C、M 是捕获、菜单开始，小写表示结束，R 是桌面客户区换序。只打开菜单栏、再展开子菜单，各报几个 R？
  在 C 里取消还报 M 或 m 吗？换序时撤订或销毁主人，TrackPopupMenuEx 答什么？act 表示动过手，exits 是退出次数。
- 在 WM_MENUCHAR 里取消后仍答 MNC_EXECUTE，或在 WM_MENUSELECT、选中项的 WM_DRAWITEM 中取消，退出后还有菜单消息（late）或命令（cmd、ret）吗？
  bar_draw_first 和 bar_draw 分别在其他组前后，后一次还能收到选中通知吗？
- [events.c](../../tools/nt-answers/events.c) 的 order 重做 top、top_state。方括号从前往后列主窗 t、另一个窗口 o，+ 表示 o 置顶。
  最小化、还原、隐藏各自是否保留置顶？桌面换序通知和实际换序能否一一对应？请保留 popup 和 gone。

## self-b-081（B177）

据微软 BeginPath、ExtTextOutW、GetPath、EnumEnhMetaFile、PlayEnhMetaFileRecord 和 [Window/path_text_*](../../tools/nt-answers/window/windows-2025.tsv)，[printoutline.c](../../tools/nt-answers/printoutline.c) 用内存 DC 和 EMF 问错行文字进入路径后怎么填。真 Windows 仓库根的 cmd 运行，带回系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printoutline.c -lgdi32 -o outline-%a.exe && outline-%a.exe > outline-%a.txt)
~~~

- PrintOutline/矩形标志_背景模式_填充规则_字形号_录制，共 64 行。选 Arial，OIO 带 ETO_PDY 和 TA_UPDATECP。矩形标志 0、2、4、6 分别为无、涂底、裁剪、两者都有。背景 1 透明、2 不透明。规则 1 奇偶、2 非零环绕。
- path 是点数、子路径数、点和类型的校验值，cp 是取笔尖是否成功和坐标。录制时 text 是选项、字符数、字距表偏移，第二份 path 和 cp 取在逐条回放 EndPath 后。若没有文字记录，录制端是否已把字改成轮廓？
- 裁剪后空路径的 cp 是否仍向前走，末项纵移 9 是否保留？换环绕规则时字格与指定矩形交叠处能否抵消？ink 依次为黑、红、蓝点数，可查是否提前落墨。原文和字形号、直接与回放分别比较。
## self-a-066（B139）

据微软 BN_CLICKED、BM_CLICK、WM_CAPTURECHANGED 和真机 Events/button。请在一次性 Windows 桌面，仓库根的 MinGW-w64 cmd 里分别跑两种位数，保留完整输出。题只操作本进程，运行时不要点鼠标、按键。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\buttonpress.c -luser32 -o press-%a.exe && press-%a.exe > press-%a.txt)
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\events.c -lgdi32 -luser32 -o events-%a.exe && events-%a.exe button > button-%a.txt)
~~~

- [buttonpress.c](../../tools/nt-answers/buttonpress.c) 的 v5、v6 分别用普通和第六版控件。0、3、6、9 是普通按钮、自动复选、自动三态和自动单选，12 是分拆按钮。
  直接 BM_CLICK、鼠标、空格三条路，禁用发生在开始前、获焦、按下、弹起、换勾、释放捕获时，cmd 和 BM_GETSTATE 的 state 各是多少？有无根本进不了的回调（act=0）？
- replace 在回调里销毁按钮，重建同号按钮并交给它捕获。transfer 保留旧窗，交给另一扇窗捕获。新窗还抓着鼠标吗（lost=0）？旧窗是否继续换勾或发命令？第六版分拆按钮下拉通知中重建，松开后怎样？
- Highlight 的 0、1 是普通换焦，2、3 只隐藏，4、5 销毁。奇数先给 BM_SETSTATE(TRUE)。各有几次客户区状态事件，高亮位还在吗？与 [events.c](../../tools/nt-answers/events.c) 的 gone 对照，BS_NOTIFY 和第六版是否不同？
  failed 是底座回归检查的合计，真机请保留逐组结果，即使非零也不要删行。

## self-b-082（B177）

据微软 Graphics::DrawDriverString、DriverStringOptions 和 [MS-EMFPLUS] EmfPlusDrawDriverString，[gdipdriver.c](../../tools/nt-answers/gdipdriver.c) 在内存 DC 录单格式 EMF+，同样的字另画到透明位图。真 Windows 仓库根的 cmd 运行，带回系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipdriver.c -lgdiplus -lgdi32 -o driver-%a.exe && driver-%a.exe > driver-%a.txt)
~~~

- Driver/0、1 为 HIH 和 HIHI，基线原点依次在 (64,100)、(164,146)、(128,84)、(90,176)。record 从记录头开始列整条十六进制。奇数个字时坐标从哪个字节起？DataSize 是否包括末尾两字节？seen 为 0 时请也留原行。
- 2 另给含错切和平移的字形矩阵，3 加竖排，4 只用首点和自动推进，5 限制亚像素。矩阵是否也改变基线原点？竖排和自动推进时是否改写标志、位置表及字形号？6 的 A 后跟一对代理码元，记录是两个点还是三个？
- direct、draw 分别是直接绘图和录制的返回值。ink 和 box 统计直接画时有透明度的点数和左上、右下开区间。底座 PDF 暂不接 2～6，另见[离线对照](print-driver.md)。
## self-a-067（B139）

据微软 WM_CAPTURECHANGED、WM_CANCELMODE、WM_ENTERSIZEMOVE、WM_EXITSIZEMOVE 和真机 Window/capture_switch、Events/loop_move、KeyDrag。
请在一次性 Windows 桌面的仓库根用 MinGW-w64 的 cmd 跑两种位数，保留原始输出和当时的缩放、拖动时是否显示窗口内容。运行时不用动鼠标或按键。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\dragcancel.c -luser32 -o drag-%a.exe && drag-%a.exe > drag-%a.txt)
~~~

[dragcancel.c](../../tools/nt-answers/dragcancel.c) 只给本线程投两次向右和一次回车。星号是干预点，P 是原持有者收到 WM_CAPTURECHANGED 且指向目标，h 是目标收到同一消息，
L 是问大小，E、X 是进出循环，A 是投给另一扇窗口的 WM_APP，S 是移动或调整大小，D 是 WM_NCDESTROY。M、m 和 C、c 是同步钩子里的拖动和捕获开始、结束。

- previous 先让另一扇窗口抓鼠标。移窗和改大小时 P、h、L 各有几次，收到第一条时能否取消？limit 在问大小时交出捕获，是否再进循环？
- cancel 发 WM_CANCELMODE，drop 直接放开，give 给另一扇，again 又转回原窗。cap 为 0、1、2 分别表示无人、原窗、另一扇。交出后最终谁抓着，keys 还剩几条，steps 走了几步？
- step、second 在第一、二次问矩形时中断，dx 是右边变化的像素，查不到记 -1。和开头的 plain 比，哪一步落地了？start、enter、capture 中断后还报哪几件，destroy 返回后是否仍有事件（late）？
  busy 看退出后线程的移动状态。failed 只是底座的回归约束，真机即使不同也请保留。

## self-b-083（B177）

据微软 Graphics::DrawString、DrawDriverString 和 [MS-EMFPLUS] 的 BrushId，[gdipdriver.c](../../tools/nt-answers/gdipdriver.c) 的 --brush 在透明内存图直接画，同时录制单格式 EMF+。真 Windows 仓库根用 cmd 运行，带回版本、位数、原始输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipdriver.c -lgdiplus -lgdi32 -o brush-%a.exe && brush-%a.exe --brush > brush-%a.txt)
~~~

- Brush/1 用三点横向镜像渐变，Brush/2 用 8×8 红蓝格纹理，两者透明度均为 128。Driver/0 是 DrawString 的两行 BOO、HIH，忽略 opts。1 和 2 都用 DrawDriverString 查字符表，1 的 HIHI 分开，2 的 HIH 三个基线原点全在 (64,100)。分开和重叠时 maxAlpha 各是多少？重叠处是否重复叠色？
- direct、draw 分别是直接画和录制的返回值。record 列整条文字记录，seen 是条数。两个入口是否都录成引用画刷号的文字？若 seen=0，仍保留原行。--brush-emf 供[本地 PDF 复测](print-text-brush.md)，不必在真机传整页文件。
## self-a-068（B221）

据微软 SCROLLINFO、WM_HSCROLL、WM_VSCROLL、GetScrollInfo 和真机 Window/ba_v_thumb_click、ba_drag、ba_ctl_drag。
在一次性 Windows 桌面的仓库根用 MinGW-w64 的 cmd 跑[滚动条题](../../tools/nt-answers/scrolltrack.c)。不要移动鼠标，保留系统版本、缩放、退出码和原始输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\scrolltrack.c -luser32 -o scroll-%a.exe && scroll-%a.exe > scroll-%a.txt)
~~~

- w 是窗口自带的条，c 是独立控件，h、v 是方向。只给本线程投消息。没实按时 Windows 是否进入拖动循环，收到几次 SB_THUMBTRACK（count）、SB_ENDSCROLL（end）？查不到条或没法把窗口摆到指定位置时请留退出码 4、7。
- 第一位 1 表示每次 SB_THUMBTRACK 里都用 SetScrollPos 写回原来的正文位置。紧接着读 nTrackPos（write）、收到 SB_THUMBPOSITION 时读（release）、返回以后读（outside），分别是正文位置还是最后一次拖到的位置？
- 第二位 0～3 表示短条、长条、跨零、INT_MIN 到 INT_MAX。连续正拖 32、反拖 32、原地松开，后两次的第一次读数（first）取哪里？原地松开时是否因像素取整多报一次？旧大小结构带 SIF_TRACKPOS 怎么答？
- Page 把 0 到 INT_MAX 整段当一页。系统接受这样的页和第 3 组范围吗？failed 只是底座回归约束，真机不一致也请保留。

## self-b-084（B177）

据微软 [MS-EMFPLUS] 的 EmfPlusBitmap、DrawImage、DrawImagePoints 和 [wic2 取色答卷](../../tools/nt-answers/wic2/windows-2025.tsv)，[gdipembed.c](../../tools/nt-answers/gdipembed.c) 的 --packed 用 GdiComment 放入单格式图，直接绘制的参照图用同一批真机 BGRA 色值。真 Windows 仓库根用 cmd 跑，保留版本、位数、原始输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/gdipembed.c -lgdiplus -lgdi32 -o embed-%a.exe && embed-%a.exe --packed > packed-%a.txt)
~~~

- Packed/21005、21006、61007 分别是 RGB555、RGB565、ARGB1555。每行 12 点，正行距 28。draw=0 是逐条 PlayRecord，draw=1 是画整张图。Windows 是否都接收，是否都和直接画 ARGB 的结果一致？保留失败时的 status、seen、play、ink、diff。
- rect、rect16、points、points16、relative 依次用浮点框、短整数框、浮点三点、短整数三点、相对三点。v 的低四位依次表示带属性、取子图、左边越界（三点还错切）、放大一倍。浮点题带 0.75 的纵向位移。哪类图的透明边缘或取样有差异？--packed-emf 仅供[本地复测](print-packed.md)，不用传原页。
## self-a-069（B221）

真 Windows 2025 的 [Mix/78、161、175](../../tools/nt-answers/repaint/windows-2025.tsv) 只在最后一次摆窗后问 GetUpdateRgn。
请在一次性 Windows 桌面上从仓库根跑[隐藏重画题](../../tools/nt-answers/hidepaint.c)，保留系统版本、位数、退出码和原始输出。用带 MinGW-w64 的 cmd。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\hidepaint.c -lgdi32 -luser32 -o hidepaint-%a.exe && hidepaint-%a.exe > hidepaint-%a.txt)
~~~

- still、move、size、show、batch 分别是原地藏、挪着藏、改大小时藏、ShowWindow 和成批摆窗。第一位是外层裁子窗、中层裁子窗、内层裁兄弟的位图，第二位 0 是整支重画，1 是两处各欠一角。owe 依次记中层、内层、最深层，side 是外面的兄弟。每位 1 表示区域非空，2 表示矩形非空，两者都有是 3。什么时候归零？
- during 是外层擦背景时最深层的欠画和能否取到这支的 WM_PAINT，没进回调是 -1,-1。inside 先只消掉外层的更新区，再连取最多八条，不派发。此时拿得到几条？posted 预先投了带参数的 WM_PAINT，隐藏返回后能否按原参数取回？
- redraw 用 WM_SETREDRAW 关了再开，keep 在 WM_WINDOWPOSCHANGING 去掉隐藏标志。返回后还有 queue 吗？最深层重显前收到几次 WM_PAINT（hidden），重显后欠多少（back）、画几次（painted）？failed 只作底座回归提示。

## self-b-085（B177）

据微软 SetBrushOrgEx、PatBlt、SetWorldTransform 和 [Window/dibdraw_tile_*](../../tools/nt-answers/window/windows-2025.tsv)，[printbrush.c](../../tools/nt-answers/printbrush.c) 接着问图案画刷的录制和变换。只用内存位图、内存 EMF，不打开打印机。请在真 Windows 的仓库根目录用 MinGW-w64 的 cmd 跑，带回版本、位数、退出码和输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printbrush.c -lgdi32 -o brush-%a.exe && brush-%a.exe)
~~~

- PrintBrush 的四个编号依次是 3×3 DIB 或透明十字线、原大或放大或错切带小数平移或镜像、PATCOPY 或 PATINVERT 或矩形、直画或逐条回放。原点 (7,5)，剪去 (4,3) 到 (9,8) 的孔。13 后的括号是录下的画刷原点，76 后的是光栅操作。哪些记录会改写？回放与直画的落点是否相同？
- 每行一个斜杠，点为白底，1～9 为图案号，异或的结果已反色读回。整块在原点左边和横跨原点的可见段分别从哪格开始？错切时从哪一列重新取余？透明十字线做异或时空隙还留白吗？
- 43 后依次是矩形的左、上、右、下坐标。空笔矩形在记录里先减去右下的一点吗？Window/sh_hatch 的 tnull 直接画 12×10 矩形，实际只填 11×9。按原坐标手写 EMR_RECTANGLE，本地右下边多出 5 个黑点。还需核对直画、录制和回放三处。
## self-a-070（B221）

真 Windows 2025 的 [repaint.c](../../tools/nt-answers/repaint.c) 的 Mix/15、174、186、187、203、230 只有最后的欠画位图和错色点数。
请在隔离的 Windows 桌面从仓库根用 MinGW-w64 的 cmd 跑[分区题](../../tools/nt-answers/sharepaint.c)，保留系统版本、位数、退出码和完整输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\sharepaint.c -lgdi32 -luser32 -o sharepaint-%a.exe && sharepaint-%a.exe > sharepaint-%a.txt)
~~~

- P 是外窗，F 在前，R 在后，I 是 F 的孩子。编号从低位起，1 表示 P 裁孩子，2 表示 F 裁兄弟。grow 原地加宽 R，move 边挪边加宽，again 先在最前面加宽一次，不取消息就放到最后再加宽，nocopy 不搬原像素。这四组的 4 表示推迟擦背景。
- 六个点在 P 的 y=60，从 x=50 到 150 每隔 20 取一点。before 是最后一次操作前 R 的 GetUpdateRgn，owe 是操作后 P、F、R、I 各自的六位掩码，左边的点在最低位。paint 是 WM_PAINT 次序，pixels 是最后各点的颜色归属。grow_3 里 R 拿到哪几个点？again_3 里旧的 0e 还在吗？nocopy_3 和推迟擦背景的组呢？failed 仅供底座回归。
- Mix/62、94、150 的差数与孙窗相交的点数相等。nested 让 R 变宽，uncover 藏起遮住两者的第三个窗口。这两组 4 表示 F 裁孩子，8 表示 I 裁兄弟。请对照 nested_14、uncover_14 和各自的 15，重叠处是 R 没拿到更新区，还是 I 画得更晚？没有逐窗答案前不改跨层处理。

## self-b-086（B177）

据微软 ExtFloodFill、SetROP2、EnumEnhMetaFile 和 [Window/be_flood](../../tools/nt-answers/window/windows-2025.tsv)，[printflood.c](../../tools/nt-answers/printflood.c) 对照内存位图上直画、录进 EMF 和逐条回放。不开打印机。请在真 Windows 仓库根目录用 MinGW-w64 的 cmd 跑，带回版本、位数、退出码和完整输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printflood.c -lgdi32 -o flood-%a.exe && flood-%a.exe)
~~~

- PrintFlood 的第一位依次为蓝刷、空刷、异或、起点在黑墙上、起点被裁掉、横移 7.5 格。第二位 0 找黑边、1 找白底，第三位 0 直画、1 录制再回放。空刷和异或会落什么色？蓝刷异或白底是黄、异或红线是紫，还是直接用蓝色？
- draw 是直接调用或录制的返回值。后面列出记录号，53 后括号是起点、颜色、模式，等号后是这条记录回放的结果。遇到起点无效，是否还会录进去、回放是否报错？平移后的起点在黑线哪侧？
- 每行像素用斜杠分隔，点为白，井号为黑，r、b、y、m 分别为红、蓝、黄、紫。黑墙和红线都在回放的目标上。录制时没画这两条线，回放是否仍能按它们分区？
## self-a-071（B133）

微软《MENUINFO》《WM_MENUCOMMAND》规定按位置通知。真机 Window/mo_menu 只查了样式读回，没选同号命令。
请在隔离的 Windows 桌面从仓库根用 MinGW-w64 的 cmd 跑 [menupos.c](../../tools/nt-answers/menupos.c)，运行时别碰键鼠，保留版本、位数和完整输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\menupos.c -luser32 -o menupos-%a.exe && menupos-%a.exe > menupos-%a.txt)
~~~

- bar、bar_sub 是菜单栏和它的子菜单，pop、sub、deep 是弹出菜单和再展开一、两层。两项命令号都是 41，末尾 0、1 各选一项，数据分别是 81、82。cmd 和 pos 各记次数和参数，same 看句柄是不是所选项那一层。leaf 只设末层、root 只设最外层时，哪些收到 WM_MENUCOMMAND？
- shift 在末层第一次 WM_MENUSELECT 里往最前面插同号项，选中项的位置跟着改吗？exit_clear 在 WM_EXITMENULOOP 里去掉样式，收到哪种通知？phase 的 1 是退出通知前，2 是退出通知后但调用未返回，3 是返回后派发，0 是两种都没收到。ret、silent 与普通通知有何不同？
- tree 在根下挂 32 张菜单，每张再挂 32 张。根上用 MIM_APPLYTOSUBMENUS 设再清，末层漏设、没清各有几张？failed 只供底座回归，树的计数和完整消息时机都请保留。

## self-b-087（B177）

据微软 PatBlt、SetMapMode、EnumEnhMetaFile、PlayEnhMetaFileRecord，[printrop.c](../../tools/nt-answers/printrop.c) 用 16×10 的内存图观察大目标在小剪区里的录制。请在真 Windows 的仓库根目录用 MinGW-w64 的 cmd 运行，带回系统版本、两种位数的输出和退出码。只用内存 DC。

```cmd
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printrop.c -lgdi32 -o rop-%a.exe && rop-%a.exe)
```

- PrintRop 三个编号依次是普通、各向异性缩小、负宽、负高（0～3），DSTINVERT 或 PATINVERT（0、1），直画或录制回放（0、1）。左白右黑，中间挖孔。点、井号、r、c 分别为白、黑、红、青。
- EMR_BITBLT（76）括号内依次为目标起点、宽高、操作码、图头和像素的字节数。5100×6600 在小剪区里是否原样录制？负宽高时起点在哪一侧，直画和回放是否一致？[打印回放](print-rop.md)只扩展正向目标的容量，负尺寸未改。
## self-a-072（B133）

微软《WM_MENUCHAR》用返回值低字指定菜单位置，Window/barchar_* 问过越界，没问窗口回答前先改菜单。
在隔离 Windows 桌面、仓库根目录用 MinGW-w64 的 cmd 跑 [menureply.c](../../tools/nt-answers/menureply.c)，别动键鼠，保留版本和两份完整输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\menureply.c -luser32 -o menureply-%a.exe && menureply-%a.exe > menureply-%a.txt)
~~~

- bar 是菜单栏，pop 是弹出菜单，nest 先展开一层，pos 按位置通知，ret 只取返回号。run 答执行，select 答选中，再按回车（灰项除外）。at 是答复位置，sel 是选中通知的两半，init 是子菜单初始化的位置，draw 是自绘目标高亮时的状态，标志和绘制状态用十六进制。插一项、删首项、插两项后，答 2、0、3 能否都指到 42？同号项报哪个位置？
- child 的 sel 和 init 是否相同？checked、gray 和 draw 时，窗口看到的勾选和变灰是否已经改变？
- new 在位置 1 插入 44，replace 把位置 1 换成 44，past 删首项后仍答 2。会不会选到新项、保留之前的高亮或退出？特别看 nest 的 select 随后回车交出哪个命令。三类只记录，failed 不判其命令。另请观察改菜单后各项是否立即换位置。

## self-b-088（B177）

据微软 SetDIBitsToDevice、EnumEnhMetaFile、PlayEnhMetaFileRecord 和 Window/dib_to_device，[printscans.c](../../tools/nt-answers/printscans.c) 把 8×6 的 32 位图按中、头、尾各两行分三次贴到内存 DC。请在真 Windows 仓库根用 MinGW-w64 的 cmd 运行，保留系统版本、两种位数输出和退出码。无需打印机。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printscans.c -lgdi32 -o scans-%a.exe && scans-%a.exe --emit > scans-%a.txt)
~~~

- PrintScans 的三个编号依次为映射（原大、放大两倍、转九十度）、行序（正高度、负高度）、直画或录制后逐条回放。紧随其后是三次调用的返回行数。方括号内为录下的目标起点、宽高、首行加行数、像素字节数。两种行序是否都保留三条 EMR_SETDIBITSTODEVICE？有没有改写坐标、首行、方向或 cbBitsSrc？请保留 EMF 开头的整行。
- play 是枚举回放结果。changed、bad 分别是非白点和与原大贴图预期不同的点数。回放 DC 已开 GM_ADVANCED。后两种映射直画、回放是否一致？[实测](print-scans.md)中的 band_mismatch 以每条 64 字节为底座自检标准，真机若用别的表示请照实保留。
## self-a-073（B133）

真机 Window/accel_grayed 查了一级子菜单。[menudepth.c](../../tools/nt-answers/menudepth.c) 补问往下挂到 16 层前后和更深时的行为。
在隔离 Windows 桌面仓库根目录用 MinGW-w64 的 cmd 跑，记录系统版本和完整输出。窗口隐藏，程序自己构造 MSG。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\menudepth.c -luser32 -o depth-%a.exe && depth-%a.exe > depth-%a.txt)
~~~

- 数字是从菜单栏往下经过的子菜单数。build 表示建树失败。在哪层第一次失败？已经建成时，find 各列能否从菜单栏读写末项、禁用、设单选、查默认项、插删？
- key 的末位 0～3 依次为启用、变灰、末层初始化时变灰、末层初始化时恢复。init 和 popup 各来几次？order 数句柄、位置或系统标志不同的次数。初始化会经过全部子菜单，还是只通知其中几张？sent 是 WM_COMMAND 次数。
- drop 末位 0～2 依次为毁整棵、删第一支再毁根、摘下第一支再毁根。live 里还剩几张？failed 只对照[底座检查](menu-depth.md)，请保留不相同的结果。

## self-b-089（B177）

据微软 BitBlt、StretchBlt、StretchDIBits、EnumEnhMetaFile 和 Window/stretch_pick、stretch_mirror，[printwhole.c](../../tools/nt-answers/printwhole.c) 从 5100×6600 自上而下的一位图取左上角 8×8。请在真 Windows 仓库根用 MinGW-w64 的 cmd 运行，保留系统版本、两种位数输出和退出码。只用内存 DC，无需打印机。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printwhole.c -lgdi32 -o whole-%a.exe && whole-%a.exe > whole-%a.txt)
~~~

- Whole 的首个编号 0、1、2 各为原大复制、StretchBlt 和 StretchDIBits 缩成 3×3。第二个编号的低两位依次翻转横向和纵向。直画和逐条回放是否相同？从 0 开始数，正向挑 1、4、6 时，反向挑 6、3、1 还是 6、4、1？r、b、点、问号各为红、蓝、白和其他。
- copy、stretch、dib 后为录制的来源和目标，bytes 为 cbBitsSrc。是否保留全图 4224000 字节？是否先截取、改写起点或换记录类型？[离屏对照](print-whole.md)用手写记录，不能据此推断真机录制方式。
## self-a-074（B139）

[CB/close_direct 等原卷](../../tools/nt-answers/chromium/caption.windows-2025.txt)只问正常松开。
[captioncancel.c](../../tools/nt-answers/captioncancel.c)补问按下标题栏按钮后，窗口过程或本线程的同步事件钩子交出捕获，再由原窗口抓回来。
在隔离 Windows 桌面用 100% 缩放，鼠标留在主屏中间，运行时别动。在仓库根用 MinGW-w64 的 cmd 跑，保留版本和完整输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\captioncancel.c -luser32 -o captioncancel-%a.exe && captioncancel-%a.exe > captioncancel-%a.txt)
~~~

- 隐藏窗口的客户区占满整窗，位置按当前光标算。20、8、9 分别按关闭、最小化、最大化。202、a2 是投给同线程另一窗口的客户区、非客户区松键。普通按下 plain 是否都发系统命令？如果某组一直等，记下最后一行和位数。
- old、start、message、end 分别在上个窗口放开、目标取得捕获、分派 WM_USER、目标放开时介入。p 是另一窗口放开，C、c 是目标的捕获开始、结束，X 是取消，h 是捕获变更，M 是分派，D 是销毁，S 是系统命令，星号是介入点。old 里销毁后还有 C 吗？是否分派 M？
- return、restart、reclaim 分别为换给另一窗口、取消、释放后由原窗口再抓。cap 为 0、1、2 表示无人、原窗口、另一窗口。left 还剩几条松键？sent 共发几条命令？end 里换给另一窗口还发吗？wrong 核对命令号、按下坐标和 h 是否已到，late 计销毁返回后的事件。failed 只对照[底座回归条件](caption-cancel.md)，不据此改写真机输出。

## self-b-090（B177）

据微软 AlphaBlend、TransparentBlt、BLENDFUNCTION 和 EnumEnhMetaFile，[printblend.c](../../tools/nt-answers/printblend.c) 在内存 DC 从 5100×6600 的 32 位图取右下角 8×8，缩到 3×3 白底上。请在真 Windows 仓库根用 MinGW-w64 的 cmd 跑，保留系统版本、两种位数的输出和退出码。无需打印机。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printblend.c -lgdi32 -lmsimg32 -o blend-%a.exe && blend-%a.exe > blend-%a.txt)
~~~

- Blend/0 抠蓝，1 只用整图透明度 153，2 加 AC_SRC_ALPHA。直画和回放的三行 RGB 是否相同？预乘红 55550000 在第 2 组是否得 ffcccc？缩小时横纵是否各取 1、4、6？
- type、op、bytes、src 是记录类型、参数、像素字节数、来源框。真机也保留整张 134640000 字节、从 5092,6592 开始取吗？还是裁小、改写来源或用别的记录？[底座实录](print-blend.md)只说明当前录制器。
## self-a-075（B221）

真机 [ncclip](../../tools/nt-answers/ncclip/windows-2025.tsv) 的 Clip/caption_empty 是空区域外有 16 个点异色，
Told/caption_0 的两边上角各少 4+2+1+1 个点。前者是否在叫默认过程前就涂不到？
在 100% 缩放的隔离 Windows 桌面，从仓库根用装有两套 MinGW-w64 的 cmd 跑[补题](../../tools/nt-answers/ncfull.c)，请留两份输出。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\ncfull.c -lgdi32 -luser32 -o ncfull-%a.exe && ncfull-%a.exe > ncfull-%a.txt)
~~~

- caption 用默认客户区，full 让客户区铺满。missed 是涂底后已有几处异色，upper 按从上到下、从外向内记左右上角各 4×4 的位图，最低位在最外角。两组涂底时都是 16 点吗？
- 0、1、2、3 分别画全部、空区、左上和右下。changed 只数画前画后颜色不同的点，outside 是其中在区域外的，corner 是其中在右下 17×17 的。bars 有两条滚动条，edge 带细边和竖条，mixed 同时有标题和两条。bars_3 的交角有几处变化？mixed 是否也画交角？
- late 先留整窗客户区，再只加标题样式。没有要求重算时，主动交给默认过程画全部是否也画标题栏？

## self-b-091（B177）

据微软 BitBlt、StretchBlt、StretchDIBits、Ternary Raster Operations 和 EnumEnhMetaFile，给 [printwhole.c](../../tools/nt-answers/printwhole.c) 加了 `--rop`。只用内存 DC，在白底上先画一条黑线，再从 5100×6600 的图取左上角 8×8。请在真 Windows 仓库根下用 MinGW-w64 的 cmd 运行，留系统版本、输出和退出码。无需打印机。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printwhole.c -lgdi32 -o whole-%a.exe && whole-%a.exe --rop > rop-%a.txt)
~~~

- Whole/0 是原大异或。1、2 分别是 StretchBlt、StretchDIBits，缩成 3×3。后缀 0～3 依次为异或、横翻按位与、纵翻按位或、双翻来源反色。直画和逐条回放的八行点阵是否相同？点为白，k 黑，r 红，b 蓝，c 青，y 黄。
- 除了画黑线的记录，另九条也都保留 4224000 字节的整张图吗？横翻、纵翻的取样坐标和来源框有没有被改写？[底座实测](print-source.md)只覆盖本树录制和离线回放。
## self-a-076（B133⑤）

微软《TranslateAcceleratorW》《WM_INITMENUPOPUP》《GetSystemMenu》和 Window/accel_grayed、sysmenu_overlapped。
在隔离的 Windows 桌面，从仓库根用有两套 MinGW-w64 的 cmd 跑[补题](../../tools/nt-answers/accelmenu.c)，保留两个文本。只给自建窗口造 MSG，拦下命令。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\accelmenu.c -luser32 -o accelmenu-%a.exe && accelmenu-%a.exe > accelmenu-%a.txt)
~~~

- 末三位依次为状态（0 正常、1 灰、2 初始化时禁用、3 初始化时启用）、窗口（0 隐藏、1 最小化、2 还原）、输入（0 为 W 版 F6，1 为 A 版字符 q）。请对照 init、popup、sysbit 和 wp、lp，尤其系统菜单的追加项 system 与关闭项 close、未先取菜单的 lazy。
- both 把 0x4310 同时放在菜单栏和窗口菜单，优先哪边？最小化会不会改变优先级？
- revert 在 WM_INITMENUPOPUP 里用 GetSystemMenu(TRUE) 还原。旧菜单被毁后，按键是否仍消耗，收到哪种命令？末七行的 failed 只看题自身出错，不约定命令。

## self-b-092（B177）

据微软 MaskBlt、PlgBlt、PlayEnhMetaFileRecord 和 Window/dibdraw_mask_*，用 [printmask.c](../../tools/nt-answers/printmask.c) 问内存 DC 录制时的布局和回放。请在真 Windows 仓库根用 MinGW-w64 的 cmd 运行，留系统版本、输出和退出码。不用打印机。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printmask.c -lgdi32 -o mask-%a.exe && mask-%a.exe > mask-%a.txt && mask-%a.exe --small > small-%a.txt)
~~~

- Mask/0 只把来源做大，1 只把掩码做大，2 两者都大，掩码为 1 时异或，为 0 时复制。3～5 是原大、右转和横翻。录下来还保留整幅 4224000 字节吗？来源从 (0,1) 开始，掩码从 (3,2) 开始，是否被改写？
- `--small` 给 0、3 的记录换成白黑倒序色表，1、4 再改成从上往下存行，2、5 不用掩码。逐条回放的 8×8 个点和直接画的各差几个？点为白，k 黑，r 红，b 蓝，c 青，y 黄。若录成了别的记录类型，请留原始输出。[底座实测](print-mask.md)只用自己录的文件。
## self-a-077（B187）

微软《TrackPopupMenuEx》《TPMPARAMS》要求给指定矩形让位。pointers.c 的「躲开」问的是 CalculatePopupWindowPosition。
[补题](../../tools/nt-answers/menuexclude.c)直接读弹窗和第一项的屏幕坐标，在隔离 Windows 桌面从仓库根用双位数 MinGW-w64 的 cmd 跑。只给自己的窗口投键。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools\nt-answers\menuexclude.c -luser32 -o menuexclude-%a.exe && menuexclude-%a.exe > menuexclude-%a.txt)
for %a in (x86_64 i686) do menuexclude-%a.exe screens > menuexclude-screens-%a.txt
~~~

- 请保留完整输出。末两位是十六进制对齐标志，40 是 TPM_VERTICAL。center 的避让矩形是指定点左右各 25、上下各 15，edge 各 10。看 box 四边和 item 首项，尤其居中、贴边和上、左没地方时是否和「躲开」同方向。
- strip 把矩形沿首选方向延到工作区两头，full 遮满工作区。会改到另一方向、仍盖住还是不开？change 在 WM_INITMENUPOPUP 清空原结构里的矩形，按哪一次摆？size 给足内存但换 cbSize，是否进循环、返回值和错误码各是什么？这几类不按落点和错误码计分。
- screens 在每屏感知第二版下逐屏建主人，最好有一倍、两倍混排且副屏在左或上。请比对负坐标、外框与首项间距、hit、ret 及滚动菜单的可见项。

## self-b-093（B177）

据微软 StretchBlt、StretchDIBits、PlayEnhMetaFileRecord 和 Window/stretch_tall，在真 Windows 仓库根用 MinGW-w64 的 cmd 跑 [printwhole.c](../../tools/nt-answers/printwhole.c)。仅用内存 DC。留系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printwhole.c -lgdi32 -o zoom-%a.exe && zoom-%a.exe --zoom > zoom-%a.txt)
~~~

- 从 5100×6600 点的单色图取左上 4×4 放成 7×7。Zoom/1 用 StretchBlt，Zoom/2 用 StretchDIBits。真机还把整张 4224000 字节的图录进去吗？纵坐标和方向有改写吗？
- 后缀 0～3 分别正常、横翻、纵翻、双翻。横翻用 SRCAND，双翻用 NOTSRCCOPY。两轴选点是否都符合 0012233，翻转后是 3321100 吗？直画和逐条回放的 8×8 点各差几个？[底座实测](print-zoom.md)只用自己录的页。
## self-a-078（B133）

微软《About Menus》《SetMenuItemInfoW》《RemoveMenu》《WM_MENUCHAR》和 Window/popup_mnemonic、popup_cascade_keys
说明文字和方向键怎样选项。[menulive.c](../../tools/nt-answers/menulive.c) 另问在 WM_MENUSELECT 或 WM_ENTERIDLE 改完菜单后，
下一键的选中项、WM_MENUCHAR 次数和命令。只给自己的窗口投键，在隔离 Windows 桌面从仓库根用双位数 MinGW-w64 的 cmd 跑。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -Wall -Wextra -Werror -O1 -static tools\nt-answers\menulive.c -luser32 -o menulive-%a.exe && menulive-%a.exe > menulive-%a.txt)
~~~

- 请保留各 190 行。先选 41，再改第二、三项。move、digit 把助记键换给第三项，same 两项同号，看 sel 的勾和 pos。none、reply 取消原助记键，看 char 和 id。方向键试正走和倒走，删去邻项或把它变成分隔线。
- 最后四类只看操作有没有做成。new 插进带助记键的新项，again 同号原位重建，会重新排版和选中吗？lost 删了正亮的第一项，再按方向键和回车，落在哪里？double 两项都用 A，第一次按是执行还是只移动高亮？请分菜单栏、弹出、嵌套、按位置和只返回命令号核对。

## self-b-094（B177）

据微软 Bitmap Compression、StretchDIBits、EnumEnhMetaFile、PlayEnhMetaFileRecord 和 [Print/sample_stretchRLE4、stretchRLE8](../../tools/nt-answers/print/trace-windows-2025.tsv)，在真 Windows 仓库根用 MinGW-w64 的 cmd 跑 [printrle.c](../../tools/nt-answers/printrle.c)。只画内存 DC。留系统版本、两份输出和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools/nt-answers/printrle.c -lgdi32 -o rle-%a.exe && rle-%a.exe > rle-%a.txt)
~~~

- RLE/4 和 RLE/8 各有五组。0、1 从 5100×6600 点图的上端、下端各取 8×8，横跨第 255 点。直画和录制都答 6600 吗？是否保留原始压缩、来源框、277202 字节和行尾？请核对 bad（直画与逐段解码的差）和 diff（直画与回放的差）。退出码只计这两组和题目自身错误。
- 2 在每行中间横跳两点，3 每行只写开头三点，4 只写最底行三点就结束。白底未写处是白点（.）、色表第零项绿（g）、黑（k），还是拒绝整图？直画和逐条回放一致吗？留最后错误、记录头和点阵。这三种情况尚未扩展到[底座直画和大图打印](print-rle.md)。
## self-a-079（B187）

微软《MonitorFromWindow》用最小化前的位置，真机 Window/zm_max_min_restore、zo_back_* 给了还原状态。
[multi.c](../../tools/nt-answers/multi.c) 另问普通位置和最大化位置分在两块屏时的选择。
在已有混合缩放双屏或三屏的隔离 Windows 测试桌面，从仓库根用 MinGW-w64 的 cmd 跑。会显示自己的窗口，不改系统设置。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O2 -Wall -Wextra -Werror tools\nt-answers\multi.c -luser32 -lgdi32 -o iconic-%a.exe && iconic-%a.exe --iconic > iconic-%a.txt)
~~~

- 请保留枚举和全部输出。先最大化再用 SetWindowPos 挪到另一屏。was 是实际矩形所在屏，min 依次用空、主屏、最近屏回退。三种最小化命令的结果是否都与 was 一致？cmd 第二个数为 4 的先拒绝一次 WM_QUERYOPEN，为 3 的先隐藏再重显。
- back 是再最大化时实际回到哪台屏，normal 行是随后还原到普通大小的矩形。原来的普通位置是否跟着最大化位置换屏？有无边框或尺寸差异？
- placement 另试在最小化期间用 SetWindowPlacement 把普通位置右移 24、下移 16。此时查屏和还原各听哪个位置，flags 还带 2 吗？底座沿用原来的改址规则。拔屏时屏外停放坐标和确切落点另待实屏观察。

## self-b-095（B177）

据微软 [StretchDIBits](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-stretchdibits)、[SetDIBitsToDevice](https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-setdibitstodevice) 和 [MS-EMF]，两类记录可以含整张 JPEG、PNG。[打印原卷](../../tools/nt-answers/print/fresh-windows-2025.tsv)在 setRLE4 之后的样例没能启动。[printphoto.c](../../tools/nt-answers/printphoto.c) 改用自己的内存 DC 和内存图元文件，避免触及打印机。请在真 Windows 仓库根用 MinGW-w64 的 cmd 跑，保留两份日志、系统版本和退出码。

~~~bat
for %a in (x86_64 i686) do (%a-w64-mingw32-gcc -std=c11 -O1 -Wall -Wextra -Werror -static tools\nt-answers\printphoto.c -lgdiplus -lole32 -lgdi32 -o photo-%a.exe && photo-%a.exe > photo-%a.txt)
~~~

- Photo/0 是 JPEG，1 是 PNG。5100×6600 上红下蓝。后缀 0、1 用 StretchDIBits 分别从上、下取 16×16 缩到 8×8。2、3 用 SetDIBitsToDevice 交完整流，分别取上、下的 8 行。真机是保留压缩、改成未压缩还是拒绝？same 是压缩正文是否相同，scans 是起始行和行数。尤其看 3 是否把 cScans 缩到 8，正文还是整幅吗？
- direct、record 各答几行，最后错误是什么？play 是枚举能否完成，两个 rgb 分别记直画和逐条回放的 GetPixel 原值（COLORREF，红为 0000ff）。两路各自有没有画出来？[本轮](print-photo.md)仅接普通 EMF 的完整流和完整扫描范围转 PDF，未改内存 DC 或部分扫描记录。
