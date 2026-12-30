# MSI 写完普通文件后又有人改稿（B208，2026-12-29）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation) 说明安装失败时要撤销已做的改动。
[Server 2025 的 M10 keep](../../tools/milestones/install/keep.windows-2025.txt) 第一段里，安装中途取消答 1602，
a.txt 回到 user a，原来没有的 d.txt 消失。[0796](msi-target.md) 已能认出同名换件，[0797](msi-ini.md)
另查配置正文，[0801](msi-backup-content.md) 查 Config.Msi 里的留底。安装目录里的普通文件仍只按文件号认。
以下是底座防丢稿的办法。安装中途改稿时 Windows 怎么取舍，另见[真机问题](questions-for-windows.md#self-c-052b208)。

## 复现

[小题](../../tools/nt-answers/msipayload.c) 复用 M10 的第一版包，用散件和 CAB 各装一轮。
按微软 File Table、Media Table 和 FCICreate 做 CAB，压完移走散件，避免又从包旁复制。
按 MsiSetExternalUIW 等到 solo.ini 写好，再确认两份目标都是包里的内容。给 a.txt 添一个硬链接，从另一名改它，直接改新建的 d.txt。
[真机 basic_nomtime_then_write](../../tools/nt-answers/windows/windows-2025.tsv#L2217) 说明改过正文也可能不改时间。
题里写完设回原修改时间，关柄验证时间和正文。另留 b.txt 不干预，查有冲突时其余条目能否正常撤销。

- unchanged 不改，zero 是包内两份空文件。equal 只改第 9 字节，tail 只改第 32770 字节，empty 清空。
- busy 从另一名留着允许共享读写删的写柄，不改 d.txt。commit 和 equal 一样改，最后允许提交。
- 扩展两组。denied 留读柄，只共享读写。readonly 从另一名加只读，撤销后还查另一名的只读位。

从 22410e408 的 0801 起，x86_64 和 i686 各 14 组，ready 全为 1，各错 8 组。
两种装法都是 equal、tail、empty 还原了旧稿、删掉了新建文件，busy 也丢了安装位置的新版。
existing 查原名，alias 查另一名，created 查 d.txt，other 查 b.txt。backup 查留底数和旧稿原文，pending=2 是没有延后换件值。

~~~text
loose equal code=1602 ready=1 existing=0 alias=1 created=0 other=1
backup=0 pending=2
cab busy code=1602 ready=1 existing=0 alias=1 created=1 other=1
backup=0 pending=2
~~~

## 怎样核对

[0802](../../base/wine-patches/0802-msi-payload.patch) 只改 msi.dll。沿用 0801 的分块读、复查长度和
[真机 hash_SHA256](../../tools/nt-answers/crypt/windows-2025.tsv#L9) 对应的接口（2026-12-30 起换成[更快的摘要](msi-backup-content.md#后来同卷改名的不读正文)）。每笔另记 32 字节摘要和状态。

- 据微软 CopyProgressRoutine、SetFilePointerEx 和[本项目的复制进度](copy-progress.md)，散件在首块前拿实际源柄算摘要，再复位。
  回调里的目标柄只有写权。算不完就记不明，源柄复位不了就取消复制。
- 据微软 FDICopy，CAB 在创建目标时记待解包，收到 fdintCLOSE_FILE_INFO 才从独占读写柄取摘要。
  按卷号和文件号倒查这次解包的记录，不让日志指针跨回调。两种写法后来又写 ini 时仍以最后保存的配置为准。
- 据微软 CreateFileW、SetFileInformationByHandle 和 FILE_STANDARD_INFO，撤销新建时用同一柄查文件号、比正文和删名。
  恢复旧稿时先查留底，再核对目标。目标有写者、内容不符或无法确认时怎么办，见[后来](#后来先挪开再还原)。
  目标确实缺名只许新建。跨卷不能改名时，只对单名普通文件用核过内容的句柄写回。

本地 Wine 里有上一轮未合入的尝试。x86_64 未改稿也答
`loose unchanged code=1602 ready=1 existing=0 alias=1 created=1 other=0`。
为了不让写者进来，核对用的读柄一直开到恢复完成，这时普通改名会被自己的句柄挡住。
[Server 2025 的 POSIX 题](../../tools/nt-answers/two-files/posix.windows-2025.txt)
中 ren_1_open7 答 c0000022，ren_3_open7 和 ren_43_readonly 成功，ren_3_open3 答 c0000043。
所以同卷取消且目标还在时用 FileRenameInfoEx，允许替换打开但共享删除的名字，忽略只读位，不改动另一名的属性。

第一轮 x86_64 两种装法的改稿都保住了，额外两组中只有散件的只读别名错。

~~~text
loose readonly code=1602 ready=1 existing=1 alias=0 created=1 other=1
cab readonly code=1602 ready=1 existing=1 alias=1 created=1 other=1
~~~

散件复制成功后，安装器还把属性设成普通，并为这一步另记一笔。撤销顺序是先给安装稿改回属性，再放回旧稿。
这时用户新添的另一名也会丢掉只读位。定稿在复制成功后沿用原来的目录视图设置属性，这一步和复制一起记，
只在恢复原件后还原原件的属性。尝试复制前解除只读和其他独立改属性的操作仍照旧记。

## 定稿实测

临时把系统卷缓存、卷时间和字体查找限在工作目录，运行无头单显示器的宿主。测试结束恢复源码。
本地 Wine 工作树有未合入的改动，基线用留存的 0801 日志、原有的 media.c 和 msipriv.h，files.c 与 0796 定稿相同。
0802 用 patch -F0 回放，四个文件与编译用的逐一 cmp 相同。用 make -j 3 编两种位数，去掉调试信息，换入 rt。

[installs.sh](../../base/tests/installs.sh) 的 --payload 给每组一个有标记的新 C 盘，两种调用者装同样的 x64 包。
定稿各 18 组通过，按行比较输出相同。以下摘录每组的两行。

~~~text
loose unchanged code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
loose equal code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
loose readonly code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab tail code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab busy code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab denied code=1602 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
cab commit code=0 ready=1 existing=1 alias=1 created=1 other=1
backup=1 pending=2
~~~

按脚本归一后，x86_64 和 i686 各答 `M10 expected 208 行相同`、`M10 fixed 25 行相同`，
Transitive 变体各答 `M10 conditions 20 行相同`。同一库再测安装目标换名 4 组、配置 8 组、留底改写 9 组和留底换名 3 组，
两边各 24 组通过。不加夹具宏的题两种位数均已编。外验脚本只查了语法和 ShellCheck，没在沙盒内重打整串补丁。

只核对默认流。散件要多读一遍源，CAB 多读一遍解出的文件，回滚时还要再读一遍目标，未量大型安装包耗时。
直接从 Mac 改写、映射写入、核对后再换名字仍有空当。跨卷原地写回中途失败可能只写了一部分，留底还在。
不能确认时安装目录可能同时有用户的新稿和安装器没能删掉的文件。旧稿在 Config.Msi 的 .rbf 文件里，不自动合并。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」。只测同进程。
未验真实双卷、跨进程占用、分卷 CAB、盘满、中途断电、重启后换件或 Windows 上的冲突处理。

## 外验

有配套原始 Wine、rt 和 night-tools 的独立 Mac 验收树，在根目录验整串补丁和沙盒外同进程题。
另在一次性 Windows 快照按[问题单](questions-for-windows.md#self-c-052b208)取答。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH KEAINIE_NIGHT_TMPDIR
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi052.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build --locked -j 3 --target x86_64-apple-darwin -p base-host --lib --bin keainie-base)
for group in payload keep conditions target ini backup-content backup; do
    bash base/tests/installs.sh "--$group"
done
~~~

## 后来，先挪开再还原

上面定稿的实测里，equal、tail、empty、busy、denied 五组的 existing=1 是「现稿还在」，旧稿只留在隐藏的 Config.Msi。
2026-12-30 验收时改掉：装完以后被自定义动作或别的程序改过一笔、占着的文件，安装失败以后停在新版，其余文件回到旧版，
软件半新半旧，常常打不开，用户也不知道去 Config.Msi 找。微软说失败要回到装之前。

现在这种文件（还是安装器写的那一份，文件号没变）先改名成 Config.Msi 里「留底名.new」，再把旧稿放回原名，两份都不丢。
别人开着又不共享删除、挪不动的，登记成重启时先挪再还原。新建的文件装完被改过，也挪进去，安装目录不留残余。
换成了另一份文件的仍照 [0796](msi-target.md) 不碰。[msipayload.c](../../tools/nt-answers/msipayload.c)、[msilink.c](../../tools/nt-answers/msilink.c) 的期望跟着改，
existing 现在查旧稿，created 查新建的不在了，backup 查挪开的几份，denied 的 pending=0 是登记了重启时还原。另手工验过 denied 又改过正文的，
停掉环境再开，a.txt 是 user a，改稿在 .rbf.new。Windows 上的取舍仍没有答卷。

## 后来，装到一半安装器整个没了

2026-12-30。账本以前只在内存里：安装器被强行关掉、断电，用户就停在半新半旧，旧文件压在 Config.Msi 里没人管，也没人知道。
[msikill.c](../../tools/nt-answers/msikill.c) 问了 Server 2025，装到后半段杀掉安装器，再装别的、再装同一个、卸同一个，
[六份答案](../../tools/nt-answers/msikill/)两种位数逐行相同：**都先把上一次退干净，再做这一次**，卸没登记完的答 1605。改前底座一样都不退。

[0895](../../base/wine-patches/0895-msi-resume.patch) 把账本写到盘上（`C:\Config.Msi\*.rbs`），每处动手以前先记，下一次装、卸之前先替没了的退回。

- 装全了就在账本头一条原地盖上「做完了」并刷盘，以后只剩扔旧文件。头一条读不出来就一件都不动。
- 记的是系统存成了什么（卷号、文件号、时间、摘要），不是我们给了什么。卷号重开机会变，照账本自己的换算。
- **用户改过的一律留用户的**，这一条有意和 Windows 不同：Windows 拿旧的盖回去（edited、gone、away 三份）。
  怎么分：安装器写全了又变过的、换成别的文件的、它没了两秒以后才变的，都算用户的，原件留在 Config.Msi。
- 先把每一件都判完、记下，再动手退。不然退到一半再断，自己退时改的时间会被当成用户改的。
- 盘写满时改名、写登记值也要新地方。开账本时占好两兆，退回缺地方就放掉，装上的删了落一回盘再试，
  还不成就留着账本，下次接着退。以前旧软件整个没了，腾出地方也不还。
- 两个安装器同时来接手，用一把有名字的锁排队。
- 软件装在别的卷上，留底只能复制过去、复制回来，文件号会变。每还一件就把新号告诉前一步，不然配置改过键又收起来的，
  收起来那份还了，改键那一步不还，设置停在清空的样子。盘满时改名没地方，也不改走复制。

### 怎么试的

[msi-cut.py](../../base/tests/msi-cut.py) 装 250 件的旧版，换新版换到随机时刻杀掉，再装别的，数每一件是旧是新。只许全旧或全新。

~~~bash
python3 base/tests/msi-cut.py <keainie-base> <运行时> <工作夹> twice --exe cutcab-x86_64.exe --rounds 60
~~~

同一台 Mac 上改前改后。不对，指半新半旧，或者留下没人管的旧文件：

| 断法 | 改前不对 | 改后不对 |
|---|---|---|
| 随机时刻杀一次 | 23 / 30 | 0 / 40 |
| 接着退的时候再杀一次，CAB 的和 32 位的各四十 | 没有接着退 | 0 / 80 |
| 两次之间用户改了几样，再杀一次 | 没有接着退 | 0 / 40，用户改的一处没丢 |
| 两个安装器同时接手 | 没有接着退 | 0 / 15 |
| 软件在另一个卷上，杀一次 | 0895 前一稿 10 / 14 | 0 / 24 |
| 真写满，留 0 到 25 兆十档，各三回 | 1、6、20 兆三档全坏，旧软件整个没了 | 0 / 30 |
| 账本坏一位 | 没有账本 | 30 回里 8 回差几件，最多三件，不崩 |
| 账本截短 | 没有账本 | 25 回里 22 回还不全，原件都在，用户的没被盖 |

另一个卷和盘写满这两行是一个毛病：配置改过键再收起来，还的时候只能复制，文件号变了，改键那一步就不认。十档里原来约三回坏一回。

装 250 件的普通安装有没有变慢，每样取七次里最快的，隔半小时量了两回，单位毫秒：

| | 改前 | 改后 |
|---|---|---|
| 装旧版，散件 | 257、291 | 243、310 |
| 装旧版，CAB | 332、474 | 404、414 |
| 换新版，散件 | 490、695 | 644、651 |
| 换新版，CAB | 668、815 | 592、766 |

机器上当时有二十来个活在跑，同一样前后差的比改前改后差的还多，看不出变慢，也不能说一点没慢。开空程序 83 对 82。

### 反着审照出来的

2026-12-30。在每一次改盘以前各断一回，不只随机时刻。照出六处，前四处都是软件在别的卷上、留底和还原只能复制的时候：

- **装失败、取消了，安装器自己正在退，这时没了**：写回一半的旧文件从此留着，还当成用户改的。记号以前只有接手的那一个写，
  自己退的不写。换新版到最后一步失败，退的时候断 127 处，错 101 处，其中 91 处是半截的文件。现在 507 处一处不错。
- **盘慢，写回一个大文件超过两秒**，接手的又没了：再下一次把半截的当成用户改的。每块睡 0.1 秒，32 回错 15 回。
  现在写回时也隔一秒记一笔「还在」，32 回不错。
- **留底复制到一半没了，用户又自己删了原件**：半截的留底当成旧稿还回来，三兆的只剩一兆四。现在对过摘要或长度才还。
- **还完一件、告诉前一步新文件号以前没了**：配置停在清空的样子。现在留底没了、文件号对得上的，接手时补告诉。

- **没了以后，用户把软件的文件夹挪到别处、原处留了链接**：退「新建的文件夹」这一步把链接当空文件夹删了，旧稿放进新建的真文件夹，
  用户的盘上那份从此没人用。msi-cut.py 的 link 改前 14 回错 5 回，现在 30 回不错。

- **新建的 ini 刚写进头一个键，还没记下文件号就没了**：同一个卷上也会，只有几微秒的缝，随机时刻杀几百回没碰到。
  接手的认不出是谁写的，不敢动，用户原来的设置就压在 Config.Msi 里。现在动手前先记下「这是要写的 ini」。
  [cut-at.c](../../base/tests/cut-at.c) 能断在第几次改盘以前，msi-cut.py 加 `--cutter` 就用它。

另外，头一条都没写上的空账本以前永远留着，现在扔掉。前两样和第三样加进了 msi-cut.py 的 roll、gone，改前 14 回、12 回全错，改后各 16 回不错。

故意弄坏几处判断看测试抓不抓得到：「没了以后谁动过」整个不判，user 八回一回没抓到（它改的多半是写全了的），补了 mine，八回抓到八回。
不告诉前一步新文件号，across 14 回错 13；「做完了」的标记不认，断在最后一段 12 回错 2。先占的两兆不占，full 十档照样过，这一条没有测试管。

账本随机翻一位、截短、变零、乱写、错位，550 份：不崩，旧版的每一份正文要么在原处要么在 Config.Msi。目标换成链接、文件夹、只读、
访达里锁住、另一份文件、硬链接、上级文件夹是链接，两种卷各四十回以上，用户的一份没少。接手时盘满二十回、接手时连断两刀 180 处，腾出地方都是全旧或全新。
路径有中文、空格、二百来个字的，52 处不错。
新版只把文件名的大小写改了，断 24 处不错。区分大小写的卷上，用户在旁边放着只差大小写的一份：断在半路的，用户那份在原处或 Config.Msi；
装成了的会把它换掉，这没有改：旧文件一移走，程序再说这个名字，按 Windows 的规矩就是剩下的那一份。Mac 平常的卷放不下这样两个文件。

### 还没管到的

- 回滚用的自定义动作，接手时不跑。程序集（WinSxS）放进去的没记账。
- 账本自己坏了、短了，没记到的那几件还不回来，原件都在 Config.Msi，没被删、没被盖。
- 自己带界面、一个动作一个动作跑的安装程序（MsiDoAction）不会先来接手，等下一次普通的装、卸。
- 写到一半的文件只认时间，安装器没了两秒内用户就改了的，会当成安装器的。
- 留底的名字刚建、文件号还没记下就没了的，Config.Msi 里会留一个空的 .rbf，不碍事。
- 装完不逐件刷盘。没真拔过电，都是杀进程和真写满一个小盘演的。
