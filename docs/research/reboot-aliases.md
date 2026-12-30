# 续装用盘符别名登记删除和覆盖（B137⑯）

[devpath 真机答卷](../../tools/nt-answers/firefox/devpath.windows.txt)用文件号核对了几种 NT 名字。dos、dosdevices、global、volume、systemroot、globalroot 和 globalroot_dos 都答 00000000 same=1。
Server 2025 的 [64 位](../../tools/nt-answers/reboot.windows-2025.txt)和 [32 位](../../tools/nt-answers/small32/reboot.windows-2025.txt)答卷里，删除的目标为空，允许覆盖的目标前有感叹号，连续登记时保留前面的请求。
前一题问能否打开同一个文件，后一题问登记内容。重新进环境时怎样认 Mac 上的原目录，按 [ADR 0321 第 3、4、8 条](../adr/0321-restart-when-nothing-is-running.md)、[0370](../adr/0370-reboot-root.md) 和 [0376](../adr/0376-reboot-root.md)。
[gap](gap.md) 第 130、131 题 reboot.c 的差 48 行都是估数，本轮不改分。

## 同一个 Y 盘，前后两个目录

原先登记只从 `\??\X:` 取盘符，执行时却能解析卷设备名和其他写法。若只有别名，程序登记成功，重开却找不到对应的行，文件留在原处。
若有另一笔用普通盘符，前一笔也会借那一行认盘。[临时盘测试](../../base/crates/host/src/reboot/tests/aliases.rs)先把 Y 指向甲，再指向乙，分两次登记，取走登记后中断，记好第一笔后再中断。
在 6292cce98 上先加七个测试，连原有计时题一起跑。两架构都只过了计时题。下列为 aarch64 输出摘录，第一行乙的 doc 原为「用户」，第二行乙的 doc 已经没了。

~~~text
\Device\HarddiskVolume25\temp|*2!\GLOBAL??\Y:\doc|\??\Y:\other|| 甲={"doc": "旧稿", "other": "待删", "temp": "新版"} 乙={"doc": "邻件"}
*1\DosDevices\y:\doc||\??\Y:\other|| 甲={"doc": "旧稿", "other": "待删", "temp": "新版"} 乙={"temp": "邻件"}
旧单 None 追加=true 动了文件=true 乙={}
test result: FAILED. 1 passed; 7 failed
~~~

## 怎样核对

- [NT 拆单](../../base/crates/nt/src/reboot.rs)沿用 reboot.c 的两种记号和覆盖标志。普通盘符保留原有范围，别名交给接手时的文件解析器。按底座 QueryDosDevice 的配对逐一核对 A 到 Z，包含两个方向、大小写混写和多位卷号。卷号 25 是底座的 Y，真机题用 QueryDosDevice 取回本机设备名。
- [登记](../../base/crates/host/src/reboot.rs)只对新加的请求查目录，缺盘仍记短行。同盘两个不同的根都不动，C 盘的后续删除照办。反过来，后一个登记者只追加 C 盘操作，即使看不到 Y，前面用别名登记的覆盖仍能在原来的 Y 完成。
- [盘符表](../../base/crates/host/src/reboot/record.rs)的版本行不变。用到别名才在表内另写一行 `+A`，不能把它当表头。表里只有旧记号时，即使同盘已经有完整目录行，也不能证明别名属于这个目录。抄单前查原值，接手已有进度时查本内原文。无法核对就分别留到 reboot.old 和 reboot.old.todo。测试里还逐字节核对进度本的留底。
- 第一次要补 `+A` 前，也重新看旧值和进度本。旧版留有未经核对的别名，就记混写，避免后来一笔给早先的别名补证明。另测同一登记者先记普通名、中途别的写者直接写了别名、原登记者再追加别名。表尾不全时拒绝登记，放回原表后重试成功。

## 本机复测

只用本工作区的临时目录。单测试线程，同进程重开账本，单测只查手上文件所在卷。首版别名、恢复和计时共 20 项，两架构各过 20 项。
定稿宿主选 reboot、hive::tests 和 calls::keys::tests，略过 400 线程一题和手动测试，另用独立家跑失败通知。NT 选 reboot、dos、file::tests、share 和 registry。
专项 11 题和正常登记计时共跑三轮，和宿主合测有重叠。

~~~text
\Device\HarddiskVolume25\temp|*2!\GLOBAL??\Y:\doc|\??\Y:\other|| 甲={"doc": "旧稿", "other": "待删", "temp": "新版"} 乙={"doc": "用户", "other": "旁件", "temp": "邻件"}
旧单 Some(Taken) 追加=true 动了文件=false 乙={"doc": "用户", "other": "旁件", "temp": "邻件"}
aarch64 宿主 test result: ok. 296 passed; 0 failed; 16 ignored
x86_64 宿主 test result: ok. 299 passed; 0 failed; 17 ignored
两边 NT test result: ok. 193 passed; 0 failed; 8 ignored
两边通知 test result: ok. 1 passed; 0 failed
两边专项每轮 test result: ok. 12 passed; 0 failed
~~~

根和底座格式、两架构全目标 Clippy 禁警告均过。x86_64 初编命中缓存，重编 15.12 秒。xcrun 和链接器提示取不到 `DARWIN_USER_TEMP_DIR`。

## 普通盘符登记

未优化的宿主单测，一次登记 1 或 16 个普通盘符，计盘符表落盘，九次取中位微秒。初测 aarch64 的 16 盘从 1689 到 2744、2906、4247。
为分清同机不同时段的差异，又从 6292cce98 导出 base 到本轮临时目录编旧版。旧版和定稿各跑六轮，每轮换一边先跑。下表保留每轮中位数，末列取六轮的中位数。

| 架构 | 盘数 | 改前 | 改后 | 改前 → 改后 |
|---|---:|---|---|---|
| aarch64 | 1 | 784、608、558、600、782、607 | 740、724、645、531、620、550 | 607.5→632.5 |
| aarch64 | 16 | 2082、1688、1570、1621、1585、1729 | 2014、1957、1509、1519、1562、1492 | 1654.5→1540.5 |
| x86_64 | 1 | 1119、873、876、949、822、1067 | 778、686、579、1089、655、919 | 912.5→732 |
| x86_64 | 16 | 3281、2327、2121、2106、3157、2099 | 1804、1831、1846、1950、2236、2096 | 2224→1898 |

交替跑时，aarch64 单盘中位多 25 微秒，其他三组中位较低。各组都受文件同步等待影响，不能据此推断安装耗时。没有量真实安装包或使用别名时多写一行的成本。

## 交替计时后的检查

两版用了同一个 target-cx。回到当前树复编时，Cargo 复用了计时的旧版 NT 库，宿主报「cannot find function `roots` in module `reboot`」。
将本轮生成的两架构旧库和宿主测试程序移到旧版临时目录后，从当前树重新编译。另把旧进度本测试收紧，先确认能读到原本，再逐字节比较留底。
重新跑完上面的检查和合测，数量相同。另两边各跑一轮专项，均为 12 passed，0 failed。最后重编 x86_64 用了 15.82 秒。
自动审批分别拒绝清理计时副本和测试家（`approval request failed`，无具体原因），未重试。保留 target-cx 下的 old076、new076-aarch64、new076-x86_64、home076、tmp076。临时盘均由单测收掉。测试家只剩共享表，临时目录只剩 xcrun_db。

## 沙盒外复跑

在有配套 rt、离线依赖和 timeout 的独立 Mac 验收树根运行。下面先复跑专项，再让运行时的 reg.exe 在临时家登记一次源、目标都用别名的覆盖。
将 Q 盘原目录移开，另建同名目录，第一次重开两份都应保留。重新登记后第二次重开，只动新目录。命令只用底座的登记项，不请求重启。
脚本已过 bash -n 和 ShellCheck。普通构建会查系统卷，这里只跑了限于本卷的单测。没有运行下面的客体、真实并发安装、外盘重挂、断电或混用多个版本。
更早的程序不认识 `+A`。退版前宜先做完续装。首次读取之前整张表被改成另一张有效表、最后复查后到动文件之间再换件，仍可能认错目录。

~~~bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_BASE_ONE_DISPLAY=1 KEAINIE_BASE_RT="$PWD/rt"
unset KEAINIE_BASE_TEST_LOCAL_VOLUME KEAINIE_BASE_HOME KEAINIE_BASE_BATCH
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/aliases076.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
export TMPDIR="$work/tmp" KEAINIE_HOME="$work/home"
mkdir "$TMPDIR" "$KEAINIE_HOME" "$work/bin"
(
    cd base
    for arch in aarch64 x86_64; do
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-nt --lib -- reboot:: dos:: --test-threads=1
        cargo test --offline --locked -j 3 --target "$arch-apple-darwin" -p base-host --lib -- reboot::tests::aliases:: --test-threads=1
    done
    cargo build --offline --locked -j 3 --target x86_64-apple-darwin -p base-host
)
bin=$CARGO_TARGET_DIR/x86_64-apple-darwin/debug
out=$(find "$bin/build" -name winemac.so -exec ls -t {} + | sed -n '1p')
test -n "$out"
cp "$bin/keainie-base" "$bin/libbase_host.dylib" "${out%/*}"/*.so "$work/bin/"
ntdll=$KEAINIE_BASE_RT/lib/wine/x86_64-windows/ntdll.dll
key='HKLM\SYSTEM\CurrentControlSet\Control\Session Manager'
for arch in x86_64 i386; do
    (
        export KEAINIE_HOME="$work/$arch" HOME="$work/$arch"
        state=$KEAINIE_HOME/base
        q=$KEAINIE_HOME/共享
        old=$KEAINIE_HOME/原处
        mkdir -p "$state/drive_c" "$state/dosdevices" "$q"
        ln -s "$q" "$state/dosdevices/q:"
        cd "$state/drive_c"
        reg() {
            timeout --foreground 40 "$work/bin/keainie-base" --ntdll-start "$ntdll" \
                "$KEAINIE_BASE_RT/lib/wine/$arch-windows/reg.exe" "$@" </dev/null
        }
        register() {
            reg add "$key" /v PendingFileRenameOperations /t REG_MULTI_SZ /s '|' /d '\DosDevices\Q:\temp|!\GLOBAL??\Q:\doc' /f
            grep -Fx '+A' "$state/reboot.drives"
            grep -E '^Q [0-9]+:[0-9]+:-?[0-9]+ /' "$state/reboot.drives"
        }
        printf '新版' > "$q/temp"
        printf '旧版' > "$q/doc"
        register
        mv "$q" "$old"
        mkdir "$q"
        printf '邻件' > "$q/temp"
        printf '用户' > "$q/doc"
        reg query "$key" >/dev/null
        test "$(cat "$q/doc")" = 用户 && test "$(cat "$q/temp")" = 邻件 || exit 1
        test ! -e "$state/reboot.drives"
        register
        reg query "$key" >/dev/null
        test "$(cat "$q/doc")" = 邻件
        test ! -e "$q/temp"
        test "$(cat "$old/doc")" = 旧版
        test "$(cat "$old/temp")" = 新版
        test ! -e "$state/reboot.drives"
        test ! -e "$state/reboot.todo"
        echo "$arch 换根保留，重登后覆盖"
    )
done
~~~
