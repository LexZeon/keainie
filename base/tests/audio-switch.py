# SPDX-License-Identifier: LGPL-2.1-or-later
"""ADR 0346。取打过补丁的 Wine 流代码，替换硬件边界。测试程序不链接音频框架。"""
from pathlib import Path
import sys

source = (Path(sys.argv[1]) / 'dlls/winecoreaudio.drv/coreaudio.c').read_text()
test = Path(__file__).with_suffix('.c').read_text()
before, after = test.split('/* 驱动 */')
source = source[:source.index('const unixlib_entry_t __wine_unix_call_wow64_funcs')]
source = source[:source.index('const unixlib_entry_t __wine_unix_call_funcs')] + source[source.index('typedef UINT PTR32;'):]
# 测试不用设备名转换、格式协商和实际设备，连初始流也只用替身。
for start, end in [('static AudioComponentInstance get_audiounit', 'static void dump_adesc'),
                   ('static HRESULT ca_setup_audiounit', 'static AudioDeviceID dev_id_from_device'),
                   ('static AudioDeviceID dev_id_from_device', '\n}')]:
    a = source.index(start)
    b = source.index(end, a)
    source = source[:a] + source[b + (2 if end == '\n}' else 0):]
source = source.replace("WINE_DEFAULT_DEBUG_CHANNEL(coreaudio);", before)
Path(sys.argv[2]).write_text(source + after)

# 同一个测试进程内接上 mmdevapi 的刷新、登记和派发路径。替身提供注册表、锁和设备。
if 'unix_route_streams(' in source:
    pe = (Path(sys.argv[1]) / 'dlls/mmdevapi/devenum.c').read_text()

    def part(a, b):
        i = pe.index(a)
        return pe[i:pe.index(b, i)]

    functions = (part('struct NotificationClientWrapper {', 'static CRITICAL_SECTION g_notif_lock;')
                 + part('enum notice {', 'static MMDevice *effective(')
                 + part('static BOOL refresh(', 'static DWORD WINAPI hardware_thread')
                 + part('static HRESULT WINAPI MMDevEnum_Register', 'static const IMMDeviceEnumeratorVtbl MMDevEnumVtbl ='))
    with Path(sys.argv[2]).open('a') as output:
        output.write(Path(__file__).with_name('audio-notify.c').read_text().replace('/* 派发 */', functions))
