#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""按 Cargo 这次给的路径链接，避免旧构建的同名库混进来。"""
import json
import os
from pathlib import Path
import sys

out = Path(sys.argv[1])
extern = {}
for line in sys.stdin:
    msg = json.loads(line)
    if msg['reason'] == 'compiler-artifact':
        for path in msg['filenames']:
            if path.endswith('.rlib'):
                extern[msg['target']['name']] = Path(path)
args = ['rustc', '--target', 'x86_64-apple-darwin', '--edition', '2021', '-O',
        'base/files-bench.rs', '-o', out / 'nt', '-C', f'link-arg={out}/files.o']
for name in ['base_host', 'base_nt', 'libc']:
    args.extend(['--extern', f'{name}={extern[name]}'])
for directory in sorted({lib.parent for lib in extern.values()}):
    args.append(f'-Ldependency={directory}')
os.execvp(args[0], args)
