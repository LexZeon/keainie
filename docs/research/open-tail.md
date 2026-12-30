# 大批文件关掉以后，别的进程查名字还要看多少项（B141⑮）

> 以下为旧提交 `70fc2c63` 的 self-d-034 记录。本批直接采用[第 11 版](open-bin.md)。第二批复验另列。

依据真 Windows Server 2025 的 [save 答卷](../../tools/nt-answers/two-files/save.windows-2025.txt)。
`writing_7_MoveFileEx` 答 `5 wrote=1 doc=later new=new`，即使允许共享删除，也不能盖掉正写着的名字。
`that_open_name_covered` 和 `other_open_name_covered` 还区分同一文件的两个硬链接名。
[上次加续表](many-opens.md)后，登记 960 个名字，关到只剩头一个，查不在表里的文件仍看 960 项。
这里沿用 [ADR 0244](../adr/0244-shared-table-between-base-processes.md)，只缩短要看的范围。

## 哪些项可以跳过

[共用表](../../base/crates/host/src/shared/opens.rs)的槽里，别的进程能查名字、替它换凭据。
打开的记录不能搬，关到一半也不能把后面还活着的漏掉。原来的空位按归还的先后倒着发，
末尾空了多少无从得知。现在每个进程自己用 16 个 64 位字标出占用项，先填最前面的洞。
只记本槽，续表照旧。位图固定 128 字节，另有一个计数，原来的空位向量按需分配，1024 个项号本身就要 8192 字节。

- 先写好再扩大查找范围。按最低空位登记，所以超出原范围的只可能是紧挨着的下一项。
- 先擦凭据再还位。头 64 项开关频繁，单独关它们不缩。其余每空出一整组就找一次最高的在用项，
  尾部空出至少 32 项才缩，避免反复跨过一组的边界时每次都写表头。高位还有名字时，中间的空位仍要看。
- 两步用同一把本地锁。共用表头低 32 位记范围，高位另记溢出标记和续表计数。
  缩短时只原子减掉空尾的长度，不回写读到的整个字。续表的借还和改名规则没变，
  仍给设删除的留 64 项。表长 32686080 字节，仍是第 10 版。

## 实测

2026-12-28，2b6b7f32 加本轮前已有改动。aarch64 release，直接跑原题 `measure_many_opens`。
同一文件开两次，第一份登记一批不同文件号，第二份查一个不存在的文件 2000 次，然后按登记顺序关掉除头一项以外的所有名字再查 2000 次。
登记按整批耗时除以项数，查找按单次算，单位纳秒，含扫描各进程槽的开销。不计关文件，没量实际应用耗时。

| 名字数 | 操作 | 改前七轮 | 改后七轮 | 中位数 |
|---:|---|---|---|---:|
| 960 | 登记 | 38、10、12、13、13、12、13 | 46、13、14、14、14、14、14 | 13 → 14 |
| 960 | 查缺 | 653、654、651、651、651、652、653 | 627、611、648、647、645、645、648 | 652 → 645 |
| 960 | 剩头一项时查缺 | 652、651、652、649、647、652、651 | 221、231、235、236、236、236、242 | 651 → 236 |
| 10240 | 登记 | 110、37、35、35、34、35、34 | 161、44、41、41、40、38、38 | 35 → 41 |
| 10240 | 查缺 | 778、779、778、776、774、777、780 | 777、780、785、795、791、774、785 | 778 → 785 |
| 10240 | 剩头一项时查缺 | 654、651、651、653、654、650、650 | 238、238、240、241、240、235、241 | 651 → 240 |

两档剩头一项的查缺时间降了约 64% 和 63%。原来每轮都报「本槽查到第960项」，现在都到第 1 项。
满表查缺变化很小，登记中位数分别多 1 和 6 纳秒。原来空位向量能直接弹出一项，现在要找第一个有空位的字，缩过以后重新长大还要改表头。
这次两版先后跑，不能据此分清波动和各步成本。另编两版准备交替跑时，target-cx 连同产物消失，aarch64 和 x86_64 都没拿到交替数据。

## 守住什么

原来的手动题不改。新增两道自动题，另把原来并发登记 10240 项的题末尾改为检查按顺序关完后整个表头为零。
同一个进程里独立打开同一张表，查共享的那份用另一把文件锁。

- `closing_a_batch_shortens_the_scan_without_moving_live_names` 先放满普通项，再放一项续表和一项预留。
  中间关空后，预留的那个名字还得看得到。关了它，借来的那项还要跟着改名。再填满，逐项核对文件号和凭据，另一份表要查到最后一项。
  最后倒过来关，正反两次都要求不超过 64 项。改前 aarch64 失败，输出「正序 961，逆序 961」。
- `trimming_and_returning_extra_entries_keep_the_same_survivors` 连做八次，同一槽分两条线程归还普通项和续表项，各留一个。
  核对两个文件号、续表计数和最后的上界。原有同桶重用、溢出、删除交接、换槽和共享模式题一起跑。

两种架构各有以下两行。忽略的是上面另跑的手动计时。没跑强停子进程及其配套入口。

~~~text
test result: ok. 35 passed; 0 failed; 1 ignored
test result: ok. 18 passed; 0 failed; 0 ignored
~~~

## 复测

从仓库根运行。改前、改后都跑同一个计时题，改前版本取本次改动前的 shared.rs 和 shared/opens.rs。
最后一条是待补的 x86_64 计时。运行期间 target-cx 多次消失，原因未明。中断的项目见旧提交的 `docs/night/self-d-034.md`。

~~~sh
set -eu
unset KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/open-tail.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export KEAINIE_HOME="$work/home" TMPDIR="$work/tmp"
mkdir "$KEAINIE_HOME" "$TMPDIR"
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- shared::opens:: shared::tests:: shared::turn:: --test-threads=1 --skip a_killed_process --skip child_holds
        cargo test --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- share:: file::tests:: --test-threads=1
    done
    cargo test --locked -j 3 --release --target aarch64-apple-darwin -p base-host --lib measure_many_opens -- --ignored --nocapture
    cargo test --config 'profile.test.package.base-host.opt-level=1' --locked -j 3 --target x86_64-apple-darwin -p base-host --lib measure_many_opens -- --ignored --nocapture
)
~~~

真父子进程、强停、跨卷和应用存盘耗时未验。续表单个桶也满了仍会漏。沙盒外在有配套 rt 和 MinGW 的 Mac 仓库根跑下行，
复用[上次的命令](many-opens.md#沙盒外复测)核对两种位数的 `save --many`。它考 1200 项还开着的情况，批量关闭后的范围由上面的单测检查。
真 Windows 大批量的答案仍按[原题单](questions-for-windows.md#b141-大量打开后存盘)收。

~~~bash
sed -n '/^~~~bash$/,/^~~~$/p' docs/research/many-opens.md | sed '1d;$d' | bash
~~~
