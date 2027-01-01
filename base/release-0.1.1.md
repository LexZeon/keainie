## 简体中文

这是 Keainie 可选的试验运行时，适用于装有 Rosetta 2 的 Apple 芯片 Mac，需 macOS 15 或更新版本。默认运行时和已有环境的选择不变。

- 第一次打开新环境时，可直接用包里预先登记好的系统组件，再补上这台 Mac 的信息。
- 双击命令行程序时有了控制台窗口。终端程序也能通过伪控制台收发文字、调整窗口大小。
- 改进了子窗口里显示的 DirectX 画面、程序间拖放、托盘图标和部分安装程序的重启步骤。这里的重启只在 Windows 环境里进行。
- 窗口按屏幕的真像素画，两倍屏上不再发糊。剪贴板和 Mac 双向共用，Command 键当 Ctrl 用。
- 打印可以存成能搜索的 PDF，或交给 Mac 的打印机。打开、另存用 Mac 的面板，删除的文件进 Mac 的废纸篓。
- 按钮、复选框、标签页等控件照 Windows 的浅色主题显示。程序缺运行库时会说明缺哪一个、去哪里装。
- 安装中途断掉或磁盘写满后，下一次安装会先退回原样，保留你后来改过的文件。
- 开发工具里能给 64 位的 Windows 程序下断点、单步走、看变量。
- 已知问题：处理器全占满时，用 Direct3D 11 的程序偶尔（约一千次一次）退不掉，要从 Keainie 里停止它。0.1.0 也有，下一版已经修好。
- 试做了部分 WebView2 接口，网页交给 Mac 的 WebKit 显示。只接动态加载的 WebView2Loader，退出后网站数据可能丢失。依赖完整 Edge 功能的程序仍可能打不开。

包里的 powershell.exe 只转交命令，使用它需要另装 PowerShell 7。Mono 和 Gecko 仍按需下载。要新版 OpenGL 的软件用包里的 Mesa，macOS 26 起有效，更早的系统照旧用苹果的 OpenGL。游戏兼容性因程序而异，不支持需要内核反作弊驱动的游戏。

请用已列出 0.1.1 的 Keainie 版本安装。先在新环境试用。要换已有环境，请先退出其中的程序，备份环境和存档，保留 0.1.0。换回旧运行时不会撤销软件对文件和设置的修改。

本页的 `sizes.tsv` 列出与 0.1.0 相比每个文件解压后的字节数和用途。`SHA256SUMS` 列出下载文件的摘要。对应源码见本页附件，构建脚本和补丁见本版本的仓库标签，许可与鸣谢见包内 `share/doc/keainie-base/`。

## English

This is an optional experimental runtime for Keainie on Apple silicon Macs running macOS 15 or later with Rosetta 2. Your default runtime and existing environments keep their current selections.

- New environments can start with system components registered in advance. Keainie fills in details specific to your Mac on first use.
- Command-line programs get a console window when opened by double-clicking. Terminal apps can use a pseudoconsole for text input, output and resizing.
- This version improves DirectX drawing in child windows, drag and drop between programs, tray icons and restart steps in some installers. These restarts take place inside the Windows environment.
- Windows now draw at your display’s full resolution instead of looking blurry on Retina screens. The clipboard is shared with your Mac in both directions, and Command works as Ctrl.
- Print to a searchable PDF or to a printer set up on your Mac. Open and Save use Mac panels, and deleted files go to the Mac Trash.
- Buttons, check boxes, tabs and other controls follow the Windows light theme. When an app needs a missing runtime library, a message names it and says where to get it.
- If an installation is cut short or the disk fills up, the next installation first restores the previous state and keeps files you changed since.
- Development tools can set breakpoints in 64-bit Windows programs, step through them and inspect variables.
- Known issue: under full CPU load, a program that uses Direct3D 11 may occasionally (about once in a thousand times) fail to exit, and you have to stop it from Keainie. This also affects 0.1.0 and is fixed in the next version.
- Some WebView2 calls now use WebKit on your Mac. This experiment only works with a dynamically loaded WebView2Loader. Website data may be lost on exit. Apps that need the full Edge feature set may still fail to open.

The bundled powershell.exe forwards commands to a separate PowerShell 7 installation. Mono and Gecko are still downloaded on demand. Programs that need a newer OpenGL use the bundled Mesa on macOS 26 and later. Earlier systems keep using Apple's OpenGL. Game compatibility varies. Games requiring kernel anti-cheat drivers are unsupported.

Install with a version of Keainie that lists 0.1.1. Try a fresh environment first. Before switching an existing environment, quit its programs, back up the environment and your saves, and keep 0.1.0 installed. Switching back cannot undo changes an app made to your files or settings.

See `sizes.tsv` for each file’s purpose and unpacked size compared with 0.1.0, and `SHA256SUMS` for download checksums. Corresponding sources are attached to this release. The repository tag contains the build scripts and patches. See `share/doc/keainie-base/` in the package for licenses and credits.
