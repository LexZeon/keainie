# 取消安装时，配置文件已经改过（B208）

微软 [Rollback Installation](https://learn.microsoft.com/windows/win32/msi/rollback-installation) 说明安装器怎样留底和撤销。
[Server 2025 的 M10 keep 第一段](../../tools/milestones/install/keep.windows-2025.txt#L1) 取消后答 1602，原有配置回到安装前。
[0796](msi-target.md) 按卷号和文件号核对安装目标，已经能保护换来的文件。
但在编辑器里打开的那一份上直接改字，连文件号都不会变。真机
[basic_nomtime_then_write](../../tools/nt-answers/windows/windows-2025.tsv) 写了数据，修改时间也可以不变。

[msiini.c](../../tools/nt-answers/msiini.c) 用自制的 M10 第一版包。装前让 solo.ini 多一个硬链接，让 two.ini 由包新建。
在 [MsiSetExternalUIW](https://learn.microsoft.com/windows/win32/api/msi/nf-msi-msisetexternaluiw)
的消息里，读到两处都有 package 1 才动手。一份从硬链接写，另一份从原名写。改成同样长的 visitor 2，再设回原修改时间。
旧库取消时两名都变回 user，two.ini 消失，安装器也清掉了留底。两种位数相同。

## 哪些时候还能写回

[0797](../../base/wine-patches/0797-msi-ini.patch) 只改 msi.dll。下面是底座防丢稿的办法。
原卷没有并发改稿的回答，[另请真机实测](questions-for-windows.md#self-c-039b208)。

- 根据 [IniFile Table](https://learn.microsoft.com/windows/win32/msi/inifile-table) 和
  [WritePrivateProfileStringW](https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-writeprivateprofilestringw)，
  一份配置可以接连写几个键。每次写成，仍认原文件号，更新日志里这份文件的全文。
  改下一个键前也比，免得把用户中途写入的字记作安装器的。只在记回滚日志时做，随记录释放。
- 根据 [ReadFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-readfile) 和
  [CreateFileW](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew)，
  先看长度，再按 4096 字节一块比到最后。整本日志存配置正文的额度合计 16 MiB，这是本地内存取舍。
  读不全、分配失败、超额度或有写者时不认现稿。后续写键可能跳过，撤销时也不会凭文件号强行删除或覆盖。
- 根据 [文件共享答卷](../../tools/nt-answers/q_share.h) 和 [SetEndOfFile](https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-setendoffile)，
  已有且原地改的配置用同一个句柄核对、从头写回并截到旧长度，期间只共享读，保留硬链接。
  新建配置用同一柄核对和删除。原处已经空了沿用 0796，旧文件还到空位。
  确认有冲突或写不回时，旧稿留在 C:\Config.Msi 的 .rbf 文件里，不登记重启时覆盖。其他文件照常撤销。
  正常提交照旧清自己的留底。

## 实测

基线 520e75632。先用本地 rt，再在本地已打到 0796 的 MSI 源码上改。用 make -j 3 编两种位数的 msi.dll，去调试信息换入 rt。
用 patch -F0 在原副本回放 0797，action.c、journal.c、msipriv.h 与编译用的文件逐字节相同。
底座无头、单显示器，客体测试期间把宿主卷缓存、卷时间和字体目录临时限在树内。
x86_64 和 i686 两个调用者都装同一个 x64 包。每组新建带标记的 C 盘，结束即清理。

旧版五组的 equal、empty、between 都丢稿，正常撤销和提交通过。下面是旧库摘录。

~~~text
equal code=1602 edited=1 existing=0 link=0 created=0 other=1
backup=0 pending=2
empty code=1602 edited=1 existing=0 link=0 created=0 other=1
between code=1602 edited=1 existing=0 link=0 created=0 other=1
~~~

定稿的八组各跑两种位数。equal、empty、between 与早先同样改稿，另核写完设回的时间。
tail 在首块不变时只改已有配置第二块的一个字节。busy 保留允许读写删的写句柄，reader 保留只共享读的读句柄。
两组都要求原处留下安装稿和另一名，旧稿还在，新建的未改配置撤掉。
between 和 unchanged 在下一个动作开始时分别查没有再改用户稿、确实写了第二键。
unchanged 还验两块正文都恢复。起初沿用只读前 199 字节的显示函数，漏看末尾的键，改成读全后两边 second 都为 1。

~~~text
second=1
unchanged code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
reader code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
equal code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
empty code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
tail code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
busy code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
second=1
between code=1602 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
commit code=0 edited=1 existing=1 link=1 created=1 other=1
backup=1 pending=2
~~~

existing、link、created、other 分别查已有文件、它的另一名、新建文件、未干预的 b.txt。
backup 查冲突时恰好保留一份内容正确的旧配置，无冲突和提交时没有留底。pending=2 表示查不到延后换件值。

两种位数各过原有的四组目标换名和三组留底换名。和 Server 2025 原卷按原脚本归一后各答
`M10 expected 208 行相同`、`M10 fixed 25 行相同`。按文档写的 Transitive 变体各答 `M10 conditions 20 行相同`。

## 边界和外验

不自动合并或找回旧稿。写完到记下全文之间，以及检查后调用下一次写键之间仍有空当。
普通文件、快捷方式和留底本身的原地改写不在本次范围内。共享方式限制不了直接从 Mac 来的改写。
旧配置原地写回失败可能只写了一部分，留底还在。未模拟断电、盘满、超出内存额度或实际安装器。
沙盒报「底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)」，只验证同进程。
两种位数的真机版题已编，仍需按[问题单](questions-for-windows.md#self-c-039b208)在一次性 Windows 上取答。

有配套原始 Wine 树、rt 和 night-tools 的独立 Mac 验收树，在根目录复测全串补丁。下段组合命令只验语法和 ShellCheck。

~~~bash
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_OPEN_TEST=1 KEAINIE_BASE_PRINT_TEST=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/msi-ini.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work" KEAINIE_HOME="$work/home" KEAINIE_BASE_TRASH_TEST="$work/trash"
mkdir "$KEAINIE_HOME" "$KEAINIE_BASE_TRASH_TEST"
bash night-tools/dll.sh msi
(cd base && cargo build -j 3 --locked --target x86_64-apple-darwin -p base-host)
for group in ini keep target backup conditions; do
    bash base/tests/installs.sh "--$group"
done
~~~

## 后来，存一个键存到一半（0896）

存 ini 以前先把整份截空，再一段段写回去，写不下也答成功。盘满、断在中间，用户的设置就空了或者只剩半份。
读不出来（别人锁着）还当成空的，接着存一个键，整份就只剩这一个。

[inikeep.c](../../tools/nt-answers/inikeep.c) 问 Server 2025，两种位数[十八行](../../tools/nt-answers/inikeep.windows-2025.txt)相同。
照着改成先在内存里拼好，再原地盖写，写不下就把旧的写回去、答失败。别人锁着时读写都等他放开。隐藏、系统的也写得进，以前答 5。

| | 改前 | 改后 |
|---|---|---|
| 和真机一样的行 | 9 / 18 | 17 / 18 |
| 盘满了再存一个大的 | 空了，照答成功 | 旧的一字不差，答 112，和真机一样 |
| 20 个键的存一个 | 210 微秒 | 200 微秒 |
| 1000 个键的存一个 | 345 微秒 | 352 微秒 |

差的那行是有人映射着、又要变短：真机答 1224 但内容已经动了，这边答一样的错，旧稿不动。
耗时是十二轮里最快的，量的时候机器很忙，只能说没有明显变慢。
原地盖写写到一半断电，仍可能前半新后半旧，没有另存一份再换名，因为换名会丢掉硬链接和别人开着的那份，真机也是原地写。

## 再后来，几个进程同时存（0896）

先读、后写各开一次，中间没锁着：别的进程刚存的键，会被手里早先读到的那份盖掉。[inirace.c](../../tools/nt-answers/inirace.c)
让三个进程各存 60 个不同的键，另一个一直读。Server 2025 问两回，[一个都不少](../../tools/nt-answers/inirace.windows-2025.txt)；这边以前 180 个少 100 个，三回都一样，
而且每一次存都答成功。现在从读到写用同一柄锁着，两种位数都不少。少开一次文件，20 个键的存一个从 252 微秒到 173 微秒（三轮里最快的，机器忙），读没变。
