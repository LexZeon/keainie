# SPDX-License-Identifier: LGPL-2.1-or-later
# dcomp.c 中离开显卡仍然能核对的场景。每个阶段只生成一份绘制结果。
from pathlib import Path
from sys import argv

def split(text):
    return {s.splitlines()[0]: s.splitlines()[1:] for s in text.split('== ')[1:]}

answers = split(Path('tools/nt-answers/dcomp/windows-2025.tsv').read_text())
samples = split(Path(argv[1]).read_text())
expected = dict(surface=3, virtual=3, tree=6, swap=1, transform=4, animation=2)
for name, rows in split(Path('tools/nt-answers/wincomp/windows-2025.tsv').read_text()).items():
    answers['wincomp.'+name] = rows
expected.update({'wincomp.tree': 1, 'wincomp.clip': 2, 'wincomp.surface': 2})
if samples.keys() != expected.keys():
    raise ValueError('测试场景不全')
failed = False
for case, rows in samples.items():
    if len(rows) != 7 * expected[case]:
        raise ValueError(case)
    for path in ['screen', 'print']:
        count = total = 0
        names = set()
        for start in range(0, len(rows), 7):
            frame = rows[start]
            if frame in names:
                raise ValueError(frame)
            names.add(frame)
            at = answers[case].index(f'{frame} {path} ok=1')
            for i in range(1, 7):
                y, *want = answers[case][at+i].split()
                row, *got = rows[start+i].split()
                if y != row or len(want) != len(got) or len(got) != 11:
                    raise ValueError(row)
                for x, a, b in zip([1,9,15,17,24,35,48,60,70,79,92],want,got):
                    total += 1
                    count += a == b
                    if a != b:
                        print(case, frame, path, x, y, a, b)
        print(case, path, f'{count}/{total}')
        failed |= count != total
raise SystemExit(failed)
