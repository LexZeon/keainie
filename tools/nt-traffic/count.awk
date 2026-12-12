# SPDX-License-Identifier: MIT
# 读 Wine 的跟踪（trace+syscall,trace+server），数被测程序用了哪些调用：第一个被跟踪的进程；它是 start.exe 时（32 位程序、
# 没写路径的程序，Wine 都先开 start.exe 中转），改数它启动的那个进程。
# 输出（制表符分隔）：类别 名字 次数 其中主线程的次数。类别：nt（ntdll 的系统调用）、win32（窗口和画图的系统调用）、server（wineserver 请求）、
# 最后几行是 total。跟踪里同一条线程的行都以「线程号:」开头，线程号怎么归到进程，看 init_first_thread 和 new_thread 的回复。
{
    colon = index($0, ":")
    tid = substr($0, 1, colon - 1)
    if (tid !~ /^[0-9a-f][0-9a-f][0-9a-f][0-9a-f]+$/) next
    rest = substr($0, colon + 1)
}
rest ~ /^ init_first_thread\(\) = 0 / {
    match(rest, /pid=[0-9a-f]+/)
    pid[tid] = substr(rest, RSTART + 4, RLENGTH - 4)
    if (target == "" || pid[tid] == follow) { target = pid[tid]; main = tid; follow = "" }
}
# process=ffffffff 是在自己的进程里开线程；别的句柄是给刚建的子进程开，那条线程自己会再报 init_first_thread
rest ~ /^ new_thread\( / { own[tid] = (rest ~ /process=ffffffff/) }
rest ~ /^ new_thread\(\) = 0 / && own[tid] {
    match(rest, /tid=[0-9a-f]+/)
    pid[substr(rest, RSTART + 4, RLENGTH - 4)] = pid[tid]
}
target != "" && pid[tid] == target && tid == main && rest ~ /^ create_file\( .*\\\\start\.exe"/ { via_start = 1 }
via_start && pid[tid] == target && rest ~ /^ new_process\(\) = 0 / {
    match(rest, /pid=[0-9a-f]+/)
    follow = substr(rest, RSTART + 4, RLENGTH - 4)
    via_start = 0
}
{ kind = "" }
rest ~ /^SysCall +[A-Za-z_0-9]+\(/ {
    name = rest; sub(/^SysCall +/, "", name); sub(/\(.*/, "", name)
    kind = (name ~ /^Nt(User|Gdi)/) ? "win32" : "nt"
}
# 请求行是「名字( 参数 )」，回复行是「名字() = 结果」，只数请求
rest ~ /^ [a-z_0-9]+\( / {
    name = rest; sub(/^ /, "", name); sub(/\(.*/, "", name)
    kind = "server"
}
kind != "" {
    # 进程的第一批请求在拿到进程号之前就发出了，先按线程记着，最后再归
    n[tid SUBSEP kind "\t" name]++
}
END {
    for (k in n) {
        split(k, part, SUBSEP)
        if (pid[part[1]] != target) continue
        split(part[2], f, "\t")
        total[part[2]] += n[k]; sum[f[1]] += n[k]
        if (part[1] == main) { m[part[2]] += n[k]; msum[f[1]] += n[k] }
    }
    for (k in total) printf "%s\t%d\t%d\n", k, total[k], m[k]
    split("nt win32 server", kinds, " ")
    for (i = 1; i <= 3; i++) printf "total\t%s\t%d\t%d\n", kinds[i], sum[kinds[i]], msum[kinds[i]]
}
