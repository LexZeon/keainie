# SPDX-License-Identifier: LGPL-2.1-or-later
"""0092：给 CrossOver 26.3.0 生成的两套 GL 入口加首次使用检查。"""
from pathlib import Path
import re
import sys

path = Path(sys.argv[1])
source = path.read_text()
if "keainie_begin_gl" in source:
    sys.exit(0)


def guard(match):
    # WGL 入口不动。普通直调本来就检查空槽，只改空槽分支。
    # 一些封装先读当前 FBO 或处理 32 位指针，必须赶在它们以前。
    block = match[0]
    narrow = bool(match[2])
    name = match[1]
    teb = "teb" if narrow else "params->teb"
    marker = "    TEB *teb = get_teb64( params->teb );\n" if narrow else "*params = args;\n"
    before, sep, tail = block.partition(marker)
    if not sep and 'FIXME( "params %p stub!' in block:
        return block
    if not sep:
        sys.exit("不认识的入口：" + block[:100])
    direct = re.match(r"    const struct opengl_funcs \*funcs = .*?;\n    if \(!funcs->(p_gl\w+)\) return STATUS_NOT_IMPLEMENTED;", tail)
    if direct:
        slot = direct[1]
        tail = tail.replace(f"if (!funcs->{slot}) return STATUS_NOT_IMPLEMENTED;",
                            f"if (!funcs->{slot}) return keainie_retry( {teb}, args, {name} );", 1)
    else:
        tail = (f"    if ({teb}->glTable == &keainie_probe) return keainie_retry( {teb}, args, {name} );\n"
                + tail)
    return before + sep + tail


source, count = re.subn(r"^static NTSTATUS ((wow64_)?(?:gl|ext)_gl\w+)\( void \*args \)\n\{.*?^\}", guard, source, flags=re.M | re.S)
if count != 6130:
    sys.exit(f"GL 入口数变了：{count}")
source = source.replace('#include "unix_private.h"', '''#include "unix_private.h"

extern struct opengl_funcs keainie_probe;
extern BOOL keainie_begin_gl( TEB *teb );

/* WGL 只探测时没有 GL 槽。首次补全后从头取表，包括封装要读的默认帧缓冲。
 * 遇到真表的空槽直接按原样答不支持。冷分支另放，平时不用保存调用参数。 */
static __attribute__((cold, noinline)) NTSTATUS keainie_retry( TEB *teb, void *args, unixlib_entry_t call )
{
    if (teb->glTable != &keainie_probe || !keainie_begin_gl( teb )) return STATUS_NOT_IMPLEMENTED;
    return call( args );
}''')
path.write_text(source)
