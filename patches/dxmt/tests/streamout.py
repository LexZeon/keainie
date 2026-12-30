# SPDX-License-Identifier: LGPL-2.1-or-later
"""给传入的已打补丁的 DXMT 源码做 CPU 重放，所有中间文件留在当前构建目录。"""
from pathlib import Path
import sys
import subprocess
import tempfile

here = Path(__file__).resolve().parent
source = Path(sys.argv[1]).resolve() / 'src/d3d11'
context = (source / 'd3d11_context_impl.cpp').read_text()
device = (source / 'd3d11_device.cpp').read_text()
query = (source / 'd3d11_query.hpp').read_text()


def section(text, begin, end):
    start = text.index(begin)
    return text[start:text.index(end, start) + len(end)]


# 直接编被测函数，替身只提供设备、资源和命令提交入口。找不到时让测试失败。
with tempfile.TemporaryDirectory(prefix='streamout-', dir=Path.cwd()) as directory:
    work = Path(directory)
    (work / 'query.inc').write_text(section(query, 'class SOQuery final', '\n};'))
    (work / 'context.inc').write_text('\n'.join([
        'HRESULT ' + section(device, 'CreatePredicate(', '\n  }'),
        'void ' + section(context, 'DrawAuto() override', '\n  }'),
        'bool ' + section(context, 'ValidateMultiSOTargets(UINT', '\n  }'),
        'void ' + section(context, 'SOSetTargets(UINT', '\n  }'),
    ]).replace(' override', ''))
    (work / 'raster.inc').write_text(section(context, 'Desc.RasterizationEnabled =', ';'))
    (work / 'streamout.mk').write_text('all:\n\tclang++ -std=c++20 -Wall -Werror -fsanitize=address,undefined '
        '-I. -I"$(src)" "$(test)" -o replay\n')
    subprocess.run(['nice', 'make', '-j', '4', '-f', 'streamout.mk', 'src=' + str(source),
                    'test=' + str(here / 'streamout.cpp')], cwd=work, check=True)
    run = subprocess.run(['./replay'], cwd=work, text=True, stdout=subprocess.PIPE)
actual = run.stdout.splitlines()
answers = (here.parents[2] / 'tools/nt-answers/streamout/windows-2025.txt').read_text().splitlines()
if len(answers) != 91 or len(actual) != 89:
    sys.exit(f'行数不对，答案 {len(answers)}，实收 {len(actual)}')
wrong = []
for n, answer in enumerate(answers, 1):
    if n in (89, 91):
        continue  # 只验开关，不伪造像素。
    got = actual[n-1-(n > 89)]
    if got != answer:
        wrong.append(n)
        if len(wrong) <= 2:
            print(f'第 {n} 行实收「{got}」，预期「{answer}」')
print(f'CPU 重放 {89-len(wrong)}/89，差异行 {wrong}，89、91 的像素未测')
sys.exit(int(bool(wrong or run.returncode)))
