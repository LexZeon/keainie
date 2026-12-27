# SPDX-License-Identifier: LGPL-2.1-or-later
# 直接取补丁打完后的函数，找不到边界就报错，免得测到另外一份代码。
from pathlib import Path
from sys import argv

s = (Path(argv[1]) / 'dlls/coremessaging/queue.c').read_text()

def part(a,b):
    start=s.index(a)
    return s[start:s.index(b,start)]

Path(argv[2]).write_text(
    part('struct task\n','struct subscription\n')+
    part('enum phase {','struct args\n')+
    part('static BOOL wake(', '/* Learn：GetDeferral')+
    part('static ULONGLONG deadline','\n#define PROPERTY')+
    part('static HRESULT restart','static const IDispatcherQueueTimerVtbl')+
    part('static HRESULT WINAPI enqueue_priority','static HRESULT WINAPI enqueue(')+
    part('static struct list *pending','static DWORD slot')+
    part('static void dispatch(', 'static LRESULT CALLBACK window_proc'))
