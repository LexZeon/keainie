#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""一个进程在一段时间里执行了多少条指令、多少个周期、用了多少能量（ADR 0298）。

用法（python3 -I 跑）：rusage.py <进程号> <从第几秒> <到第几秒>
  从现在算起，到第「从」秒取一次、到第「到」秒再取一次，打两次之差：一行 `键=值`（TSV）。

用的是 macOS 公开的 `proc_pid_rusage`（`<libproc.h>`），结构 `rusage_info_v6`（SDK 的 `<sys/resource.h>`）：
ri_instructions、ri_cycles 是这个进程所有线程累计的（含内核里的），ri_pinstructions、ri_pcycles 是其中在性能核上的；
ri_energy_nj、ri_penergy_nj 是估的能量（纳焦）；ri_user_time、ri_system_time 是 mach 时间单位。
指令数不管落在哪种核上都一样多：能效核、性能核每个周期干的活不同，周期数和 CPU 时间都跟着核的类型变（ADR 0297 量到 ±16%）。
Rosetta 跑的程序，数的是翻译以后的 ARM 指令（翻译本身也算在里面）。
"""
import ctypes
import sys
import time

FIELDS = [
    "uuid0", "uuid1", "user_time", "system_time", "pkg_idle_wkups", "interrupt_wkups", "pageins", "wired_size",
    "resident_size", "phys_footprint", "proc_start_abstime", "proc_exit_abstime", "child_user_time",
    "child_system_time", "child_pkg_idle_wkups", "child_interrupt_wkups", "child_pageins", "child_elapsed_abstime",
    "diskio_bytesread", "diskio_byteswritten", "cpu_time_qos_default", "cpu_time_qos_maintenance",
    "cpu_time_qos_background", "cpu_time_qos_utility", "cpu_time_qos_legacy", "cpu_time_qos_user_initiated",
    "cpu_time_qos_user_interactive", "billed_system_time", "serviced_system_time", "logical_writes",
    "lifetime_max_phys_footprint", "instructions", "cycles", "billed_energy", "serviced_energy",
    "interval_max_phys_footprint", "runnable_time", "flags", "user_ptime", "system_ptime", "pinstructions", "pcycles",
    "energy_nj", "penergy_nj", "secure_time_in_system", "secure_ptime_in_system", "neural_footprint",
    "lifetime_max_neural_footprint", "interval_max_neural_footprint", "conclave_footprint", "page_wait_time_mach",
    "page_cache_hits",
]
RUSAGE_INFO_V6 = 6


class Info(ctypes.Structure):
    # ri_uuid 是 16 个字节，拆成两个 uint64 占位；后面全是 uint64，末尾 ri_reserved[6]
    _fields_ = [(name, ctypes.c_uint64) for name in FIELDS] + [("reserved", ctypes.c_uint64 * 6)]


class Timebase(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


libproc = ctypes.CDLL("/usr/lib/libproc.dylib")
libc = ctypes.CDLL("/usr/lib/libSystem.B.dylib")


def snapshot(pid):
    info = Info()
    if libproc.proc_pid_rusage(ctypes.c_int(pid), ctypes.c_int(RUSAGE_INFO_V6), ctypes.byref(info)) != 0:
        return None
    return {name: getattr(info, name) for name in FIELDS}


def main():
    pid, t0, t1 = int(sys.argv[1]), float(sys.argv[2]), float(sys.argv[3])
    tb = Timebase()
    libc.mach_timebase_info(ctypes.byref(tb))
    start = time.monotonic()
    time.sleep(max(0.0, t0 - (time.monotonic() - start)))
    a, at = snapshot(pid), time.monotonic()
    time.sleep(max(0.0, t1 - (time.monotonic() - start)))
    b, bt = snapshot(pid), time.monotonic()
    if not a or not b:
        sys.exit(f"进程 {pid} 问不到（退出了？）")
    d = {k: b[k] - a[k] for k in ("instructions", "cycles", "pinstructions", "pcycles", "energy_nj", "penergy_nj", "user_time", "system_time")}
    cpu_ns = (d["user_time"] + d["system_time"]) * tb.numer / tb.denom
    print("\t".join([
        f"seconds={bt - at:.3f}", f"instructions={d['instructions']}", f"cycles={d['cycles']}",
        f"p_instructions_pct={d['pinstructions'] / d['instructions'] * 100 if d['instructions'] else 0:.1f}",
        f"energy_mj={d['energy_nj'] / 1e6:.1f}", f"cpu_ms={cpu_ns / 1e6:.1f}",
    ]))


if __name__ == "__main__":
    main()
