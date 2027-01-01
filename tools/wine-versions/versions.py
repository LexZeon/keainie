#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""照真 Windows 的答案（fver*.log）给 Wine 的系统库写文件版本。
真机第三格是 26100 的：主次版本照真机，后两格写 19041.5796（我们说自己是 19045，那一代文件都写 19041）。别的（运行库一类）Wine 已经写了的不动，没写的照真机写。
日志是 filever.c 的答案：段名是 `dll a c`、`exe a z` 这样（哪种后缀、从哪个字母到哪个字母），几段接在一起就行。
不加 --do 只数一数要改几份。改完要重新 config.status、重编这些库。
用法：versions.py <wine 源码> <真机日志> [--do]"""
import re, sys, os, glob
W, LOG = sys.argv[1:3]; DO = '--do' in sys.argv
real = {}
for line in open(LOG, encoding='utf-8', errors='replace'):
    f = line.split()
    if len(f) >= 3 and re.match(r'^\d+\.\d+\.\d+$', f[1]):
        real[f[0].lower()] = f[1]
stat = dict(改=0, 新=0, 不动=0, 默认=0); big = []
def module_of(d, mk):
    m = re.search(r'^(?:MODULE)\s*=\s*(\S+)', mk, re.M); return m.group(1).lower() if m else None
for mf in sorted(glob.glob(W + '/dlls/*/Makefile.in') + glob.glob(W + '/programs/*/Makefile.in')):
    d = os.path.dirname(mf); mk = open(mf, encoding='utf-8').read(); mod = module_of(d, mk)
    if not mod or mod not in real: continue
    a, b, c = real[mod].split('.'); new = f'{a},{b},19041,5796' if c == '26100' else None
    rcs = [p for p in glob.glob(d + '/*.rc') if 'wine_common_ver.rc' in open(p, encoding='utf-8', errors='replace').read()]
    own = [p for p in glob.glob(d + '/*.rc') if re.search(r'^\s*\S+\s+VERSIONINFO', open(p, encoding='utf-8', errors='replace').read(), re.M)]
    if own and not rcs: print('自己写的', mod, own); continue
    if rcs:
        if not new: stat['不动'] += 1; continue
        for p in rcs:
            s = open(p, encoding='utf-8', errors='surrogateescape').read(); o = s
            s = re.sub(r'^(#define WINE_FILEVERSION)[ \t]+[\d, ]+?[ \t]*$', rf'\1 {new}', s, flags=re.M)
            s = re.sub(r'^(#define WINE_PRODUCTVERSION)[ \t]+[\d, ]+?[ \t]*$', rf'\1 {new}', s, flags=re.M)
            dots = new.replace(',', '.')
            s = re.sub(r'^(#define WINE_(?:FILE|PRODUCT)VERSION_STR)[ \t]+".*"[ \t]*$', rf'\1 "{dots}"', s, flags=re.M)
            if 'define WINE_FILEVERSION ' not in s:
                if (a, b) == ('10', '0'): stat['默认'] += 1; continue
                s = s.replace('#include "wine/wine_common_ver.rc"', f'#define WINE_FILEVERSION {new}\n\n#include "wine/wine_common_ver.rc"', 1)
            if s != o:
                stat['改'] += 1
                if DO: open(p, 'w', encoding='utf-8', errors='surrogateescape').write(s)
        continue
    ver = new or f'{a},{b},{c},0'
    stem, _, ext = mod.rpartition('.')
    kind = 'VFT_APP' if ext == 'exe' else 'VFT_DRV' if ext in ('drv', 'sys') else None
    text = '/* written by tools/wine-versions from what Windows itself answers (tools/wine-versions/filever.c) */\n\n'
    text += f'#define WINE_FILENAME "{stem}"\n#define WINE_FILENAME_STR "{mod}"\n'
    if ext == 'exe': text += f'#define WINE_FILEDESCRIPTION_STR "Wine {stem}"\n'
    if kind: text += f'#define WINE_FILETYPE {kind}\n'
    if ver != '10,0,19041,5796': text += f'#define WINE_FILEVERSION {ver}\n'
    text += '\n#include "wine/wine_common_ver.rc"\n'
    name = 'version.rc'
    if os.path.exists(d + '/version.rc'): name = 'filever.rc'
    if re.search(r'^SOURCES\s*=\s*\\?', mk, re.M):
        body = mk.rstrip('\n')
        m = re.search(r'^SOURCES\s*=(.*(?:\\\n.*)*)', body, re.M)
        whole = m.group(0); items = re.findall(r'[^\s\\]+', m.group(1)) + [name]
        items = sorted(set(items), key=str.lower) if items[:-1] == sorted(items[:-1], key=str.lower) else items
        mk2 = body.replace(whole, 'SOURCES = \\\n\t' + ' \\\n\t'.join(items)) + '\n'
    else: mk2 = mk.rstrip('\n') + '\n\nSOURCES = \\\n\t' + name + '\n'
    stat['新'] += 1
    if DO: open(d + '/' + name, 'w').write(text); open(mf, 'w').write(mk2)
print(stat)
p = W + '/include/wine/wine_common_ver.rc'; s = open(p).read(); o = '#define WINE_FILEVERSION 10,0,0,0'
print('默认', s.count(o))
if DO: open(p, 'w').write(s.replace(o, '#define WINE_FILEVERSION 10,0,19041,5796'))
