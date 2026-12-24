# SPDX-License-Identifier: MIT
# 底座答的窗口题、控制台题：和真 Windows 两版里任一版一样算对。打「对了 / 一共」。
# 一共是标准答案里所有的题：没答的算没对、另外说有几道，半路没了分数不会反而好看
{ k = $1; v = substr($0, length($1) + 2) }
FILENAME == ARGV[1] { a[k] = v; next }
{ if (k in r) r[k] = r[k] SUBSEP v; else r[k] = v }
END {
  for (k in r) {
    n++
    if (!(k in a)) { none++; continue }
    split(r[k], vs, SUBSEP)
    for (i in vs) if (vs[i] == a[k]) { ok++; break }
  }
  printf "%d / %d%s\n", ok, n, none ? "（没答 " none " 道）" : ""
}
