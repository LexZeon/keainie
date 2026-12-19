# SPDX-License-Identifier: MIT
# 对答案：compare.awk <被测的答案.tsv> <标准答案.tsv>…。标准答案可以有几份（不同版本的真 Windows），和其中任意一份一样就算对。
# 被测的没跑完、没有标准答案时退出码是 1；有题没对上不算失败（要比有没有退步，用 answers.sh ratchet）。
# 先列出没对上的题，最后三行是总数：题数、按系统调用算的分数（一种调用的题全对才算 1 分，ADR 0120）、没对上的调用。
# 异常怎么交给程序（exception/）不是系统调用，也单算一项，全对才算 1 分（ADR 0146）。
# 开子进程（CreateProcess/）经公开的 CreateProcessW 问，也单算一项（ADR 0209）；全局原子的 Win32 这一层（GlobalAtom/）也是（ADR 0217）。
# 共享数据页里的时间（SharedTime/，经 GetTickCount、GetTickCount64、QueryInterruptTime 问，程序直接读那一页）也单算一项（ADR 0231）。
# 共享数据页里的处理器特性（Processor/，经 IsProcessorFeaturePresent 问）也单算一项（ADR 0264）。
# fail-fast（fastfail/，经 __fastfail 的 int 0x29 和 RaiseFailFastException 问）也单算一项（ADR 0265）。
# 系统时钟的精度（TimerResolution/，经 NtQueryTimerResolution、NtSetTimerResolution 和 winmm 的 timeBeginPeriod 问）也单算一项（ADR 0269）。
# 有名字的对象：打开、两次建、类型不对、Local 和 Global、跨进程开、等、放、死了放开（ADR 0288）（Named/，q_named.h）也单算一项。
# 按线程号等提醒和靠它的 WaitOnAddress、SRW 锁、条件变量（ADR 0293）（AlertByThreadId/、WaitOnAddress/、SrwCondition/，q_alert.h）各单算一项。
# Win32 这一层按句柄查文件信息（ADR 0294）（FileByHandle/，q_stat.h）单算一项。
# PEB 里系统填的字段（ADR 0309）（Peb/，probe.c）单算一项。
# IO 完成端口（v5-22）（IoCompletion/，q_iocp.h，经 kernel32 的公开函数问）单算一项。
# 有名字的管道等人来连（v5-23）（PipeListen/，q_listen.h，经 kernel32 的公开函数问）单算一项。
BEGIN { FS = "\t" }
{ sub(/\r$/, "") }
$1 == "END" { ended[FILENAME] = 1; next }
$1 !~ /^(Nt[A-Za-z]+|exception|CreateProcess|GlobalAtom|SharedTime|Processor|fastfail|TimerResolution|Named|AlertByThreadId|WaitOnAddress|SrwCondition|FileByHandle|Peb|IoCompletion|PipeListen)\/[a-z0-9_]+$/ { next }
FILENAME == ARGV[1] { got[$1] = $2; next }
{
    if (!($1 in seen)) { seen[$1] = ++total; order[total] = $1 }
    if (!(($1, $2) in std)) { std[$1, $2] = 1; want[$1] = want[$1] (want[$1] == "" ? "" : " 或 ") $2 }
}
END {
    if (!ended[ARGV[1]]) { print "没跑完：" ARGV[1] " 里没有 END"; failed = 1 }
    if (!total) { print "没有标准答案"; failed = 1 }
    for (i = 1; i <= total; i++) {
        id = order[i]; split(id, part, "/"); call = part[1]
        if (!(call in asked)) { calls[++ncalls] = call }
        asked[call]++
        if (id in got && ((id, got[id]) in std)) { right++; ok[call]++ }
        else printf "没对上\t%s\t标准：%s\t实际：%s\n", id, want[id], (id in got) ? got[id] : "没有回答"
    }
    for (id in got) if (!(id in seen)) print "标准答案里没有这题：" id
    for (i = 1; i <= ncalls; i++) {
        if (ok[calls[i]] == asked[calls[i]]) good++
        else bad = bad " " calls[i] "(" ok[calls[i]] + 0 "/" asked[calls[i]] ")"
    }
    if (bad == "") bad = " 无"
    printf "题\t%d / %d\n分数\t%d / %d\n没全对的调用\t%s\n", right, total, good, ncalls, substr(bad, 2)
    exit failed
}
