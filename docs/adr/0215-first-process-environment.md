# ADR 0215：第一个进程的起始环境由底座照真 Windows 的默认环境造，用户名、电脑名用固定的

- 状态：已采用
- 日期：2026-12-13
- 靠的是：第一性 2（标准是真 Windows 的回答）；第四十四批（29 道）和它的补题的真 Windows 答案；ADR 0133（不把 Mac 的环境变量交给程序）

## 背景
ADR 0133 当时说：给 Windows 程序的环境变量（PATH、SystemRoot、TEMP……）等做到会用它们的程序时再定。
现在 cmd 这些程序已经在底座上跑了，第四十四批也问到了真 Windows 的默认环境（`CreateEnvironmentBlock`，不继承当前进程的）。

底座从 Mac 这边直接开的第一个进程，环境现在是空的。Wine 借来的 ntdll.dll 启动时会自己补一项 `PROCESSOR_ARCHITECTURE=AMD64`，
所以程序看到的环境里只有这一项：没有 PATH、SystemRoot、TEMP。

## 决定
1. **从哪来**：底座自己造，不拿 Mac 的。Mac 的环境变量照旧不给程序（ADR 0133：里面可能有密钥）。
   只有底座从 Mac 这边开的第一个进程用它。子进程照旧拿父进程给的块（不给就继承父进程的），底座原样交过去、不添不删。
2. **哪些名字、什么值**：照第四十四批量到的真 Windows 默认环境。q_env.h 问的 34 个名字里，64 位进程只有 `PROCESSOR_ARCHITEW6432` 没有。
   - 系统的固定值照答案：`SystemRoot`、`windir` 是 `C:\Windows`，`ComSpec` 是 `C:\Windows\system32\cmd.exe`，`OS` 是 `Windows_NT`，
     `SystemDrive` 是 `C:`，`ProgramFiles`、`ProgramW6432` 是 `C:\Program Files`，`ProgramFiles(x86)` 是 `C:\Program Files (x86)`，
     `CommonProgramFiles` 是 `C:\Program Files\Common Files`，`ProgramData`、`ALLUSERSPROFILE` 是 `C:\ProgramData`，`PUBLIC` 是 `C:\Users\Public`，
     `PROCESSOR_ARCHITECTURE` 是 `AMD64`，`DriverData` 是 `C:\Windows\System32\Drivers\DriverData`。
   - `PATH` 依次是 system32、Windows、Wbem、WindowsPowerShell\v1.0、OpenSSH 五个系统文件夹（答案里就是这个次序）。
     底座的 C: 盘里后三个文件夹没有，照样写上：真 Windows 有，程序找不到时多试几个文件夹，花不了多少。
   - 补题（7 道，两台、64 和 32 位四份一模一样）量的照答案：`PATHEXT` 是 `.COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC`，
     `HOMEDRIVE` 是 `C:`，`CommonProgramFiles(x86)` 是 `C:\Program Files (x86)\Common Files`，`CommonProgramW6432` 是 `C:\Program Files\Common Files`；
     `PSModulePath` 一共 5 段，`C:\Program Files\WindowsPowerShell\Modules` 在系统目录下那段的前面，另外 3 段没量（多半是用户文件夹和机器上装的），只放这两段。
   - **次序**：按名字排、不分大小写（`env_default_order` 是 `8sefgp2wuvtli34jmno9bcdxah056rq71`；`ProgramFiles` 在 `ProgramFiles(x86)` 前面，
     说明比的是名字，不是整条「名字=值」）。第四十四批的 `env_default_shape` 说 sorted=0，是那道题拿整条比的缘故。
   - 处理器那几项和底座在别处报的对得上：`NUMBER_OF_PROCESSORS` 是 `SystemBasicInformation` 报的个数，
     `PROCESSOR_LEVEL`、`PROCESSOR_REVISION` 是 `GetSystemInfo` 拿到的级别、修订号（十进制、四位十六进制），
     `PROCESSOR_IDENTIFIER` 照「<厂商的叫法> Family <级别> Model <型号> Stepping <步进>, <厂商>」由它们拼出来
     （厂商从 CPUID 第 0 叶读；GenuineIntel 叫 Intel64，AuthenticAMD 叫 AMD64，这个叫法没有问真 Windows，照 Wine 当线索）。
     补题只问对不对得上，不打值（那是这台机器的处理器型号）；真 Windows 上全都对得上，「Family … Model … Stepping …,」这个样子也对。
3. **用户名、电脑名用固定的**：`USERNAME` 是 `Keainie`，`COMPUTERNAME`、`USERDOMAIN` 是 `KEAINIE`（本机账户的域就是电脑名，补题核对）。电脑名后来改了，见「后来」。
   不用 Mac 的登录名和电脑名：程序的崩溃报告、遥测常常带上这两样，固定的就不会把用户的名字带出去；存档路径在不同的 Mac 上也一样。
   用户文件夹照答案的关系：`USERPROFILE` 是 `C:\Users\Keainie`，`APPDATA`、`LOCALAPPDATA` 在它的 `AppData\Roaming`、`AppData\Local`，
   `HOMEDRIVE` 加 `HOMEPATH` 就是它。
4. **TEMP 放哪**：`TEMP`、`TMP` 都是 `LOCALAPPDATA\Temp`（`C:\Users\Keainie\AppData\Local\Temp`）。这是标准装好的 Windows 的样子；
   GitHub 的机器上 `TEMP` 不在那里（答案 temp=0）是它们自己设的，`TMP` 和 `TEMP` 一样（tmp=1）照答案。
5. **文件夹先建好**：底座的 C: 盘（这台 Mac 的临时文件夹里的 `keainie-base/drive_c`，ADR 0164）里先建好用户文件夹、`AppData` 下面两个、
   `Temp`、`Users\Public`、`ProgramData`、两个 `Program Files` 和它们的 `Common Files`，免得程序往 TEMP 写东西时找不到文件夹。

## 不做的、先记着
- **子进程多出来的那一项**：第四十四批里给子进程一块环境，子进程里会多一项 `PROCESSOR_ARCHITECTURE`。底座交出去的块已经和给的一字不差
  （临时打印核对过），是子进程里 Wine 借来的 ntdll.dll 启动时自己补的；真 Windows 不补。要改得先找到它在 ntdll.dll 启动的哪一步、
  怎么让它不补，或者等那一步换成底座自己的。记进困难地图。
- **`CreateEnvironmentBlock` 出错 109**：userenv 要从注册表读系统和用户的环境，底座还没有注册表。等做注册表时再接。
- `GetUserNameW`、`GetComputerNameW` 在底座上还不一定和环境里的一样（Wine 的这两个分别看自己的环境变量和注册表），补题的 `env_default_agree` 只量真 Windows；
  做到注册表时一起对上。
- 32 位进程的那几项（`PROCESSOR_ARCHITEW6432`、`(x86)` 的路径）等底座能跑 32 位程序时再说。
- 真 Windows 默认环境里还有 34 个以外的名字，没量，不加。

## 后来
- 2026-12-13（顾问提醒）：**电脑名不再大家都叫 KEAINIE**。两个朋友在同一个局域网里都用 Keainie 时会撞名，有些局域网游戏、发现房间、存档同步按电脑名认机器。
  改成每个环境第一次起时生成一次、之后不变：照新装的 Windows 常见的样子，`DESKTOP-` 加 7 个大写字母或数字，一共 15 个字（NetBIOS 名字最多 15 个），
  随机数从 `/dev/urandom` 拿。还是不用 Mac 的电脑名（隐私）；`USERDOMAIN` 跟着它；用户名照旧固定是 `Keainie`。
  底座现在还没有「环境」这一层，名字存在底座自己的文件夹（这台 Mac 的临时文件夹里的 `keainie-base/computer-name`），
  先写临时文件再一下子放到位，两个底座同时第一次起时后到的用先存好的；存的坏了就重新生成。临时文件夹被系统清掉以后会换一个名字，
  等底座有了自己的环境（和注册表的 ComputerName）就存进环境里。
  测试：`computer_names_look_like_new_windows_installs`（样子、15 个字、哪些不算能用的名字）、`computer_name_is_made_once_and_kept`（第一次生成、读回同一个、坏了重新生成）。
  `DESKTOP-` 这个样子没有问真 Windows（GitHub 的机器名是它们自己起的），只当常见的样子用。
- 2026-12-13 顾问审 f36997b 指出：电脑名存在 `std::env::temp_dir()/keainie-base`，Mac 上那是 `/var/folders/…/T`，系统会定期清掉好几天没碰的文件，
  一清电脑名就变了（「生成一次、之后不变」不成立，按电脑名认机器的程序会当成新机器），C: 盘也放在那里，上面的东西也会没。
  **改了**：底座自己的东西放在 Keainie 的根目录下面的 `base`（`KEAINIE_HOME`，没有就是 `~/.keainie`；`run::base_folder`），电脑名是 `base/computer-name`，
  C: 盘是 `base/drive_c`。和 Keainie 的环境（`envs`）分开放，不碰它们。现在还是整个底座一份；以后底座有了自己的环境，
  再挪进每个环境的文件夹，和 B117（着色器缓存也在临时文件夹）一起定「环境自己的东西放哪」。旧位置的不搬（只有开发时跑过）。
  新测试 `base_folder_is_kept_under_keainie_home` 先编译不过（`KEAINIE_HOME`、`HOME`、空值、都没有，没设 `KEAINIE_HOME` 时真的位置不在临时文件夹里）。
  cmd 连开两次：第一次在新位置生成 DESKTOP-2QRO1EG，第二次读回同一个，`%TEMP%` 照旧。
