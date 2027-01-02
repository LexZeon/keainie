// SPDX-License-Identifier: LGPL-2.1-or-later
//! 系统自带的登记项：真 Windows 装好就有、程序一开门常读的那几把键。版本号（Python 的 `platform`、安装程序）、电脑名
//! （`gethostname`、`GetComputerNameW` 都从这里来）、处理器（Node 的 `os.cpus()`）、机器号（按机器认人的程序）、
//! 用户的几个文件夹、往里添 PATH 的环境变量、没人接的异常交给哪个调试器。
//!
//! 哪把键里有哪些值、什么种类、怎么写，照真 Windows Server 2025 的答案（`tools/nt-answers/sysreg.c`）。每台机器不一样的照这台机器填；
//! 版本那几格照我们报的 Windows 10 22H2（文档「Windows 10 release information」），不照答题那台服务器。没有的（装机日期、产品号）不编。
//!
//! 时区那把（[`ZONE`]）说变就变，摆在这里的是空的，程序打开它时再填（[`zone`]）。

use crate::info::Machine;
use crate::registrar::{Data, Root, Step, REG_BINARY, REG_DWORD, REG_SZ};
use crate::registry::view;
use crate::usual_keys;
use crate::zone::{Rule, Zone};

/// 我们报的版本：和运行时的 ntdll 不看登记项时自己报的一样（10.0.19045，它有登记项就照登记项）
const BUILD: &str = "19045";
/// 小版本（UBR）：文档「Windows 10 release information」里 22H2 在 2026 年 12 月 8 日的那次更新
const REVISION: u32 = 7940;

/// 这台机器、这个环境的
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub machine: &'a Machine,
    /// CPUID 第 0 叶的厂商名
    pub vendor: &'a str,
    /// 处理器叫什么、多少 MHz（不知道的是 0，不写那一格）
    pub processor: &'a str,
    pub mhz: u32,
    /// 电脑名（[`crate::start::computer_name`]）、机器号（[`machine_guid`]）
    pub computer: &'a str,
    pub guid: &'a str,
    /// 运行时带着 Mono：开得了 .NET 程序（[`crate::dotnet`]）
    pub mono: bool,
    /// 运行时带着哪一版 Gecko（[`crate::bundled::gecko`]）
    pub gecko: Option<&'a str>,
    /// 是否挂上了 PowerShell 7 附件
    pub powershell: bool,
}

/// 表里一格的内容；`Text`、`Path` 里的 `{名字}` 换成这台机器的
pub(crate) enum Cell {
    Text(&'static str),
    /// REG_EXPAND_SZ
    Path(&'static str),
    Number(u32),
    Bytes(&'static [u8]),
}
use Cell::{Bytes, Number, Path, Text};

pub(crate) type Table = &'static [(&'static str, &'static [(&'static str, Cell)])];

const MACHINE: Table = &[
    // wowmark.c 的 there_* 两边都能打开。拼写和是否共用按 wowreg.c 的 LM，
    // 由 low 分出另一边；只建空键，不替用户添加自启动项或安装记录。
    (r"SOFTWARE\Classes\Installer", &[]),
    (r"SOFTWARE\Microsoft\Shared Tools\Msinfo", &[]),
    (r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", &[]),
    (r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", &[]),
    (r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDlls", &[]),
    (r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer", &[]),
    // 手势识别库（base/dlls/mshwgst.c）登记在哪，照 gestures.c 的 basics；名字、厂商写自己的。类型 2 是能认手势的那一类
    (
        r"SOFTWARE\Microsoft\TPG\System Recognizers\{BED9A940-7D48-48E3-9A68-F4887A5A1B2E}",
        &[
            ("Recognized Languages", Bytes(&[0; 128])),
            ("Recognizer Capability Flags", Number(2)),
            ("Recognizer dll", Path(r"%SystemRoot%\system32\mshwgst.dll")),
            ("Recognizer Name", Path("Keainie Gesture Recognizer")),
            ("Vendor Name", Path("Keainie")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        &[
            ("SystemRoot", Text(r"C:\Windows")),
            ("PathName", Text(r"C:\Windows")),
            ("CurrentVersion", Text("6.3")),
            ("CurrentMajorVersionNumber", Number(10)),
            ("CurrentMinorVersionNumber", Number(0)),
            ("CurrentBuild", Text(BUILD)),
            ("CurrentBuildNumber", Text(BUILD)),
            ("UBR", Number(REVISION)),
            ("CurrentType", Text("Multiprocessor Free")),
            ("DisplayVersion", Text("22H2")),
            ("ReleaseId", Text("2009")),
            ("ProductName", Text("Windows 10 Pro")),
            ("EditionID", Text("Professional")),
            ("InstallationType", Text("Client")),
            ("SoftwareType", Text("System")),
        ],
    ),
    // 性能计数器（perfdata.c 的 names、objects）：名字由 perfos.dll 里那张表来，号到哪为止照那张表；下面两把打开来是
    // HKEY_PERFORMANCE_TEXT（[`COUNTER_NAMES`]）
    (
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Perflib",
        &[
            ("Base Index", Number(1847)),
            ("Last Counter", Number(1916)),
            ("Last Help", Number(1917)),
            ("Version", Number(0x1_0001)),
        ],
    ),
    (r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Perflib\009", &[]),
    (r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Perflib\_V2Providers", &[]),
    (r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Perflib\CurrentLanguage", &[]),
    // 没有调试器：答题的那台机器写的就是一个减号。没有这一格，运行时会去开它自己的调试器
    (
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AeDebug",
        &[("UserDebuggerHotKey", Number(0)), ("Debugger", Text("-"))],
    ),
    (r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AeDebug\AutoExclusionList", &[]),
    (
        r"SOFTWARE\Microsoft\Windows\CurrentVersion",
        &[
            ("ProgramFilesDir", Text(r"C:\Program Files")),
            ("CommonFilesDir", Text(r"C:\Program Files\Common Files")),
            ("ProgramFilesDir (x86)", Text(r"C:\Program Files (x86)")),
            ("CommonFilesDir (x86)", Text(r"C:\Program Files (x86)\Common Files")),
            ("CommonW6432Dir", Text(r"C:\Program Files\Common Files")),
            ("ProgramW6432Dir", Text(r"C:\Program Files")),
            ("ProgramFilesPath", Path("%ProgramFiles%")),
            ("DevicePath", Path(r"%SystemRoot%\inf")),
            ("MediaPathUnexpanded", Path(r"%SystemRoot%\Media")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        &[
            ("Common AppData", Path("%ProgramData%")),
            ("Common Desktop", Path(r"%PUBLIC%\Desktop")),
            ("Common Documents", Path(r"%PUBLIC%\Documents")),
            ("Common Programs", Path(r"%ProgramData%\Microsoft\Windows\Start Menu\Programs")),
            ("Common Start Menu", Path(r"%ProgramData%\Microsoft\Windows\Start Menu")),
            ("Common Startup", Path(r"%ProgramData%\Microsoft\Windows\Start Menu\Programs\Startup")),
            ("Common Templates", Path(r"%ProgramData%\Microsoft\Windows\Templates")),
            ("CommonMusic", Path(r"%PUBLIC%\Music")),
            ("CommonPictures", Path(r"%PUBLIC%\Pictures")),
            ("CommonVideo", Path(r"%PUBLIC%\Videos")),
            ("{3D644C9B-1FB8-4f30-9B45-F670235F79C0}", Path(r"%PUBLIC%\Downloads")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
        &[
            (
                "Common Administrative Tools",
                Text(r"{ProgramData}\Microsoft\Windows\Start Menu\Programs\Administrative Tools"),
            ),
            ("Common AppData", Text("{ProgramData}")),
            ("Common Desktop", Text(r"{PUBLIC}\Desktop")),
            ("Common Documents", Text(r"{PUBLIC}\Documents")),
            ("Common Programs", Text(r"{ProgramData}\Microsoft\Windows\Start Menu\Programs")),
            ("Common Start Menu", Text(r"{ProgramData}\Microsoft\Windows\Start Menu")),
            ("Common Startup", Text(r"{ProgramData}\Microsoft\Windows\Start Menu\Programs\Startup")),
            ("Common Templates", Text(r"{ProgramData}\Microsoft\Windows\Templates")),
            ("CommonMusic", Text(r"{PUBLIC}\Music")),
            ("CommonPictures", Text(r"{PUBLIC}\Pictures")),
            ("CommonVideo", Text(r"{PUBLIC}\Videos")),
        ],
    ),
    (r"SOFTWARE\Microsoft\Cryptography", &[("MachineGuid", Text("{guid}"))]),
    (r"SYSTEM\CurrentControlSet\Control\ComputerName\ComputerName", &[("ComputerName", Text("{computer}"))]),
    (r"SYSTEM\CurrentControlSet\Control\ComputerName\ActiveComputerName", &[("ComputerName", Text("{computer}"))]),
    (r"SYSTEM\CurrentControlSet\Control\ProductOptions", &[("ProductType", Text("WinNT"))]),
    (
        r"SYSTEM\CurrentControlSet\Control\Windows",
        &[
            ("ComponentizedBuild", Number(1)),
            ("CSDReleaseType", Number(0)),
            ("CSDVersion", Number(0)),
            ("Directory", Path("%SystemRoot%")),
            ("ErrorMode", Number(0)),
            ("NoInteractiveServices", Number(1)),
            ("ShellErrorMode", Number(1)),
            ("SystemDirectory", Path(r"%SystemRoot%\system32")),
        ],
    ),
    // 路径多长底座都收（文档「Maximum Path Length Limitation」：1 是放开 260 个字的上限）
    (r"SYSTEM\CurrentControlSet\Control\FileSystem", &[("LongPathsEnabled", Number(1))]),
    (
        r"SYSTEM\CurrentControlSet\Control\Session Manager",
        &[("CriticalSectionTimeout", Number(0x27_8d00)), ("GlobalFlag", Number(0)), ("ProtectionMode", Number(1))],
    ),
    (
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        &[
            ("ComSpec", Path(r"%SystemRoot%\system32\cmd.exe")),
            ("DriverData", Text("{DriverData}")),
            ("NUMBER_OF_PROCESSORS", Text("{NUMBER_OF_PROCESSORS}")),
            ("OS", Text("Windows_NT")),
            (
                "Path",
                Path(
                    r"%SystemRoot%\system32;%SystemRoot%;%SystemRoot%\System32\Wbem;%SYSTEMROOT%\System32\WindowsPowerShell\v1.0\;%SYSTEMROOT%\System32\OpenSSH\",
                ),
            ),
            ("PATHEXT", Text("{PATHEXT}")),
            ("PROCESSOR_ARCHITECTURE", Text("AMD64")),
            ("PROCESSOR_IDENTIFIER", Text("{PROCESSOR_IDENTIFIER}")),
            ("PROCESSOR_LEVEL", Text("{PROCESSOR_LEVEL}")),
            ("PROCESSOR_REVISION", Text("{PROCESSOR_REVISION}")),
            (
                "PSModulePath",
                Path(r"%ProgramFiles%\WindowsPowerShell\Modules;%SystemRoot%\system32\WindowsPowerShell\v1.0\Modules"),
            ),
            ("TEMP", Path(r"%SystemRoot%\TEMP")),
            ("TMP", Path(r"%SystemRoot%\TEMP")),
            ("USERNAME", Text("SYSTEM")),
            ("windir", Path("%SystemRoot%")),
        ],
    ),
    // 空的：程序打开它时才填（[`zone`]）
    (r"SYSTEM\CurrentControlSet\Control\TimeZoneInformation", &[]),
    // 谁供性能计数器的数、供哪几个对象；照登记项去找的程序（.NET 的 PerformanceCounter、pdh）都走 HKEY_PERFORMANCE_DATA
    (
        r"SYSTEM\CurrentControlSet\Services\PerfDisk\Performance",
        &[
            ("Library", Path(r"%SystemRoot%\system32\perfos.dll")),
            ("Open", Text("OpenDiskObject")),
            ("Collect", Text("CollectDiskObjectData")),
            ("Close", Text("CloseDiskObject")),
            ("Object List", Text("234 236")),
        ],
    ),
    (
        r"SYSTEM\CurrentControlSet\Services\PerfOS\Performance",
        &[
            ("Library", Path(r"%SystemRoot%\system32\perfos.dll")),
            ("Open", Text("OpenOSObject")),
            ("Collect", Text("CollectOSObjectData")),
            ("Close", Text("CloseOSObject")),
            ("Object List", Text("2 4 86 238 260 700 1848")),
        ],
    ),
    (
        r"SYSTEM\CurrentControlSet\Services\PerfProc\Performance",
        &[
            ("Library", Path(r"%SystemRoot%\system32\perfos.dll")),
            ("Open", Text("OpenSysProcessObject")),
            ("Collect", Text("CollectSysProcessObjectData")),
            ("Close", Text("CloseSysProcessObject")),
            ("Object List", Text("230 232")),
        ],
    ),
    (
        r"SYSTEM\CurrentControlSet\Services\Tcpip\Performance",
        &[
            ("Library", Path(r"%SystemRoot%\system32\perfos.dll")),
            ("Open", Text("OpenTcpIpPerformanceData")),
            ("Collect", Text("CollectTcpIpPerformanceData")),
            ("Close", Text("CloseTcpIpPerformanceData")),
            ("Object List", Text("510 546 582 638 658 548 1534 1530 1532")),
        ],
    ),
    (
        r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters",
        &[
            ("DataBasePath", Path(r"%SystemRoot%\System32\drivers\etc")),
            ("Domain", Text("")),
            ("ForwardBroadcasts", Number(0)),
            ("Hostname", Text("{computer}")),
            ("ICSDomain", Text("mshome.net")),
            ("IPEnableRouter", Number(0)),
            ("NameServer", Text("")),
            ("NV Hostname", Text("{computer}")),
            ("SyncDomainWithMembership", Number(1)),
        ],
    ),
    (r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Adapters", &[]),
    (r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces", &[]),
    (r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\PersistentRoutes", &[]),
    (r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Winsock", &[]),
    (r"HARDWARE\DESCRIPTION\System", &[("Identifier", Text("AT/AT COMPATIBLE"))]),
    // 和给程序看的 SMBIOS 表（[`crate::smbios`]）写得一样
    (
        r"HARDWARE\DESCRIPTION\System\BIOS",
        &[
            ("BIOSVendor", Text(crate::smbios::MAKER)),
            ("BIOSVersion", Text(crate::smbios::VERSION)),
            ("SystemManufacturer", Text(crate::smbios::MAKER)),
            ("SystemProductName", Text(crate::smbios::MAKER)),
            ("SystemVersion", Text(crate::smbios::VERSION)),
        ],
    ),
];

const PERSON: Table = &[
    // 微软「Internet Settings」、RegNotifyChangeKeyValue。只建空键，代理等问到才取（ADR 0347）。
    (r"Software\Microsoft\Windows\CurrentVersion\Internet Settings\Connections", &[]),
    (
        r"Environment",
        &[("TEMP", Path(r"%USERPROFILE%\AppData\Local\Temp")), ("TMP", Path(r"%USERPROFILE%\AppData\Local\Temp"))],
    ),
    (
        r"Volatile Environment",
        &[
            ("APPDATA", Text("{APPDATA}")),
            ("HOMEDRIVE", Text("{HOMEDRIVE}")),
            ("HOMEPATH", Text("{HOMEPATH}")),
            ("LOCALAPPDATA", Text("{LOCALAPPDATA}")),
            ("LOGONSERVER", Text(r"\\{computer}")),
            ("USERDOMAIN", Text("{USERDOMAIN}")),
            ("USERDOMAIN_ROAMINGPROFILE", Text("{USERDOMAIN}")),
            ("USERNAME", Text("{USERNAME}")),
            ("USERPROFILE", Text("{USERPROFILE}")),
        ],
    ),
    // 微软「Visual Styles」：Windows 8 起主题一直开着。五个值照 theme/api.c 的 reg
    (
        r"Software\Microsoft\Windows\CurrentVersion\ThemeManager",
        &[
            ("ThemeActive", Text("1")),
            ("LoadedBefore", Text("1")),
            ("DllName", Path(r"%SystemRoot%\resources\Themes\Aero\Aero.msstyles")),
            ("ColorName", Text("NormalColor")),
            ("SizeName", Text("NormalSize")),
        ],
    ),
    (
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        &[
            ("AppData", Path(r"%USERPROFILE%\AppData\Roaming")),
            ("Cache", Path(r"%USERPROFILE%\AppData\Local\Microsoft\Windows\INetCache")),
            ("Cookies", Path(r"%USERPROFILE%\AppData\Local\Microsoft\Windows\INetCookies")),
            ("Desktop", Path(r"%USERPROFILE%\Desktop")),
            ("Favorites", Path(r"%USERPROFILE%\Favorites")),
            ("History", Path(r"%USERPROFILE%\AppData\Local\Microsoft\Windows\History")),
            ("Local AppData", Path(r"%USERPROFILE%\AppData\Local")),
            ("My Music", Path(r"%USERPROFILE%\Music")),
            ("My Pictures", Path(r"%USERPROFILE%\Pictures")),
            ("My Video", Path(r"%USERPROFILE%\Videos")),
            ("NetHood", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Network Shortcuts")),
            ("Personal", Path(r"%USERPROFILE%\Documents")),
            ("PrintHood", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Printer Shortcuts")),
            ("Programs", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Start Menu\Programs")),
            ("Recent", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Recent")),
            ("SendTo", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\SendTo")),
            ("Start Menu", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Start Menu")),
            ("Startup", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup")),
            ("Templates", Path(r"%USERPROFILE%\AppData\Roaming\Microsoft\Windows\Templates")),
            ("{374DE290-123F-4565-9164-39C4925E467B}", Path(r"%USERPROFILE%\Downloads")),
        ],
    ),
    (
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
        &[
            ("!Do not use this registry key", Text("Use the SHGetFolderPath or SHGetKnownFolderPath function instead")),
            ("AppData", Text(r"{USERPROFILE}\AppData\Roaming")),
            ("Cache", Text(r"{USERPROFILE}\AppData\Local\Microsoft\Windows\INetCache")),
            ("Cookies", Text(r"{USERPROFILE}\AppData\Local\Microsoft\Windows\INetCookies")),
            ("Desktop", Text(r"{USERPROFILE}\Desktop")),
            ("Favorites", Text(r"{USERPROFILE}\Favorites")),
            ("Fonts", Text(r"C:\Windows\Fonts")),
            ("History", Text(r"{USERPROFILE}\AppData\Local\Microsoft\Windows\History")),
            ("Local AppData", Text(r"{USERPROFILE}\AppData\Local")),
            ("My Music", Text(r"{USERPROFILE}\Music")),
            ("My Pictures", Text(r"{USERPROFILE}\Pictures")),
            ("My Video", Text(r"{USERPROFILE}\Videos")),
            ("NetHood", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Network Shortcuts")),
            ("Personal", Text(r"{USERPROFILE}\Documents")),
            ("PrintHood", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Printer Shortcuts")),
            ("Programs", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Start Menu\Programs")),
            ("Recent", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Recent")),
            ("SendTo", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\SendTo")),
            ("Start Menu", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Start Menu")),
            ("Startup", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup")),
            ("Templates", Text(r"{USERPROFILE}\AppData\Roaming\Microsoft\Windows\Templates")),
            ("{374DE290-123F-4565-9164-39C4925E467B}", Text(r"{USERPROFILE}\Downloads")),
            ("{4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4}", Text(r"{USERPROFILE}\Saved Games")),
            ("{A520A1A4-1780-4FF6-BD18-167343C5AF16}", Text(r"{USERPROFILE}\AppData\LocalLow")),
        ],
    ),
];

/// 时区那把键，摆的时候是空的
pub const ZONE: &str = r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Control\TimeZoneInformation";

/// 都摆上要走的步（[`crate::registrar::Tree::register`]）
pub fn steps(facts: &Facts) -> Vec<Step> {
    let mut known: Vec<(String, String)> =
        crate::start::default_environment(facts.machine, facts.vendor, facts.computer)
            .iter()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (format!("{{{name}}}"), value.to_string()))
            .collect();
    known.push(("{computer}".into(), facts.computer.into()));
    known.push(("{guid}".into(), facts.guid.into()));
    let mut steps = Vec::new();
    for (root, under, table) in [
        (Root::LocalMachine, "", MACHINE),
        (Root::LocalMachine, "", usual_keys::MACHINE_VALUES),
        (Root::LocalMachine, r"SOFTWARE\Classes\", crate::file_types::CLASSES),
        (Root::LocalMachine, r"SOFTWARE\Classes\", usual_keys::CLASS_VALUES),
        (Root::CurrentUser, "", PERSON),
        (Root::CurrentUser, "", usual_keys::PERSON_VALUES),
        (Root::LocalMachine, "", if facts.mono { crate::dotnet::KEYS } else { &[] }),
    ] {
        for (path, cells) in table {
            let path = parts(&format!("{under}{path}"));
            steps.push(Step::Key { root, path: path.clone(), replace: false, default: None });
            for (name, cell) in *cells {
                let data = match cell {
                    Text(text) => Data::Text(filled(text, &known)),
                    Path(text) if *name == "Path" && facts.powershell => {
                        let mut value = text.to_string();
                        crate::bundled::add_powershell(&mut value);
                        Data::Expand(value)
                    }
                    Path(text) => Data::Expand((*text).into()),
                    Number(n) => Data::Number(*n),
                    Bytes(bytes) => Data::Bytes(bytes.to_vec()),
                };
                steps.push(Step::Value { root, path: path.clone(), name: (*name).into(), data });
            }
        }
    }
    for (root, under, paths) in [
        (Root::LocalMachine, "", usual_keys::MACHINE),
        (Root::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\", usual_keys::WINDOWS),
        (Root::LocalMachine, r"SOFTWARE\Classes\", usual_keys::CLASSES),
        (Root::CurrentUser, "", usual_keys::PERSON),
        (Root::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\", usual_keys::PERSON_WINDOWS),
    ] {
        let key =
            |path: &&str| Step::Key { root, path: parts(&format!("{under}{path}")), replace: false, default: None };
        steps.extend(paths.iter().map(key));
    }
    // 一个逻辑处理器一把键（libuv 照数字一个个打开，数不够就出错）；`Identifier` 是环境变量里的那句去掉厂商
    let identifier = known.iter().find(|(name, _)| name == "{PROCESSOR_IDENTIFIER}").map_or("", |(_, value)| value);
    let identifier = identifier.rsplit_once(", ").map_or(identifier, |(front, _)| front);
    for number in 0..facts.machine.processors {
        let path = parts(&format!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\{number}"));
        let mut put = |name: &str, data| {
            steps.push(Step::Value { root: Root::LocalMachine, path: path.clone(), name: name.into(), data });
        };
        put("Component Information", Data::Bytes(vec![0; 16]));
        put("Identifier", Data::Text(identifier.into()));
        put("ProcessorNameString", Data::Text(facts.processor.into()));
        put("VendorIdentifier", Data::Text(facts.vendor.into()));
        if facts.mhz != 0 {
            put("~MHz", Data::Number(facts.mhz));
        }
    }
    if let Some(version) = facts.gecko {
        let (path, name) = (parts(&format!(r"SOFTWARE\Wine\MSHTML\{version}")), "GeckoPath".into());
        let data = Data::Text(format!(r"C:\{}", crate::bundled::gecko("system32", version)));
        steps.push(Step::Value { root: Root::LocalMachine, path, name, data });
    }
    // 文档「Application Registration」的 App Paths，默认值是完整文件名。wowreg.c：两种位数共用。
    if facts.powershell {
        let path = parts(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\pwsh.exe");
        let data = Data::Text(format!(r"C:\{}\pwsh.exe", crate::bundled::POWERSHELL));
        steps.push(Step::Value { root: Root::LocalMachine, path, name: String::new(), data });
    }
    // sysfiles.c：照名字开、不在找程序的路上的几个
    for (name, data) in [
        ("IEXPLORE.EXE", Data::Text(r"C:\Program Files\Internet Explorer\IEXPLORE.EXE".into())),
        ("wmplayer.exe", Data::Expand(r"%ProgramFiles(x86)%\Windows Media Player\wmplayer.exe".into())),
        ("PowerShell.exe", Data::Expand(r"%SystemRoot%\system32\WindowsPowerShell\v1.0\PowerShell.exe".into())),
    ] {
        let path = parts(&format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{name}"));
        steps.push(Step::Value { root: Root::LocalMachine, path, name: String::new(), data });
    }
    steps.extend(low(&steps));
    // 只有 32 位那份有（acm.c 的 drivers）
    let path = parts(r"SOFTWARE\WOW6432Node\Microsoft\Windows NT\CurrentVersion\Drivers32");
    let (name, data) = ("vidc.cvid".into(), Data::Text("iccvid.dll".into()));
    steps.push(Step::Value { root: Root::LocalMachine, path, name, data });
    // 微软「Detect if a WebView2 Runtime is already installed」。只在文档点名的两个视图登记。
    // SDK 的 FaultingModuleVersion 示例只作兼容号，能力还得问 QueryInterface（ADR 0351）。
    let client = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    for (root, under) in [(Root::LocalMachine, r"SOFTWARE\WOW6432Node"), (Root::CurrentUser, "Software")] {
        let path = parts(&format!(r"{under}\{client}"));
        steps.push(Step::Key { root, path: path.clone(), replace: false, default: None });
        let data = Data::Text(crate::bundled::WEBVIEW_VERSION.into());
        steps.push(Step::Value { root, path, name: "pv".into(), data });
    }
    // 静态链进程序的加载器不看上面那条，读 ClientState 的 EBWebView，照它去装运行时的 dll（go-webview2 的 find_dll_installed.go，ADR 0403）。
    let path = parts(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\ClientState\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}");
    steps.push(Step::Key { root: Root::LocalMachine, path: path.clone(), replace: false, default: None });
    let data = Data::Text(format!(r"C:\{}", crate::bundled::WEBVIEW));
    steps.push(Step::Value { root: Root::LocalMachine, path, name: "EBWebView".into(), data });
    steps
}

/// filetypes.c 的 JSFile、VBSFile：脚本引擎登记 ScriptEngine 时会连原来的打开命令一起删掉。
/// 建种子时把系统的文件类型值放在脚本之后写，只补值，保留脚本的引擎、COM 登记和别的动词。
pub fn separate_file_types(steps: Vec<Step>) -> (Vec<Step>, Vec<Step>) {
    steps.into_iter().partition(|step| {
        !matches!(step, Step::Value { root: Root::LocalMachine, path, .. }
            if matches!(path.as_slice(), [a, b, ..] if a == "SOFTWARE" && b == "Classes"))
    })
}

/// 32 位程序看到的那一份（[`view`]）：两边共用的是链接，不共用的照抄；两个程序文件夹是 `(x86)` 的
/// （`tools/nt-answers/wowreg.c` 的 program_files_dir、common_files_dir）
fn low(steps: &[Step]) -> Vec<Step> {
    let machine = |full: &str| parts(full.strip_prefix(r"\REGISTRY\MACHINE\").unwrap_or(full));
    let key =
        |path: &[String]| Step::Key { root: Root::LocalMachine, path: path.to_vec(), replace: false, default: None };
    let mut out = Vec::new();
    for (link, target) in view::links() {
        let (link, target) = (machine(&link), machine(&target));
        // 指着的那把真 Windows 上都在（wowmark.c 的 there_*）：列得出来的要打得开
        out.push(key(&target));
        let to = Data::Link(format!(r"\REGISTRY\MACHINE\{}", target.join(r"\")));
        out.push(Step::Value { root: Root::LocalMachine, path: link, name: view::LINK_VALUE.into(), data: to });
    }
    let there =
        |path: &[String]| view::narrow_parts(&[&["REGISTRY".to_string(), "MACHINE".to_string()], path].concat());
    for step in steps {
        match step {
            Step::Key { root: Root::LocalMachine, path, .. } => {
                out.extend(there(path).map(|path| key(&path[2..])));
            }
            Step::Value { root: root @ Root::LocalMachine, path, name, data } => {
                if crate::dotnet::WIDE_ONLY.contains(&name.as_str()) {
                    continue;
                }
                let data = match name.as_str() {
                    "ProgramFilesDir" => Data::Text(r"C:\Program Files (x86)".into()),
                    "CommonFilesDir" => Data::Text(r"C:\Program Files (x86)\Common Files".into()),
                    "msacm.l3acm" => Data::Text(r"C:\Windows\SysWOW64\l3codeca.acm".into()),
                    _ => match data {
                        Data::Text(text) => Data::Text(crate::dotnet::narrow_text(text)),
                        same => same.clone(),
                    },
                };
                let value =
                    |path: Vec<String>| Step::Value { root: *root, path: path[2..].to_vec(), name: name.clone(), data };
                out.extend(there(path).map(value));
            }
            _ => {}
        }
    }
    out
}

/// 装程序的文件夹登记在这几个值里，真 Windows 上也都在
const PROGRAMS: [&str; 2] = ["ProgramFilesDir", "CommonFilesDir"];

/// 登记着的用户文件夹、大家的文件夹（两把 `Shell Folders`），从 C: 的根算起。真 Windows 上它们都在（`sysreg.c` 里 `SHGetFolderPath` 答的
/// 和登记的一样），不在的话不带「建」的标志问它就答没有（文档「SHGetFolderPathW」）。摆登记项的时候一起建
pub fn folders(steps: &[Step]) -> Vec<String> {
    let of = |step: &Step| match step {
        Step::Value { path, name, data: Data::Text(text), .. }
            if path.last().is_some_and(|last| last == "Shell Folders") || PROGRAMS.contains(&name.as_str()) =>
        {
            text.strip_prefix(r"C:\").filter(|folder| !folder.starts_with("Windows")).map(str::to_string)
        }
        _ => None,
    };
    steps.iter().filter_map(of).collect()
}

/// `文字` 里的 `{名字}` 换成这台机器的。`known` 里没有的不动（GUID 那种名字只在值的名字里，不在内容里）
fn filled(text: &str, known: &[(String, String)]) -> String {
    if !text.contains('{') {
        return text.into();
    }
    known.iter().fold(text.to_string(), |text, (name, value)| text.replace(name, value))
}

fn parts(path: &str) -> Vec<String> {
    path.split('\\').map(str::to_string).collect()
}

/// 时区那把键里的值（名字、种类、内容），照 `tools/nt-answers/sysreg.c` 带参数 zone 问来的：换时间的那天见
/// [`Rule::registry_bytes`]；不过夏令时的地方 DaylightBias 是 0（和 `GetTimeZoneInformation` 答的 -60 不一样）。
/// `names` 是标准时间、夏令时的名字：真 Windows 写的是去 `tzres.dll` 里找的那种（`@tzres.dll,-322`），就是 `Time Zones` 下面那把键里的
/// MUI_Std、MUI_Dlt
pub fn zone(zone: &Zone, names: (&str, &str)) -> Vec<(&'static str, u32, Vec<u8>)> {
    let text = |text: &str| (REG_SZ, text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
    let number = |n: i32| (REG_DWORD, n.to_le_bytes().to_vec());
    let day = |rule: Option<Rule>| (REG_BINARY, rule.map_or([0; 16], |r| r.registry_bytes()).to_vec());
    [
        ("Bias", number(zone.bias)),
        ("DaylightBias", number(zone.daylight.map_or(0, |d| d.bias))),
        ("DaylightName", text(names.1)),
        ("DaylightStart", day(zone.daylight.map(|d| d.starts))),
        ("DynamicDaylightTimeDisabled", number(0)),
        ("StandardBias", number(0)),
        ("StandardName", text(names.0)),
        ("StandardStart", day(zone.daylight.map(|d| d.ends))),
        ("TimeZoneKeyName", text(zone.key)),
    ]
    .map(|(name, (kind, data))| (name, kind, data))
    .into()
}

/// 机器号（`MachineGuid`）：每个环境第一次起时生成一次，之后不变。随机的那一种 GUID（RFC 9562 第 4 版），真 Windows 写成小写、不带括号
pub fn machine_guid(random: [u8; 16]) -> String {
    let mut n = u128::from_be_bytes(random);
    n = n & !(0xf << 76) | 4 << 76;
    n = n & !(0b11 << 62) | 0b10 << 62;
    let hex = format!("{n:032x}");
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// 存下来的机器号还能不能用
pub fn valid_machine_guid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// 开到这两把键，拿到的是 HKEY_PERFORMANCE_TEXT 那把现成的：计数器的名字不存在登记表里（perfdata.c 的 names）
pub const COUNTER_NAMES: [&str; 2] = [
    r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Perflib\009",
    r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Perflib\CurrentLanguage",
];

/// [`steps`] 这一版摆出来什么的记号：存着的种子按它（和 [`Facts`]）认是不是这一版做的，开门时不用把几千步摆一遍再算
/// （1.7 毫秒）。表、转向的规矩改了，下面的 `the_print_is_the_one_of_this_version` 会说新的是多少
pub const PRINT: u64 = 0x5382_f69c_0700_30b7;

/// 存着的种子是照什么摆的：这台机器的（[`Facts`]）和这一版的（[`PRINT`]），哪样变了都不认
pub fn print(facts: &Facts) -> String {
    format!("{facts:?} {PRINT:016x}")
}

/// 同 [`print`]，不算每个环境自己的（电脑名、机器号）：几个环境能共用的那一份认它
pub fn shared_print(facts: &Facts) -> String {
    print(&Facts { computer: "", guid: "", ..*facts })
}

/// [`steps`] 里跟着电脑名、机器号变的那几步：几个环境共用的那一份换掉它们，就是这个环境的
pub fn own_steps(facts: &Facts) -> Vec<Step> {
    let shared = steps(&Facts { computer: "", guid: "", ..*facts });
    steps(facts).into_iter().zip(shared).filter(|(own, shared)| own != shared).map(|(own, _)| own).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Registry;

    /// 别的环境的那一份换掉电脑名、机器号，和这个环境自己从头摆的一个字节不差
    #[test]
    fn another_environments_keys_become_ours() {
        let machine = Machine { processors: 3, physical_pages: 1 << 20, signature: 0x906EA };
        let ours = Facts {
            machine: &machine,
            vendor: "V",
            processor: "P",
            mhz: 1,
            computer: COMPUTER,
            guid: GUID,
            mono: true,
            gecko: None,
            powershell: false,
        };
        let theirs = Facts { computer: "DESKTOP-OTHER", guid: "ffffffff-0000-4000-8000-0123456789ab", ..ours };
        assert_eq!(shared_print(&ours), shared_print(&theirs));
        assert_ne!(shared_print(&ours), shared_print(&Facts { mhz: 2, ..ours }));
        let made = |facts: &Facts| {
            let mut tree = crate::registrar::Tree::new("S-1-5-21-1");
            tree.register(&steps(facts));
            tree
        };
        let mut taken = made(&theirs);
        taken.register(&own_steps(&ours));
        assert_eq!(taken.to_bytes(), made(&ours).to_bytes());
        assert!(own_steps(&ours).len() < 20, "只换跟着变的：{}", own_steps(&ours).len());
    }

    #[test]
    fn the_print_is_the_one_of_this_version() {
        let machine = Machine { processors: 3, physical_pages: 1 << 20, signature: 0x906EA };
        let facts = Facts {
            machine: &machine,
            vendor: "V",
            processor: "P",
            mhz: 1,
            computer: "C",
            guid: GUID,
            mono: true,
            gecko: Some("2.0"),
            powershell: false,
        };
        let hash = format!("{:?}", steps(&facts))
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |hash, b| (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        assert_eq!(PRINT, hash, "登记项变了：PRINT 改成 {hash:#x}");
        // 认种子的那行字里两样都有
        assert!(print(&facts).ends_with(&format!(" {PRINT:016x}")));
        assert_ne!(print(&facts), print(&Facts { computer: "D", ..facts }));
    }

    const COMPUTER: &str = "DESKTOP-K4E1N2E";
    const GUID: &str = "0a1b2c3d-0000-4000-8000-0123456789ab";

    fn placed() -> Registry {
        placed_with_shell(false)
    }

    /// wowmark.c 的 there_* 和 wowreg.c 的 LM：两边都能开，只有 Classes 下的 Installer 共用。
    #[test]
    fn installer_keys_exist_in_both_views() -> Result<(), crate::Status> {
        let registry = placed();
        for path in [
            r"Classes\Installer",
            r"Microsoft\Shared Tools\Msinfo",
            r"Microsoft\Windows\CurrentVersion\Uninstall",
            r"Microsoft\Windows\CurrentVersion\Run",
            r"Microsoft\Windows\CurrentVersion\SharedDlls",
            r"Microsoft\Windows\CurrentVersion\Installer",
            r"Microsoft\Windows NT\CurrentVersion\Drivers32",
        ] {
            let full = format!(r"\REGISTRY\MACHINE\SOFTWARE\{path}").encode_utf16().collect::<Vec<_>>();
            let other = view::narrow(&full);
            let a = registry.open(None, &full, 0)?;
            let b = registry.open(None, other.as_deref().unwrap_or(&full), 0)?;
            assert_eq!(std::sync::Arc::ptr_eq(&a, &b), path == r"Classes\Installer", "{path}");
            assert_eq!(b.path(), other.unwrap_or(full));
        }
        Ok(())
    }

    #[test]
    fn proxy_keys_are_empty() -> Result<(), crate::Status> {
        let r = placed();
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let key = r.open(
            None,
            &wide(r"\Registry\User\S-1-5-21-1\Software\Microsoft\Windows\CurrentVersion\Internet Settings"),
            0,
        )?;
        r.open(Some(&key), &wide("Connections"), 0)?;
        assert!(!key.has_proxy_settings());
        Ok(())
    }

    fn placed_with_shell(powershell: bool) -> Registry {
        placed_with_scripts(powershell, &[])
    }

    fn placed_with_scripts(powershell: bool, scripts: &[Step]) -> Registry {
        let machine = Machine { processors: 3, physical_pages: 1 << 20, signature: 0x906EA };
        let facts = Facts {
            machine: &machine,
            vendor: "GenuineIntel",
            processor: "Some CPU @ 2.40GHz",
            mhz: 2400,
            computer: COMPUTER,
            guid: GUID,
            mono: true,
            gecko: Some("2.47.4"),
            powershell,
        };
        let mut tree = crate::registrar::Tree::new("S-1-5-21-1");
        let (system, file_types) = separate_file_types(steps(&facts));
        tree.register(&system);
        tree.register(scripts);
        tree.register(&file_types);
        let registry = Registry::new("S-1-5-21-1");
        assert!(registry.attach_seed(std::sync::Arc::new(tree.to_bytes()), 0));
        registry
    }

    /// filetypes.c 的 JSFile、.js。脚本先清键再登记引擎，系统补上命令时保留引擎。
    #[test]
    fn script_engine_and_file_verbs_are_both_kept() -> Result<(), String> {
        let script = crate::registrar::parse("HKCR { ForceRemove JSFile { ScriptEngine = s 'JScript' } }")?;
        let registry = placed_with_scripts(false, &script);
        let value =
            |path: &str, name: &str| read(&registry, &format!(r"\Registry\Machine\Software\Classes\{path}"), name);
        assert_eq!(value(r"JSFile\ScriptEngine", ""), Some((1, "JScript".into())));
        assert_eq!(value(".js", "Content Type"), Some((1, "application/javascript".into())));
        assert_eq!(
            value(r"JSFile\shell\Open\command", ""),
            Some((1, r#"C:\Windows\System32\WScript.exe "%1" %*"#.into()))
        );
        Ok(())
    }

    /// 种类和内容（字是去掉结尾 0 的，数写成十六进制）
    fn read(registry: &Registry, path: &str, name: &str) -> Option<(u32, String)> {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let key = registry.open(None, &wide(path), 0).ok()?;
        // KEY_VALUE_PARTIAL_INFORMATION：序号、种类、多长、内容
        let bytes = key.query_value(&wide(name), 2).ok()?.bytes;
        let kind = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let data = &bytes[12..12 + u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize];
        Some((
            kind,
            match kind {
                1 | 2 => {
                    let units: Vec<u16> = data.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                    let (last, text) = units.split_last().unwrap();
                    assert_eq!(*last, 0, "字要带结尾的 0：{name}");
                    String::from_utf16(text).unwrap()
                }
                4 => format!("{:x}", u32::from_le_bytes(data.try_into().unwrap())),
                _ => data.iter().map(|b| format!("{b:02x}")).collect(),
            },
        ))
    }

    /// wowmark.c 用 CurrentControlSet 打开，第 3 类给出的全名应当能原样再开，往下建也在同一处。
    #[test]
    fn control_set_name_opens_the_same_key() -> Result<(), crate::Status> {
        use crate::registry::{KEY_NAME_INFORMATION, REG_CREATED_NEW_KEY, REG_OPENED_EXISTING_KEY};
        use std::sync::Arc;
        let r = placed();
        let wide = |name: &str| name.encode_utf16().collect::<Vec<_>>();
        let system = r.open(None, &wide(r"\Registry\Machine\System"), 0)?;
        let current = r.open(Some(&system), &wide(r"currentCONTROLset\\"), 0)?;
        let probe = wide("KeainieProbe");
        let (child, how) = r.create(Some(&current), &probe, &[], 0, 0)?;
        assert_eq!(how, REG_CREATED_NEW_KEY);
        for (key, row, start) in
            [(&current, "Mark/system_low_none", "0 "), (&child, "Mark/made_system_low_next", "0 how=1 ")]
        {
            let answer = key.query_key(KEY_NAME_INFORMATION)?;
            for sheet in [
                include_str!("../../../../tools/nt-answers/wowmark/windows-2025.tsv"),
                include_str!("../../../../tools/nt-answers/wowmark32/windows-2025.tsv"),
            ] {
                let prefix = format!("{row}\t{start}");
                let full =
                    sheet.lines().find_map(|s| s.strip_prefix(&prefix)).ok_or(crate::Status::INVALID_PARAMETER)?;
                let path = wide(full);
                let data: Vec<_> = path.iter().copied().flat_map(u16::to_le_bytes).collect();
                assert_eq!(answer.fixed, 4);
                assert_eq!(answer.bytes[..4], (data.len() as u32).to_le_bytes());
                assert_eq!(answer.bytes[4..], data, "{row}");
                assert!(Arc::ptr_eq(key, &r.open(None, &path, 0)?));
            }
        }
        let (again, how) = r.create(Some(&system), &wide(r"controlset001\\KeainieProbe"), &[], 0, 0)?;
        assert_eq!(how, REG_OPENED_EXISTING_KEY);
        assert!(Arc::ptr_eq(&child, &again));
        r.delete(&again)?;
        assert_eq!(r.open(Some(&current), &probe, 0).unwrap_err(), crate::Status::OBJECT_NAME_NOT_FOUND);
        Ok(())
    }

    /// ADR 0318：时区、重启待办仍按原路径认。按编号找也要读到种子里的同一份值。
    #[test]
    fn control_set_opens_seeded_settings() -> Result<(), crate::Status> {
        let r = placed();
        for name in [ZONE, crate::reboot::KEY] {
            let numbered = name.replace("CurrentControlSet", "ControlSet001");
            let key = r.open(None, &numbered.encode_utf16().collect::<Vec<_>>(), 0)?;
            assert!(key.is_at(name));
        }
        let path = r"\Registry\Machine\System\ControlSet001\Services\Tcpip\Parameters";
        assert_eq!(read(&r, path, "Hostname"), Some((1, COMPUTER.into())));
        Ok(())
    }

    #[test]
    fn what_differs_between_machines_comes_from_this_one() {
        let registry = placed();
        let services = r"\Registry\Machine\System\CurrentControlSet\Services";
        let control = r"\Registry\Machine\System\CurrentControlSet\Control";
        let hardware = r"\Registry\Machine\Hardware\Description\System";
        let person = r"\Registry\User\S-1-5-21-1";
        let all: &[(String, &str, u32, &str)] = &[
            (format!(r"{control}\ComputerName\ActiveComputerName"), "ComputerName", 1, COMPUTER),
            (format!(r"{services}\Tcpip\Parameters"), "Hostname", 1, COMPUTER),
            (r"\Registry\Machine\Software\Microsoft\Cryptography".into(), "MachineGuid", 1, GUID),
            (format!(r"{hardware}\CentralProcessor\2"), "ProcessorNameString", 1, "Some CPU @ 2.40GHz"),
            (format!(r"{hardware}\CentralProcessor\2"), "~MHz", 4, "960"),
            (format!(r"{hardware}\CentralProcessor\0"), "Identifier", 1, "Intel64 Family 6 Model 158 Stepping 10"),
            (format!(r"{control}\Session Manager\Environment"), "NUMBER_OF_PROCESSORS", 1, "3"),
            (format!(r"{control}\Session Manager\Environment"), "TEMP", 2, r"%SystemRoot%\TEMP"),
            (format!(r"{person}\Volatile Environment"), "LOGONSERVER", 1, r"\\DESKTOP-K4E1N2E"),
            (format!(r"{person}\Volatile Environment"), "USERPROFILE", 1, r"C:\Users\Keainie"),
            (
                format!(r"{person}\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders"),
                "Personal",
                1,
                r"C:\Users\Keainie\Documents",
            ),
        ];
        for (path, name, kind, want) in all {
            assert_eq!(read(&registry, path, name), Some((*kind, want.to_string())), "{path} {name}");
        }
        // 三个处理器就是三把，数字接着
        assert_eq!(read(&registry, &format!(r"{hardware}\CentralProcessor\3"), "~MHz"), None);
        // 时区那把在、是空的
        assert!(registry.open(None, &ZONE.encode_utf16().collect::<Vec<_>>(), 0).is_ok());
    }

    /// 花括号里的名字都认得、都换掉了（内容里剩下的花括号只有 GUID）
    #[test]
    fn nothing_is_left_unfilled() {
        let machine = Machine { processors: 1, physical_pages: 1, signature: 0 };
        let facts = Facts {
            machine: &machine,
            vendor: "AuthenticAMD",
            processor: "P",
            mhz: 0,
            computer: "C",
            guid: GUID,
            mono: true,
            gecko: Some("2.0"),
            powershell: false,
        };
        for step in steps(&facts) {
            if let Step::Value { name, data: Data::Text(text) | Data::Expand(text), .. } = step {
                let left =
                    text.split('{').skip(1).all(|rest| rest.split('}').next().is_some_and(|in_| in_.len() == 36));
                assert!(left, "{name}：{text}");
            }
        }
    }

    /// 开快捷方式、程序、批处理要的：扩展名说得出是哪一类，这一类说得出怎么开
    /// （`tools/nt-answers/filetypes.c` 问真 Windows 的）
    #[test]
    fn the_file_types_programs_open_are_registered() {
        let registry = placed();
        let read =
            |path: &str, name: &str| read(&registry, &format!(r"\Registry\Machine\Software\Classes\{path}"), name);
        let text = |text: &str| Some((1, text.to_string()));
        assert_eq!(read(".lnk", ""), text("lnkfile"));
        let link = "{00021401-0000-0000-C000-000000000046}";
        assert_eq!(read(r"lnkfile\CLSID", ""), text(link));
        assert_eq!(read(&format!(r"lnkfile\shellex\ContextMenuHandlers\{link}"), ""), text(""));
        assert_eq!(read("lnkfile", "NeverShowExt"), text(""));
        assert_eq!(read(r"exefile\shell\open\command", ""), text(r#""%1" %*"#));
        assert_eq!(read("exefile", "EditFlags"), Some((3, "38070000".into())));
        let msi = r#""%SystemRoot%\System32\msiexec.exe" /i "%1" %*"#;
        assert_eq!(read(r"Msi.Package\shell\Open\command", ""), Some((2, msi.into())));
        // 每个扩展名说的那一类都在
        let there = |class: &str| crate::file_types::CLASSES.iter().any(|(path, _)| *path == class);
        for (path, cells) in crate::file_types::CLASSES {
            if let (true, Some(("", Text(class)))) = (path.starts_with('.'), cells.first()) {
                assert!(there(class), "{path} 说是 {class}");
            }
        }
    }

    #[test]
    fn powershell_is_in_both_views_only_when_mounted() {
        let key = r"\Registry\Machine\SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        let original = r"%SystemRoot%\system32;%SystemRoot%;%SystemRoot%\System32\Wbem;%SYSTEMROOT%\System32\WindowsPowerShell\v1.0\;%SYSTEMROOT%\System32\OpenSSH\";
        for mounted in [false, true] {
            let registry = placed_with_shell(mounted);
            let tail = if mounted { r";C:\Program Files\PowerShell\7\" } else { "" };
            assert_eq!(read(&registry, key, "Path"), Some((2, format!("{original}{tail}"))));
            for view in ["", r"Wow6432Node\"] {
                let app =
                    format!(r"\Registry\Machine\SOFTWARE\{view}Microsoft\Windows\CurrentVersion\App Paths\pwsh.exe");
                assert_eq!(
                    read(&registry, &app, ""),
                    mounted.then(|| (1, r"C:\Program Files\PowerShell\7\pwsh.exe".into()))
                );
            }
        }
    }

    /// 装软件的程序怎么认 .NET 装没装（文档「How to determine which .NET Framework versions are installed」），两种位数各看各的
    /// （`tools/nt-answers/dotnet.c`）；运行时没带 Mono、Gecko 的一把都没有
    #[test]
    fn dotnet_is_said_to_be_there_only_when_the_runtime_carries_it() {
        let registry = placed();
        let (wide, low) = (r"\Registry\Machine\Software", r"\Registry\Machine\Software\WOW6432Node");
        let full = r"Microsoft\NET Framework Setup\NDP\v4\Full";
        for (side, folder) in [(wide, "Framework64"), (low, "Framework")] {
            let read = |path: &str, name: &str| read(&registry, &format!(r"{side}\{path}"), name);
            assert_eq!(read(full, "Release"), Some((4, "80ff4".into())), "{side}");
            let path = format!(r"C:\Windows\Microsoft.NET\{folder}\v4.0.30319\");
            assert_eq!(read(full, "InstallPath"), Some((1, path)));
            let root = format!(r"C:\Windows\Microsoft.NET\{folder}\");
            assert_eq!(read(r"Microsoft\.NETFramework", "InstallRoot"), Some((1, root)));
            assert_eq!(read(r"Microsoft\.NETFramework", "Enable64Bit").is_some(), side == wide);
            // 32 位程序说的 system32 会换成 syswow64，两边写的是同一句
            let gecko = r"C:\windows\system32\gecko\2.47.4\wine_gecko";
            assert_eq!(read(r"Wine\MSHTML\2.47.4", "GeckoPath"), Some((1, gecko.into())));
        }
        let machine = Machine { processors: 1, physical_pages: 1, signature: 0 };
        let facts = Facts {
            machine: &machine,
            vendor: "V",
            processor: "P",
            mhz: 0,
            computer: "C",
            guid: GUID,
            mono: false,
            gecko: None,
            powershell: false,
        };
        let said = format!("{:?}", steps(&facts));
        assert!(!said.contains("NET Framework Setup") && !said.contains("MSHTML") && !said.contains(".NETFramework"));
    }

    /// 文件夹是登记着的那些，那句「别用这把键」不是文件夹
    #[test]
    fn the_registered_folders_are_the_ones_to_make() {
        let machine = Machine { processors: 1, physical_pages: 1, signature: 0 };
        let facts = Facts {
            machine: &machine,
            vendor: "V",
            processor: "P",
            mhz: 0,
            computer: "C",
            guid: GUID,
            mono: true,
            gecko: Some("2.0"),
            powershell: false,
        };
        let folders = folders(&steps(&facts));
        for want in [
            r"Users\Keainie\Favorites",
            r"Users\Keainie\Downloads",
            r"Users\Keainie\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup",
            r"Users\Public\Desktop",
            r"ProgramData\Microsoft\Windows\Templates",
            r"Program Files\Common Files",
            r"Program Files (x86)\Common Files",
        ] {
            assert!(folders.iter().any(|f| f == want), "{want}");
        }
        let known = ["Users", "ProgramData", "Program Files", "Program Files (x86)"];
        assert!(folders.iter().all(|f| known.contains(&f.split('\\').next().unwrap())));
    }

    /// 版本要和程序问 ntdll 得来的一样：登记项里是几，它就答几
    #[test]
    fn the_version_is_the_one_the_runtime_answers() {
        let registry = placed();
        let key = r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion";
        assert_eq!(read(&registry, key, "CurrentBuildNumber"), Some((1, "19045".into())));
        assert_eq!(read(&registry, key, "CurrentMajorVersionNumber"), Some((4, "a".into())));
        assert_eq!(read(&registry, &format!(r"{key}\AeDebug"), "Debugger"), Some((1, "-".into())));
    }

    /// 真 Windows 2025 换了三个时区以后那把键里的样子
    #[test]
    fn the_time_zone_is_written_as_windows_writes_it() {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let berlin = Zone {
            bias: -60,
            daylight: Some(crate::zone::Daylight {
                bias: -60,
                starts: Rule { month: 3, week: 5, weekday: 0, hour: 2, minute: 0 },
                ends: Rule { month: 10, week: 5, weekday: 0, hour: 3, minute: 0 },
            }),
            in_daylight: false,
            key: "W. Europe Standard Time",
        };
        let find = |zone_: &Zone, name: &str| {
            let all = zone(zone_, ("@tzres.dll,-322", "@tzres.dll,-321"));
            all.iter().find(|(n, ..)| *n == name).map(|(_, kind, data)| (*kind, hex(data))).unwrap()
        };
        assert_eq!(find(&berlin, "Bias"), (4, "c4ffffff".into()));
        assert_eq!(find(&berlin, "DaylightBias"), (4, "c4ffffff".into()));
        assert_eq!(find(&berlin, "DaylightStart"), (3, "00000300050002000000000000000000".into()));
        assert_eq!(find(&berlin, "StandardStart"), (3, "00000a00050003000000000000000000".into()));
        let china = Zone { bias: -480, daylight: None, in_daylight: false, key: "China Standard Time" };
        assert_eq!(find(&china, "Bias"), (4, "20feffff".into()));
        assert_eq!(find(&china, "DaylightBias"), (4, "00000000".into()));
        assert_eq!(find(&china, "DaylightStart"), (3, "0".repeat(32)));
    }

    #[test]
    fn the_machine_guid_is_random_but_well_formed() {
        assert_eq!(machine_guid([0xff; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(machine_guid([0; 16]), "00000000-0000-4000-8000-000000000000");
        assert!(valid_machine_guid(GUID));
        for bad in ["", "0a1b2c3d-0000-4000-8000-0123456789aB", "0a1b2c3d00004000-8000-0123456789ab-0", &GUID[1..]] {
            assert!(!valid_machine_guid(bad), "{bad}");
        }
    }
}
