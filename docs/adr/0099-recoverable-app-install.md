# 0099：装 Keainie.app 先复制到临时位置、核对后再换，失败时原来那份留着（B90）

- 状态：已采纳（自主决定）
- 日期：2026-12-11
- 关联：顾问 issue #2 第二个 P1、ADR 0098、ADR 0076 第 7 条（正在运行时不强行退出）

## 背景
`build-app.sh --install` 原来先 `rm -rf` 旧的 Keainie.app 再 `cp -R` 新的：复制到一半磁盘满了或者被打断，
新的不完整、旧的已经没了，下次双击 exe 打不开。install.sh 还自己猜装在哪（/Applications 的 helper 能执行就用它），
~/Applications 装了新版、/Applications 有删不掉的旧副本时，后面装运行时会用旧版的命令行。

## 决定
1. 新脚本 `scripts/install-app.sh <构建好的 App> <装到哪> [另一处的旧副本]`，没有默认位置（自测只给临时目录，
   不会像 ADR 0076 那次一样误装进「应用程序」）：
   - 复制到同一个文件夹里的临时位置（`.Keainie.app.XXXXXX`，同一个卷，换的时候只是改名）；
   - 核对：`diff -rq` 和构建好的一模一样、`Helpers/keainie --version` 跑得起来；
   - 旧的改名挪进临时位置、新的改名换上，换不上就把旧的放回；成功后登记「打开方式」、删旧的；
   - 任何一步失败都以错误退出，原来那份原样留着，临时位置删掉。
   - 正在运行的 Keainie 照旧不强行退出（旧的只是改名再删，正在跑的照常跑到退出）。
2. build-app.sh 照旧决定装 /Applications 还是 ~/Applications，交给 install-app.sh 装；给了 `KEAINIE_INSTALLED_TO`
   时把实际装到的位置写进那个文件。install.sh 用它，不再自己猜。
3. 自测 `scripts/test-install-app.sh`（CI 里跑）：第一次装、正常更新、复制到一半失败、新包命令行跑不起来、
   装的位置是别人的同名 App、另一处旧副本删不掉，6 种情况 18 项。登记「打开方式」换成假命令（`KEAINIE_LSREGISTER`）。

## 实测
- 用同一个自测跑 build-app.sh 原来那段「先删再复制」：4 项失败（复制失败后装上的是残缺的新版；命令行跑不起来的新版照样换上）。
  新脚本 18 项全过，shellcheck、actionlint 通过。
- 用 target 里以前构建的真 Keainie.app 装到临时目录：签名有效（`codesign --verify`）、`--version` 正常、没有留临时目录。
- 第一次写自测时登记「打开方式」用的是真命令，把一个临时目录里的假 App 登记进了本机的 LaunchServices，已用 `lsregister -u` 注销
  （`lsregister -dump` 里不再有），之后改成假命令。
- 还没用新脚本重装用户本机的 Keainie.app：用户在玩游戏（Steam 用着 /Applications/Keainie.app），等空闲再装。
