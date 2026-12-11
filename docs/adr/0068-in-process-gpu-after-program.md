# 0068 补丁 0003：--in-process-gpu 插在程序名后面，不加在命令行末尾

- 日期：2026-12-11
- 状态：已采纳（自主决定；B53，顾问 3c）。随下一个 Keainie Wine（k6）发布，见 BACKLOG B72

## 背景
补丁 0003（ADR 0035）给 `HKCU\Software\Keainie\InProcessGpu` 里列出的 Chromium 程序的浏览器进程加 `--in-process-gpu`，
原来加在命令行末尾。Chromium 把 ` -- ` 后面的都当成普通参数，命令行里有 ` -- ` 时开关就不起作用，窗口又会是黑的。

## 测量（先写探针，再改）
新探针 `tools/cmdline-probe`（MIT）：把自己登记进 InProcessGpu，用几种命令行启动自己，子进程把收到的命令行写进文件，父进程逐条比对。
- 现在的 k5：带 ` -- ` 的两条（带引号和不带引号的路径）都是 `… child -- x --in-process-gpu`，失败；有 `--type=`、已经有开关的两条不加，通过。
- 改过的 kernelbase（本机构建目录只重编 kernelbase，约 2 秒，用 `WINEDLLPATH_PREPEND` 先加载它）：64 位、32 位 5 条全部通过，
  都是 `<程序> --in-process-gpu child -- x`。

## 决定
1. 开关插在程序名（argv[0]）后面：跳过开头的空白；以引号开头的到下一个引号为止，否则到空格或制表符为止。和 Windows 切分 argv[0] 的规则一样。
2. 其他不变：有 `--type=`（Chromium 的子进程）或已经有 `--in-process-gpu` 时不加；只对列表里的程序加。
3. 补丁按「原始源码 → 新文件」重新生成，确认能从 CrossOver 26.3.0 的原始 `process.c` 打出同样的文件。
4. Wine 的发布要手动推 `wine-cx*` 标签，这次不单独发：记成 B72（发布 k6），和下一批 Wine 改动一起发。在那之前 k5 里还是旧行为。

## 探针的两个注意点
- 输出只用 ASCII：Wine 控制台的代码页会吃掉中文，第一次跑时「收到」「应为」两行没打出来。
- 不带引号的程序路径后面直接跟制表符时，Wine 的 `CreateProcess` 只按空格切程序名，启动不了，和这个补丁无关；探针改测带引号的写法。
