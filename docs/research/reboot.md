# 环境重启时换文件、接着安装

单进程能换掉自己，替换中断后重开能接上，改指的 C: 和穿出盘根的链接都没动到外面的文件。跨进程的关机、注销和重启还要在沙盒外验。

2026-12-27，把 `81dacdb7..b44d1e27` 接到 `3916fcb0`。先比了 [0320](../adr/0320-one-home-per-environment.md) 以后七个文件的差异，再按 [0324](../adr/0324-quit-closes-windows-first.md) 核对。依据和取舍见 [0321](../adr/0321-restart-when-nothing-is-running.md)。补丁按现在的次序排在 0080。

## 验什么

- 依据微软的 MoveFileExW、Run and RunOnce Registry Keys、WM_QUERYENDSESSION、WM_ENDSESSION、ExitWindowsEx 和工具目录里真 Windows 的答案。注册表的字节、命令的顺序用 `reboot.c`、`runonce.c`、`runshell.c` 比。没问到的列在最后。
- 一处取消不能算成答应。正在存盘，慢和死了从外面分不清，不能因为过了五秒就杀。一次覆盖在任何一步中断，目标必须是完整的旧文件或新文件，重开后是新版。
- 停环境原题不降底。沙盒拒绝跨进程放句柄就停在那一步，不能把没跑的算通过。没有待办时单独量开机检查，再量从启动到退出。

## 重新看停环境的七处

1. **叫停的入口**　原来 `--stop` 传文件夹、排除谁、期限，还有等久了报给 App 的回调。<br>
   为什么改　注销和关机的 WM_QUERYENDSESSION 标志不同，只有程序叫停时才弹无响应的框。<br>
   更小的改法　把原因、报进度、遇上无响应怎么办放在已有的 Asking 里，共用 stop。保留每条连接和每一轮的号，不另写一套收尾。

2. **答应以后又动过**　原来收到「走」才在程序里重看。<br>
   为什么改　另一家可能已经走了，这一家刚打过字、又开了窗口，用户再点取消就晚了。<br>
   更小的改法　加 Moved 和 ASK_AGAIN，先重问再一起走，最后那一下仍由程序自己核对。重问不置 go，断开最后一条连接清掉答复。通信目录换 p-11，防止旧端误解字节。

3. **刚开的窗口程序**　原来没有可见窗口会留到最后，可能被当作帮手。<br>
   为什么改　WaitForInputIdle 的规矩说明窗口不一定已经摆好，这时还不知道它会不会拒绝。<br>
   更小的改法　沿用 idle 的启动时间和第一次闲下来的记录，只为窗口程序增加 NotYet，最多五秒。控制台和已闲过的照旧。

4. **走一个又来一个**　原来第一轮只要有新的就接着问。<br>
   为什么改　旧记录里曾跟了 81 个，过了二十多秒。反过来，一开始就挡住子进程会断掉 `leave-states.txt` 里 endfeed 的存盘帮手。<br>
   更小的改法　只数已经请过又消失的，达到八个又来新的就先挡住，再问完。通常的 `--stop` 收完才挡，程序明确要求结束会话时在重问前挡。八是本项目防止无限循环的限度。

5. **强制结束**　原来普通停和有期限的硬停都先问，后者到点才收。<br>
   为什么改　ExitWindowsEx 的 EWX_FORCE 明说不发询问。负责重启的进程在 Windows 作业外，在 Mac 上却是请求者的子进程，跟着整家收会停掉自己。<br>
   更小的改法　只给明确强制的请求单列 force，复用 Stopped，只收认过的进程。保留原有硬停、帮手空闲和等存盘的判断。还有收不掉的就不重开。

6. **五秒没答**　原来普通停把没有答话的和拒绝的分别报给 App。<br>
   为什么改　重启要问用户是否结束指定程序。反复退出再进收尾会断开叫停的连接，丢掉正在等的答复。<br>
   更小的改法　只剩 Silent 才在原循环里问，排除提示框本身，程序恢复时核对框的退出码再收。Refused 直接作罢。EWX_FORCEIFHUNG 仍然问用户，明确选择中断才结束那一个。

7. **程序怎么听**　原来 part 已经按轮次、每个叫停者和 Cmd-Q 的状态等答复，按键只算新按下的。<br>
   为什么改　关机和注销要带不同原因，答应后到一起走之间还可能有新输入或新窗口。<br>
   更小的改法　传 Reason，保留 touched_since 和 is_a_new_press，只补答应时的可见窗口号及重问分支。没有改 nt 的 queue.rs。Cmd-Q 先投 SC_CLOSE，普通窗口的取消不会走成会话结束。

**取消能保住什么**　问的阶段拒绝，已经问过的收到 WM_ENDSESSION(FALSE)，大家留下，单子不动。收到 TRUE 后还在存盘的，取消就撤掉这回叫停，底座不替它退出。它自己已经保存的内容、其他已经正常退出的程序都不能倒回去。M10 里分别检查 24 行、END、旧目标和仍在的进程。七秒存完、一直没点的要接着重启。后两种还待跨进程实跑。

## 断点、盘符和故意改错

- 对一次覆盖分别断在抄好单子、取掉登记值、记下文件身份、改名、收尾。每回先读目标，再用新建的 Drives 重新接手。另有一张含先删后挪、互换名字和失败步骤的单子，第二次接手时也打断，和一口气做完比。这里模拟的是中断，没有断电实测。两笔分开登记的删、挪，中间名字可以空着，必须在重开程序以前接上。
- 每个盘都记录真位置。C: 改指后不认，盘内走到另一个已授权盘的链接也不跟。中间各段按 OBJ_DONT_REPARSE 打开，再核对从打开的文件夹得到的位置，末段只动名字。草稿删旧名字再独占新建。
- 一回故意引入三处互相独立的错，把重问改成退出、允许跟随中间链接、跳过中断时尚未完成的那一笔。原始输出如下，恢复后同名测试都通过。

```text
    calls::parting::tests::asking_again_is_not_permission_to_go
    reboot::tests::neither_end_can_escape_the_registered_c_drive
    reboot::tests::replacement_never_loses_the_destination

test result: FAILED. 0 passed; 3 failed; 0 ignored; 0 measured; 623 filtered out; finished in 0.06s
```

## 本次实跑

Apple 芯片 Mac，Rosetta，x86_64-apple-darwin，借来的 `cx-things/rt`，无窗口。自建临时目录、独立 KEAINIE_HOME，未查机器上别人的负载。M10 的 restart.c 编成新旧两版，先开旧版问 which，再 swap，开同一个名字问 which，最后 cmp 和新版相同。标准输出为

```text
旧
1
新
```

另外把测试程序直接链接到下面两个 kernel DLL，调用补丁里的 add_boot_rename_entry 登记覆盖。每次都从 32 位的旧程序换成 64 位的新程序，再开目标问 which，并和新版逐字节比。摘出两次的结果。

```text
i686
add_boot_rename_entry=1 error=0
新
cmp=0
x86_64
add_boot_rename_entry=1 error=0
新
cmp=0
```

0080 在借来的文件副本上用 `patch -f -F 0 -p1`，有原件的三份全打上。材料里缺少 `dlls/user32/user_main.c`，也没有完整 Wine 构建树。取补丁里 ExitWindowsEx 和打过补丁的 kernelbase 登记函数，分别编成两种位数的测试 DLL。wineboot 的新函数用测试入口链接，没带对话框资源。没有验证整套替换后的 Wine。MinGW 编独立的 ExitWindowsEx 时报告头文件声明带 dllimport，测试导出定义覆盖了它。摘录如下。

```text
patching file 'dlls/kernelbase/file.c'
patching file 'programs/wineboot/Makefile.in'
patching file 'programs/wineboot/wineboot.c'
tmp-cx/wine/kernel-i686.dll:     PE32 executable (DLL) (console) Intel 80386, for MS Windows
tmp-cx/wine/kernel-x86_64.dll:   PE32+ executable (DLL) (console) x86-64, for MS Windows
tmp-cx/wine/user32-i686.dll:     PE32 executable (DLL) (console) Intel 80386, for MS Windows
tmp-cx/wine/user32-x86_64.dll:   PE32+ executable (DLL) (console) x86-64, for MS Windows
```

| 题 | 随附运行时 | 接上测试函数 | small.txt 的底 |
|---|---:|---:|---:|
| reboot.c，64 / 32 位 | 各 41/95 | 各 46/95 | 各 46 |
| runshell.c | 1/13 | 13/13 | 13 |
| two/order.c | 40/43 | 没换 | 42 |
| chromium/plife.c，64 / 32 位 | 5/19、5/17，均超时 124 | 没换 | 各 16 |

reboot.c 的源码不动，改链接到测试 DLL 的 ExitWindowsEx。runshell 的临时副本只把 wineboot 的路径换成测试入口。真 Windows 和借来的 kernelbase 写的名字前缀、拒绝非法参数的错误码还有差别。order 差 `ORD/after theirs by them`、`nozorder`、`under mine` 三行。两道跨进程题都报过放不了句柄，不能据此降低原来的底。摘录如下。

```text
x86_64 46/95
i686 46/95
没特权 ExitWindowsEx 重启：0 1314
shell 13/13
plife exit=124 5/19
plife32 exit=124 5/17
order exit=0 40/43
```

## 冷启动

每次都在同一个已经建好的环境里开第一个程序。用 MinGW 的 x86_64 gcc 加 `-O1 -static` 编 `int main(void){return 0;}`，在程序所在目录用 Python 的 subprocess.run 等 `[base, "--ntdll-start", ntdll, "empty.exe"]` 退出，三个标准流都接空设备。用 perf_counter_ns 计时，原版和新版每对交换次序，前四对预热不算。单位毫秒，两边用同一套 .so。这里的冷启动指环境没有存活进程，没清系统文件缓存。

| 构建、每边次数 | 最快，原 → 新 | 最快一成平均，原 → 新 | 中位，原 → 新 |
|---|---|---|---|
| dev 100，第一次，和测试有重叠 | 142.453 → 142.924 | 143.658 → 144.397 | 150.020 → 150.669 |
| dev 100，第二次 | 147.700 → 147.310 | 148.462 → 148.757 | 152.528 → 153.771 |
| dev 100，改完时区那一笔 | 140.707 → 141.345 | 141.632 → 142.694 | 146.627 → 146.973 |
| release 250，最后一版 | 105.704 → 105.008 | 107.537 → 107.249 | 113.951 → 113.291 |

release 的中位相差 −660 微秒，按每对相减再取中位是 −217 微秒。这轮没量出变慢。dev 最后一轮的中位多 346 微秒，不把两者当成同一组，不能说多了这一步反而更快。

第一次只量函数，没看出实际开空程序每次还会写 221 字节的时区值。直接看临时账本，连续三回账尾是 32709、32930、33151，记号是 32489、32710、32931，次次失效。现在确认只有一笔无关改值才延续上次的结论。再读三回分别是 33372 / 33373、33593 / 33594、33814 / 33815，都是账尾加一。登记 RunOnce 或待换单子以后再写普通值不能盖掉失效，单测另查。

**只多读一个值的范围**　只指独占并接好注册表以后，确认没有待办的 begin_day。复用原本就读的账尾，额外读一个映射的 64 位数。首次、换账本、可能改过待办时重新查。整次启动还要防止碰上正在重启的环境、检查程序本身有没有换过，不能把函数的时间当成整个进程的增量。

复测函数用 `(cd base && nice cargo test --offline --locked -j 4 -p base-host --lib --target x86_64-apple-darwin -- cost_of_an_empty_day --ignored --nocapture)`。每轮一百万次，扣同样传参、取回答复的空循环。构建环境变量见下。x86_64 测试构建的五轮中位多 **0.0099 微秒**。

```text
空循环 0.0091，没有待办 0.0183，多 0.0092 微秒
空循环 0.0088，没有待办 0.0187，多 0.0099 微秒
空循环 0.0088，没有待办 0.0187，多 0.0099 微秒
空循环 0.0088，没有待办 0.0185，多 0.0096 微秒
空循环 0.0089，没有待办 0.0191，多 0.0101 微秒
```

## 构建和 Rust 测试

根工作区和 base 的 fmt、根工作区 clippy、base 默认目标和显式指定 aarch64、x86_64 的 clippy 都退出 0。构建使用 `nice cargo`，构建和检查都加 `--offline --locked -j 4`（fmt 只用 `--all --check`），clippy 加 `--all-targets -- -D warnings`。改过的脚本通过 bash -n 和 ShellCheck 的 error 级检查。最后一轮摘录如下，xt 和 native 下的数字只取 base-host。

```text
rootfmt=0
fmt=0
bld=0
xcl=0
cl=0
armcl=0
xt=0
test result: ok. 524 passed; 0 failed; 6 ignored; 0 measured; 97 filtered out; finished in 25.37s
rootcl=0
ntpe=0
native=0
test result: ok. 470 passed; 0 failed; 4 ignored; 0 measured; 72 filtered out; finished in 21.27s
mac=0
```

- `cargo test -p base-nt -p base-pe --no-fail-fast` 在原生和 `--target x86_64-apple-darwin` 各过 982，失败 0，各有 3 个要求指定外部运行时的测试标了忽略。两边没有把这些重复加进 host。
- base-host 只跑库测试。x86_64 另单跑了手动计时和 400 个线程抢着接手未做完的那一例，后者原文是 `test hive::tests::one_of_many_goes_on_with_what_was_left ... ok`。没有运行整个仓库的全部测试。
- 为遵守目录、无窗口和沙盒限制，host 过滤了 `net::tests`、`watch::tests`、`peer::tests`、`leaving::tests`、`cocoa::pasteboard`、`adapters::tests`、`calls::system::tests::the_mac_answers_make_sense`、`times::tests::another_process_is_measured_in_the_same_units`。过滤项是未验证，不能说它们都会失败。尤其 `peer::tests::nobody_is_ended_while_someone_stays`、挂起进程和帮手一家子的题需要补验。
- 这里的 .git 索引只读。第一次尝试三方合并报 `fatal: Unable to create '/private/tmp/claude-501/s/818295191470/scratchpad/ag/cx/a/.git/index.lock': Operation not permitted`。只在工作树里按共同父版本、旧改动、当前版本合并，没有写索引、提交或推送。

## 沙盒内外

`leave.sh` 先跑两条，不带参数开一次能自己退出的测试程序；`leave-states.sh` 在预热那次检查。错误原文如下。两个脚本都退出 2，后面需要跨进程的题没跑。调低调度优先级也未获准，nice 自己继续执行了命令。没有改沙盒权限。

```text
leave=2
nice: setpriority: Operation not permitted
对：没人用过的环境，一个也没有
对：只是问问，不建文件夹
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
leave-states=2
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
```

macinput.sh 的无窗口分支调用 quit.py，十种都退出 0。没有实跑 AppKit 窗口和真正的键鼠事件。摘录如下。

```text
ordinary  0  ready / main SC_CLOSE / main close
tray  0  ready / main SC_CLOSE / main close / main query 1 / main end 1 / main close
cancel  0  ready / main SC_CLOSE / main close / answer 2 / visible
two  0  ready / other SC_CLOSE / other close / main SC_CLOSE / main close
```

### 沙盒外复跑

在仓库根目录，用打齐 0080 的底座运行时目录作 RT，里面要有 lib/wine。用新的空目录，leave.sh 最后会带上 leave-states.sh，单独重跑格子时用下面第二条。还要跑有窗口程序拒绝、用户取消、帮手正在存、看门狗接替、硬停、并发登记、半路停进程、RunOnce 再次要求重启，以及 order 和两种位数的 plife。small.sh 会跑整份小题。

```bash
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_RT="${RT:?先指定完整运行时目录}"
export CARGO_TARGET_DIR="$PWD/target-cx" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
mkdir -p "$CARGO_TARGET_DIR"
export TMPDIR="$(mktemp -d "$PWD/target-cx/reboot.XXXXXX")"
export KEAINIE_HOME="$TMPDIR/home"
mkdir -p "$KEAINIE_HOME"
(cd base && nice cargo build --offline --locked -j 4 --target x86_64-apple-darwin -p base-host)
b="$CARGO_TARGET_DIR/x86_64-apple-darwin/debug/keainie-base"
n="$RT/lib/wine/x86_64-windows/ntdll.dll"
nice bash tools/nt-answers/leave.sh "$b" "$n" "$TMPDIR/leave"
nice bash tools/nt-answers/leave-states.sh "$b" "$n" "$TMPDIR/grid"
nice bash tools/nt-answers/macinput.sh "$b" "$n" "$TMPDIR/quit"
M10_ONLY="restart steps" nice bash tools/milestones/M10-install.sh "$b" "$n" "$TMPDIR/material"
nice bash tools/nt-answers/small.sh "$b" "$RT" "$TMPDIR/small"
(cd base && nice cargo test --offline --locked -j 4 --all --lib --target x86_64-apple-darwin)
```

### 留给真 Windows 的问题

用可重启、可恢复快照的测试机问。单子里名字前面的 `*1`、`*2` 到底决定什么？开机时目标只读、源已换过或操作不成功，保留哪几笔？两次重启请求相撞，后一次 ExitWindowsEx 返回什么？目前并发调用的 1115 参照 InitiateSystemShutdownEx，失败的一笔报告后跳过，长时间无响应先问人，都是这里的选择。
