# SPDX-License-Identifier: MIT
# 盯着交完记录（base/d3d12 的 KEAINIE_D3D12_SUBMIT_LOG）：哪个命令缓冲交出去超过给定的秒数还没做完，就把它那一行打出来，
# 停掉点了名的进程，退出码 3。GPU 上有命令做不完时，越早把交它的进程停掉越好（系统的窗口服务跟着卡住，整台机器会没反应）。
#   python3 -I tools/gpu-health/stall.py <交完记录> <秒> <进程样式>...
# 进程样式交给 pgrep -f（按整条命令行匹配）。只该写自己启动的程序；自己别的命令的命令行里别带这些样式，会被一起停。
# 记录里「交 N …」是交出去、「完 N」是做完，「完 N」后面还有字是 GPU 报了错，照原样打出来。
# 库里自己也有保险（KEAINIE_D3D12_HANG_SECONDS），这个脚本是外面的第二道：它不靠被盯的进程自己还能动。
import os, signal, subprocess, sys, time

if len(sys.argv) < 4:
    sys.exit('用法：stall.py <交完记录> <秒> <进程样式>...')
path, limit, patterns = sys.argv[1], float(sys.argv[2]), sys.argv[3:]
waiting = {}  # 号 -> (看到的时刻, 那一行)
position = 0
while True:
    try:
        with open(path, 'rb') as f:
            if os.fstat(f.fileno()).st_size < position: # 有人把记录清空重记了（play.sh）：清掉的里头可能有「完」，以前等着的都不算
                position = 0
                waiting.clear()
            f.seek(position)
            data = f.read()
        keep = data.rfind(b'\n') + 1
        position += keep
        for line in data[:keep].decode('utf-8', errors='replace').splitlines():
            parts = line.split()
            if len(parts) < 2: continue
            if parts[0] in ('交', '分交'):
                waiting[parts[0] + parts[1]] = (time.time(), line)
            elif parts[0] in ('完', '分完'):
                waiting.pop(('交' if parts[0] == '完' else '分交') + parts[1], None)
                if len(parts) > 2: print('GPU 报错：' + line, flush=True)
    except FileNotFoundError:
        pass
    now = time.time()
    late = sorted((seen, line) for seen, line in waiting.values() if now - seen > limit)
    if late:
        print('卡住了：%d 个命令缓冲交出去 %.0f 秒没做完，最早的：' % (len(late), limit), flush=True)
        for seen, line in late[:5]: print('  ' + line[:700], flush=True)
        pids = set()
        for pattern in patterns:
            pids.update(int(p) for p in subprocess.run(['pgrep', '-f', pattern], capture_output=True, text=True).stdout.split())
        pids.discard(os.getpid())
        for sig in (signal.SIGTERM, signal.SIGKILL):
            for pid in pids:
                try: os.kill(pid, sig)
                except OSError: pass
            if sig == signal.SIGTERM: time.sleep(5)
        print('已停掉 ' + ' '.join(str(p) for p in sorted(pids)), flush=True)
        sys.exit(3)
    time.sleep(1)
