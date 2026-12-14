# SPDX-License-Identifier: MIT
# 底座答的窗口题：和真 Windows 两版里任一版一样算对。打「对了 / 答了」
FNR == 1 { f++ }
{ k = $1; v = substr($0, length($1) + 2) }
f == 1 { a[k] = v; next }
{ if (k in r) r[k] = r[k] SUBSEP v; else r[k] = v }
END {
  for (k in a) if (k in r) { n++; split(r[k], vs, SUBSEP); for (i in vs) if (vs[i] == a[k]) { ok++; break } }
  printf "%d / %d\n", ok, n
}
