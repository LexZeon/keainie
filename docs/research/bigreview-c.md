# 冷启动、共享映像和更新时的文件归属（bigreview-c）

2026-12-28。按 `git log --format='%h %s' 5f013922..72fac416e` 筛了 194 个提交，其中 85 个题名含 `self-d-`（含重做）。
只查误删误写、混版、崩溃或死锁、空程序额外开销和缺少行为依据。下面列到文件和入口，没把筛过标题算成逐行读过。
同一功能分批收回时也看了相邻提交。表二中有沿调用路径发现的老问题，不能据此断定由 d 线引入。

## 看过哪些

| 提交或题名 | 读到哪里 | 核对什么 |
|---|---|---|
| `ace704c75 coldstart` | zone、build.rs、unix_libraries、ntdll_so | 首秒复用条件、Mach-O 依赖、替身符号和主线程回调 |
| `27f2b1697 memory`、`7646af3b4 lang` | texts、nls、format、语言测试 | 名为 memory 的提交改的是语言文件和选词。查了占位、地区、方向、缓存写入和框架装入 |
| `78293cdcd salvage-a-2`、`5edf9399a salvage-a-3`、`541cdb78c salvage-c-4` | runtime_registry、packed、登记项树和映射交接 | 预备目录、清扫、短文件、旧种子、换包时已有读者 |
| `04ece619f self-d-042`（夜报名 043） | section、pages、files、images，追到旧的 prepared | 映像占用到何时、数据视图区别、共用副本的创建和收尾。prepared.rs 本身在给定区间没有改动 |
| `b25b9cb61 firsthour4`、`4eb88b169`、`c09264e0c`、`895e5c451`、`5772e379a`、`3a35e249d` | 拖放临时稿、remains、drag.m、格式、拖出成品 | 接收不足、改稿、文件被换、失败收尾和重复回报 |
| d-066、067、070、071、077 | file_drop/paths、nested、panels、paste、dosdevices、places | 嵌套共享、选完换根、旧盘复用、登记冲突、面板空名字 |
| d-034、035、069 | shared 共享位回收、目录判空的句柄复核、跨卷硬链接检查和 EXDEV 替身 | 碰桶、换目录、移开旧稿后新稿放不进去时能否还原 |
| d-061、063、073、075、081 | moves 中的旁置、恢复、覆盖分支及对应测试 | 替换过程中换件、同前缀的普通文件、重试是否仍认原件 |
| d-074、078，及两次续表改版 | shared、helpers、peer、leaving、CLI 和管理器 env stop | 窗口与存盘帮手、表名改变、开门到监听之间的空档 |
| d-079、083、087、091 | reboot、record、hive 的发布和恢复 | 旧单、盘根变化、换件、破损和同号新文件 |
| `bd06fd569 self-d-086` | download、install 及等待进度入口 | 忙时读哪个文件、截短和删除时是否仍拿着原件。区间内 `apps/macos/` 和 `scripts/install.sh` 无差异，未做真实 App 安装或升级 |

## 改了哪些

每一行对应一项先失败后通过的测试。宿主文件相对 `base/crates/host/src/`。文件操作遵循 Apple open(2)、stat(2)、link(2)、renameatx_np(2)、unlink(2) 以及 [ADR 0320](../adr/0320-one-home-per-environment.md)。

| 可重现的测试 | 修前实测 | 修后做法 |
|---|---|---|
| `review_image_cleanup` | 当前开机目录、images-1 分别指向夹具里的外部目录，另放文稿和图片，保留结果 `[false, false, false, false]` | prepared.rs 按七项文件身份加地址、数字草稿和开机目录筛选。逐件核对，旧目录只删空的，拒绝经链接清扫 |
| `review_image_exchange` | 填充过程中占用成品名、换掉草稿，两份保留结果 `[false, false]` | 独占建稿、核对文件号、独占换名，失败只收自己的稿。不合格的同名成品保留，交回 image.rs 在本进程另摆 |
| `review_seed_lookalikes` | 用自己刚结束的子进程号摆同名目录、加号、前导零和普通文件，四份全丢 | runtime_registry.rs、packed.rs 按 [ADR 0357](../adr/0357-prepared-seed.md) 的种子格式认头，核对单链接和文件身份。预备目录独占建，用设备号和目录号留凭据，未知残件不动 |
| `review_seed_pipe` | 种子名放 FIFO，500 ms 后 `Err(Timeout)`，测试才接上另一端 | 打开种子和随包文件时不等写端、拒绝末段链接，只用普通文件 |
| `review_previous_tables` | 第 9、10 版稀疏表各持一个进程锁，原来的第 11 版查询答 `[]`，漏了 `[10, 30]` | shared.rs、cli.rs 按 [ADR 0244](../adr/0244-shared-table-between-base-processes.md) 只查旧表在场锁。列举、等待计入旧版，普通启动遇忙退出，停环境不向旧版发结束请求。各版的槽和打开记录仍隔离 |
| `review_loader_callback` | 在原装库位置插入试锁回调，报「装库还拿着查询锁」 | unix_libraries.rs 按 Apple dlopen(3)、[ADR 0373](../adr/0373-coldstart.md)，放开锁再装库和等主线程，先量长度再登记。替身能重入查另一库，未模拟真实库的全部初始化 |
| `review_language_stamp` | 给语言缓存临时名放链接，报「语言缓存改了原件或换走链接」 | nls.rs 独占新建再核对，遇占用照常返回语言。读缓存拒绝管道和链接。未改文案 |
| `review_occupied_draft` | 先放好 reboot.new 和 .2，第一份由「用户原件」变为 `None` | reboot.rs 顺延空名，目录挡路仍保留登记等待重试。测试在 reboot/tests/records.rs |
| `review_drive_table_body` | `+\n正文\n` 被当盘符表，能追加、能保留答 `[true, false]` | reboot/record.rs 按 [ADR 0376](../adr/0376-reboot-root.md) 核对版本及盘符行，接受旧绝对路径和新版目录身份，普通正文不追加、不清理 |
| `review_drive_table_cut` | 首次正文检查过严，第二盘只写到 `Y 123:4` 导致第一盘 `folder.resume` 失败 | 接受写到一半的身份字段，仍不许继续追加。按盘逐行比全文，只有第一盘能换稿 |
| `review_package_names` | 缓存半包和原件为硬链接，另在拿锁后换整包，两份保留结果 `[false, false]` | crates/keainie-wine/src/download.rs 在打开、截短、换名和收尾时核对单链接和在手文件。首次争用回归遇到 `invalid data`，把链接数已为零的文件按已消失重试后通过。另每架构连跑三次，均过 |
| `review_package_publish` | 下载回调在整包名放好 `keep`，发布后读回 `[97, 98, 99]`（abc） | 按 [ADR 0028](../adr/0028-download-cache.md)、Apple renamex_np(2)，download.rs 用 RENAME_EXCL。目标已占或卷不支持就留着半包报错，移走占位原件后可不再下载直接验包 |

## 放心哪些

| 范围 | 依据和实测 | 仍不作保证的地方 |
|---|---|---|
| 目录、旁置和跨卷失败 | 同一临时家模拟 EXDEV，核对源和目标、失败时放回原稿，连同换目录判空和旁置换件，两架构各过 19 项 | 未接触外接盘，未验证不支持独占换名的卷 |
| 同进程映像删除 | [deleting 答卷](../../tools/nt-answers/deleting.windows-2025.txt) 第 10～13 行、`images_are_placed_like_real_windows` 和 NT 的 image、section 测试 | 跨进程映像、NO_EXECUTE、改名和关时删除仍按 [imagedel 题](../../tools/nt-answers/imagedel.c) 等真机答案 |
| 种子与账本 | 随带 rt 的登记、替换 DLL 后重建类，旧表接手、发布时换件、活账移走和添别名均过 | 没测断电、盘满或同时换整包。旧版无凭据的临时目录和没写出头的文件会留下 |
| 拖放 | 拒收、中断、编辑、改父目录、混合清扫和占用盘符的 Rust 用例通过。两架构替身均答 `reader 116/116`、`32/32`、`承诺回报：接齐、首件失败、回报不足、登记拒绝各收尾一次` | 首次误给 drop-receipt 只链 Foundation，缺 AppKit 类而异常，按[原命令](drop-receipt.md)补链后两架构重跑。真访达、跨进程和外接卷未测 |
| 语言与空程序 | `every_translation`、坏译文、地区方向、CLDR 例子和 `stand_in_does_not_link_the_normalizer` 均过，装库实测见下 | 没有逐句校译、真屏排版或 App 窗口验收 |
| 版本和等包 | 旧版锁放开后不再报忙，管理器停环境替身、文件争用、改名后读原进度和模拟续传过 | 没有两套真运行时互启。只能看已经持锁的第 9、10 版，挡不住旧版反向启动、尚未登记的进程和最后复核到系统调用之间的换件。没有联网 |

## Windows 小题

用本次编的宿主、随带 rt 和 `tools/nt-answers/small.sh`，逐题运行，题中开窗仅走无头模式。下面每题 64 位和 32 位结果相同。第二列是得分，第三列是仓库下限。

```text
deleting.c   18 18
lang.c       31 31
drop.c       33 33
droptarget.c  6  6
postdrop.c    8 17
```

`postdrop.c` 的 12 条本地消息中 8 条与[答卷](../../tools/nt-answers/postdrop/windows-2025.tsv)相同。另 4 条为 ANSI、宽字符的发送和投递短名单，实答 `files=1`，Windows 答 `files=0`。这部分不能归给沙盒。
跨进程部分没有验成。日志有「底座：别的进程往这个进程放不了句柄：path must be shorter than SUN_LEN」，lang 和 drop 的空程序预热另有「Operation not permitted (os error 1)」。
查看细账发现拒绝后停止进程间服务复测，没改路径重试。fixtree 留存同题两种位数均为 8/17，本轮没有重新跑修前的小题。
区间内 postdrop.c 和 0070-user32-file-drop.patch 无差异，0576 只增加拖出 RTF。待在沙盒外用 `bash night-tools/small.sh postdrop.c` 比对两版的逐行结果。未改下限。

## 两个现场

用本目录下的稀疏文件模拟旧表，填 KNBASE03、相应长度，在 `(1 << 41) + 测试进程号` 处持一字节写锁。分别测 [9 → 10](many-opens.md) 和 [10 → 11](open-bin.md) 所用的旧表名。
同一目录下用修前和修后的 x86_64 命令行检查。两次输出相同，第二列之后依次是退出码和标准输出，最后一条是在放锁以后。

```text
old --list 0 b''
new --list 0 b'91184\t\n'
new --wait 0 1 b''
new --stop 2 b'silent\t91184\t\n'
new --ntdll-start missing-dll missing-exe 126 b'' b'Could not run: Resource busy (os error 16)\n'
new --wait 0 0 b''
```

按[冷启动的计时办法](coldstart.md)，同一 rt 和临时 C 盘，72fac416e 对本次修改，x86_64 dev、关调试信息。
用 [coldstart.py](../../tools/base-bench/coldstart.py) 的 launch 只跑 `bench.exe start`，各热身一次，每轮互换顺序，20 对。另起一对取 dyld 清单。
临时 HOME 没有系统偏好文件时，未指定语言的中位数 93.252 → 94.358 ms，指定 `KEAINIE_BASE_LANG=en-US` 时 86.130 → 86.222 ms。
两组分别答 `images 508 508 added set() lost set()`、`images 46 46 added set() lost set()`。只设界面语言 `KEAINIE_LANGUAGE` 的对照仍为 508。
nls.rs 在没有偏好文件时间戳时会问系统语言。没有用真实 HOME，也没有据此改变语言选择。两组中位数略升，不能据此断定加速或排除小开销。这次计时在追加残行回归和管理器独占发布前完成，未经过有续装记录和下载的路径。

## 复测

在有 rt、Rust 双目标和命令行工具的测试机仓库根运行。只用新建目录和替身，不碰真实安装。两套工作区均跑过两种架构的 all-targets Clippy（警告当错）和格式检查。

~~~bash
set -eu
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
mkdir -p "$CARGO_TARGET_DIR"
d=$(mktemp -d "$CARGO_TARGET_DIR/review.XXXXXX")
trap 'rm -rf "${d:?}"' EXIT
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_HOME="$d/home" TMPDIR="$d/tmp"
export KEAINIE_BASE_HOME="$d/home/base" KEAINIE_BASE_TRASH_TEST="$d/trash" KEAINIE_BASE_PRINT_TEST=1 KEAINIE_BASE_OPEN_TEST=1
export KEAINIE_BASE_NTDLL="$PWD/rt/lib/wine/x86_64-windows/ntdll.dll"
mkdir -p "$KEAINIE_BASE_HOME" "$KEAINIE_BASE_TRASH_TEST" "$TMPDIR"
for arch in aarch64 x86_64; do
  target="$arch-apple-darwin"
  cargo test --offline --locked -j 3 --target "$target" -p keainie-wine --lib -- download::tests::review_ download::tests::progress_ download::tests::a_package_never_has_two_holders --test-threads=1
  cargo test --offline --locked -j 3 --target "$target" -p keainie --test env_stop -- --test-threads=1
  (cd base
    cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- ::review_ prepared:: reboot::tests:: calls::file_drop:: files::tests::fixed_share:: texts:: --test-threads=1
    cargo test --offline --locked -j 3 --target "$target" -p base-host --lib -- --ignored a_replaced_dll_brings_its_new_classes the_runtime_registers_its_classes --test-threads=1
  )
  for name in drag-receipt drag-formats drop-receipt; do
    fw=Foundation
    if [ "$name" = drop-receipt ]; then fw=AppKit; fi
    clang -arch "${arch/aarch64/arm64}" -mmacosx-version-min=15.0 -fobjc-arc -fblocks -Wall -Werror "base/tests/$name.m" -framework "$fw" -o "$d/$name"
    "$d/$name"
  done
done
~~~

本轮完整选测还含 helpers、nls、面板、粘贴、拖稿清理、存盘旁置与重试、账本恢复等。宿主 aarch64、x86_64 分别为
`234 passed; 0 failed; 8 ignored`、`236 passed; 0 failed; 10 ignored`。其中随包 rt 两项再单独跑，各 `2 passed; 0 failed`。
images、unix_libraries、NT 的 section、image、share、seed、registrar、clipboard 每架构分别过 1、3、56 项。管理器两架构各过 7 个单元测试、4 个 env_stop 测试和 9 个 handoff_docs 测试。
另跑完整 hive 单元测试和部分共享槽用例，两架构各过 65 项，与上述宿主选测有重叠。NT 的 registry、language 另各过 81 项。
上面的复测段原样提取执行，宿主两架构各过 163、165 项，另各过 2 项 rt、5 项下载、4 项停环境。
没有跑全仓库测试。其余跳过项含计时、conwin 准备和运行时库清单，以上命令只复跑主要风险点。

沙盒外另按[真实拖放](drop-receipt.md#沙盒外手验)、[预备中断](prepare-seed.md)、[停环境](env-stop.md)和[换盘根](reboot-root.md)各自的复测说明在专用测试机核对。
其余 d 题只筛标题和文件，未逐项深审目录枚举、通知、注册表视图、真实跨卷改名和网络。没有为未获真机答卷的 Windows 行为增加推断，也没有需要回退的已证实无依据分支。
