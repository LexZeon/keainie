# 0075 新环境不再把整个 Mac 磁盘映射成 Z:

- 日期：2026-12-11
- 状态：已采纳（自主决定；BACKLOG B61，顾问 1）。部分取代 ADR 0040 里「`z:` 保留」那一条

## 背景
Wine 建环境时默认建 `z:` → `/`：环境里的每个程序都能在盘符里直接看到、翻遍、写坏整个 Mac 的文件
（文件对话框、扫全部盘符找存档或音乐的游戏、卸载程序按盘符删东西）。ADR 0040 已经把「文稿」「下载」这类
文件夹留在环境里，`z:` 当时保留，因为 `keainie run`、`keainie open` 运行 Mac 上的程序（下载文件夹里的安装包、
光盘、解压出来的程序）要靠它换算 Windows 路径。

## 决定
1. 新环境初始化完删掉 `z:` → `/`（只删指向 `/` 的；用户自己改过的不动）。旧环境不动：里面装的程序、
   Steam 库、快捷方式可能用着 `Z:\…` 路径。
2. 环境外的程序要用时，只把它所在的文件夹映射成一个盘符（`winpath::map_folder`）：从 `Y:` 往前找空的
   （到 `G:` 为止，`D:`～`F:` 留给 Wine 自己挂的外接卷和光盘）；已经有盘符包含这个文件夹（`C:`、外接卷、
   旧环境的 `Z:`）就不加。映射一直留着，下次运行同一个文件夹里的程序用同一个盘符。
   - 启动时（`Runtime::launch`）先映射工作目录，再映射程序所在的文件夹（光盘：根目录先映射，程序多半在它下面）。
   - `keainie open` 交给 msiexec、wscript、hh 的文件，先映射文件所在的文件夹。
   - 导入 .reg 时核对过的副本放进环境的 `C:\windows\temp`，不为缓存文件夹映射盘符。
   - 没有路径的程序（`keainie run 环境 cmd`）继承来的当前文件夹环境里看不到时，从 C 盘启动，不为它映射。
   - 盘符用完（`G:`～`Y:` 都占了）时报错，说明怎么腾出来。
3. 新环境的 `z:` 改成指向当前运行时的 `share/wine`（`winpath::set_data_drive`，每次运行 Wine 前确认，
   换了运行时跟着改）。原因：Wine 找 Gecko（`mshtml/nsembed.c` 的 `find_wine_gecko_unix`）和 Mono
   （`mscoree/metahost.c` 的 `get_mono_path_unix`、`get_mono_path_datadir`）时，要求它们的文件夹换算出来带盘符
   （`GetFinalPathNameByHandleW` 结果的第 6 个字符是 `:`，`WINEDATADIR` 不能是 `\??\unix…`）。只删 `z:` 的话，
   网页控件会弹「下载 Gecko」的窗口卡住，.NET 程序找不到 Mono。`share/wine` 里只有 Wine 自己的数据
   （Gecko、Mono、字体、nls），给程序看到没有问题。
4. `winpath::to_windows` 在环境建好以后不再假装有 `Z:`：没有盘符包含的路径返回 None，调用方先映射。

## 补充（顾问审查 e630e2d）：运行时的 share/wine 设成只读
5. `Z:` 指向的 `share/wine` 是所有用这份运行时的环境共用的：一个环境里的程序经 `Z:\` 改了 Gecko、Mono 的 DLL，
   别的环境加载的就是改过的。所以每次让 `Z:` 指向它之前（`data_drive`），如果它还能写，就把它连同里面的东西去掉写权限
   （`lock_data`：先改里面的，最后改它自己，中途失败下次重来；符号链接不动）。旧环境用到的运行时也一样处理。
6. 只锁 `share/wine`，不锁整个运行时：macOS 上只读的文件夹不能移到别的文件夹（`rename` 报 Permission denied），
   整个锁上的话用访达把运行时移到废纸篓会失败。程序在新环境里看不到 `lib/wine`。删运行时用 `rm -rf` 前要先 `chmod -R u+w`。
7. 实测 Wine 不往运行时里写：所有装好的运行时（k1～k5、Gcenx 构建），比安装时写的 `keainie-runtime.json` 新的文件一个都没有，
   其中 k4 给用户的 Steam 环境用了一整天。k5 锁上以后新环境冒烟测试 required 9 项全过（mshtml 从只读的文件夹加载 Gecko）。
8. `doctor` 加 `runtime-data-readonly`：列出 `share/wine` 还能写的运行时（一般是还没在任何环境里用过的）。
9. 这也挡不住有意的程序：同一个用户可以把权限改回来，或者走 `\\?\unix`。挡的是把 `Z:` 当普通盘乱写的安装程序和工具。

## 补充（顾问审查 938a38e）：锁过的运行时怎么删、怎么补
10. `keainie runtime remove <id> [--force]`：还有环境在用就不删；默认运行时要加 `--force`；先把整个运行时加回写权限
    （`unlock_data`），再移到废纸篓（`/usr/bin/trash`，能放回原处）。不解锁的话，清倒废纸篓或 `rm -rf` 时
    只读文件夹里的文件删不掉，访达可能报没权限或者要管理员密码，用户会以为 Keainie 坏了。
11. 往 share/wine 写的代码（安装时的 `copy_addons`）先解锁、写完锁回去；从锁上的依赖运行时复制也要行。
    测试 `addons_copy_into_and_from_locked_folders` 覆盖两边都锁着的情况。
12. 实测：建一个 share/wine 锁着的测试运行时，`runtime remove` 以后废纸篓里那份 7 个条目都可写，`rm -rf` 删得干净。
13. 教训：第一次手动试 `runtime remove` 时，以为有环境在用 k5（默认运行时）会被拒绝，结果用户的环境都不用 k5，
    它真被移到了废纸篓；当即从废纸篓放回、重新锁上 share/wine，`runtime list` 正常。所以加了第 10 条的默认运行时保护。
    跟进核实（顾问审查 52941c8）：
    - 「有环境在用不删」那条检查当时没算错：环境配置里 `runtime` 是必填的，没有隐含的默认值；四个环境实际用的是
      k2、k2、Gcenx 构建、k4，确实没有用 k5 的。但查出一个真漏洞：配置读不了的环境（比如缺 `runtime`）在 `env::list`
      里只算「问题」，删除时被当成不存在。现在有读不了的配置就不删（加 `--force` 才删），测试按顾问说的写：
      配置里不写 runtime 的环境在时，删默认运行时和别的运行时都被拒绝。
    - k5 不在原处的约一分钟里，跑着的 Wine 进程全是 k4 的（用户的 Steam 环境），没有程序用着 k5；Steam 的下载不受影响。
    - 完整性：重新下载钉死的 k5 发布包（sha256 对上），解压出来的 1763 个文件（529 MiB）在移回来的 k5 里都在、
      sha256 逐个一致；多出来的只有安装时从 Gcenx 构建复制的 94 个依赖库和 share/wine 下的 Gecko（60）、Mono（2921）。
      用它新建环境跑冒烟 required，9 项全过。

## 不是沙盒
Wine 的 `\\?\unix\…` 路径（NT 路径 `\??\unix\…`）不经过盘符，Windows 程序照样能用它读写 Mac 上的任何文件。
这一条只是让程序不会「顺手」看到整个磁盘，挡不住有意这么做的程序。README 里「Wine 不是安全沙盒」的说明不变。

## 验证
- 单元测试 `new_envs_map_only_the_folders_they_need`：只删指向 `/` 的 `z:`；没有盘符包含的路径换算不出来；
  `y:` 被占时用 `X:`，同一个文件夹和它下面的不再加盘符，C 盘里的不加，不存在的文件夹报错，旧环境和没建好的环境不加；
  `z:` 指向运行时数据文件夹、换运行时跟着改、`/` 和用户自己设的不动；盘符用完报错。
- 第一次实测只删 `z:`：mshtml-probe 两个都卡住，进程里是 `control.exe appwiz.cpl install_gecko`（下载 Gecko 的窗口）。
  查 Wine 源码找到上面第 3 条的原因，改成 `z:` 指向 `share/wine` 后 `WINEDATADIR` 是 `\??\Z:\`。
- 全新环境（k5）跑冒烟测试的 env、required 阶段：建环境 9 秒（以前 8～9 秒），9 个探针全过（含 mshtml 两个）；
  `dosdevices` 里只有 `c:`、Wine 挂的外接卷、5 个探针各自的文件夹（`U:`～`Y:`）和 `z:` → `share/wine`。
- `keainie open` 光盘映像：Wine 自己把挂上的光盘映射成 `D:`，不用另加盘符，光盘上的程序 RESULT ok；
  `.vbs`（wscript）：脚本所在的文件夹映射成 `Y:`，脚本在 C 盘写出了文件；`.reg`：导入成功，`reg query` 查得到，
  副本在 `C:\windows\temp` 用完删掉，没有为它映射盘符。
- 手动把 `z:` 指到 k4 的数据文件夹，再运行一次程序，改回了环境用的 k5。旧环境 kw、steam 的 `z:` 还是 `/`。

## 后果
- 环境外的程序换了文件夹会多一个盘符；`G:`～`Y:` 一共 19 个，一般够用（下载文件夹里的安装包都用同一个）。
- Windows 程序的文件对话框里看不到 Mac 的其他文件夹。要把 Mac 上的文件交给 Windows 程序，现在得放到程序旁边
  或者环境的 C 盘里；固定的共享文件夹另做（BACKLOG B61b）。
