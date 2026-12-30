# SPDX-License-Identifier: LGPL-2.1-or-later
# ADR 0350。直接取补丁里的整理和写回函数，替身只模拟单字节 ASCII 的 A 版。
from pathlib import Path
import sys

source = Path(sys.argv[1], "dlls/comdlg32/panel_ofn.h").read_text()
print(source[source.index("static UINT kp_pack"):source.index("static BOOL kp_ofn")])

bridge = Path(sys.argv[1], "include/wine/keainie_panel.h").read_text()
item = Path(sys.argv[1], "dlls/comdlg32/itemdlg.c").read_text()
print(bridge[bridge.index("static DWORD kp_show"):bridge.index("#endif")])
print(item[item.index("static HRESULT panel_results"):item.index("static BOOL panel_show")])
start = item.index("static HRESULT WINAPI IFileDialog2_fnClose(")
print(item[start:item.index("static HRESULT WINAPI IFileDialog2_fnSetClientGuid(", start)])
