// SPDX-License-Identifier: LGPL-2.1-or-later
//! 程序启动时拿到的东西：命令行、环境变量、当前文件夹、标准输入输出。只有 64 位。
//!
//! 位置的依据：文档「PEB structure」「RTL_USER_PROCESS_PARAMETERS structure」，文档没写的照真 Windows 的答案
//! （tools/nt-answers/start，题目名写成「start/题」）。

use crate::handles::Handle;

const ALLOCATED: usize = 0x00;
const USED: usize = 0x04;
const FLAGS: usize = 0x08;
const STANDARD_INPUT: usize = 0x20;
const STANDARD_OUTPUT: usize = 0x28;
const STANDARD_ERROR: usize = 0x30;
const CURRENT_DIRECTORY: usize = 0x38;
/// 开它的程序用 SetDllDirectory 说过的文件夹：它找库也先看那儿（tools/nt-answers/twenty/dlldir.c），借来的 ntdll 在起动时读
pub const LIBRARIES: usize = 0x50;
const IMAGE_PATH: usize = 0x60;
const COMMAND_LINE: usize = 0x70;
const ENVIRONMENT: usize = 0x80;
/// STARTUPINFO 里的九个数，次序和 STARTUPINFO 里一样（文档「STARTUPINFOW structure」；这几个的位置照 Wine 的 include/winternl.h，
/// 真 Windows 的 `Startup/*_raw` 照这些位置读得到）
pub const STARTUP_NUMBERS: usize = 0x88;
/// 标题、桌面、lpReserved、C 运行库的那一段：四个 UNICODE_STRING 挨着
pub const WINDOW_TITLE: usize = 0xb0;
pub const DESKTOP: usize = 0xc0;
pub const SHELL_INFO: usize = 0xd0;
/// 借来的 shell32、msi 要底座照管理员开一个程序，就在给它的环境变量头一个放这一句（补丁 0019、0030）；底座认了就拿掉，开起来的程序看不到。
/// 真 Windows 上这一步由系统的服务办，没有公开的调用可用；名字以「=」开头的（像 cmd.exe 的「=C:」）程序自己平常不碰
pub const RUN_AS_ADMINISTRATOR: &str = "=Keainie:RunAs=administrator";
/// 借来的 advapi32 的 CreateProcessWithTokenW 放的（补丁 0033），也是在环境变量头一个、认了就拿掉。真 Windows 上由系统的服务替它开，
/// 看的是叫它的程序有没有 SeImpersonatePrivilege，不看令牌的来历（[`crate::token::Token::can_hand_over`]）
pub const WITH_TOKEN: &str = "=Keainie:Start=with token";
pub const RUNTIME_INFO: usize = 0xe0;
const ENVIRONMENT_SIZE: usize = 0x3f0;
/// 固定部分有多大。真 Windows 各版本在后面陆续加过东西；这里和借来的 ntdll.dll 一样大
/// （Wine 公开源码 include/winternl.h 的 RTL_USER_PROCESS_PARAMETERS64）。
const FIXED: usize = 0x410;
/// FLAGS 的最低位：里面的指针已经是真地址（start/flags）
const NORMALIZED: u32 = 1;
/// 当前文件夹留着 260 个字的地方，改的时候不用重新申请（start/current_directory）
const DIRECTORY_ROOM: usize = 260 * 2;

/// 启动参数的两种摆法：64 位的（上面那些位置）、32 位的（[`crate::wow`]；位置照 Wine 的 include/winternl.h 的 RTL_USER_PROCESS_PARAMETERS32，
/// 用它的头文件编了量的）。指针和句柄宽 `pointer` 个字节，别的一样
struct Shape {
    pointer: usize,
    fixed: usize,
    handles: [usize; 3],
    /// 当前文件夹、映像路径、命令行、标题、桌面、lpReserved
    texts: [usize; 6],
    /// [`LIBRARIES`]：没说过的整格是 0
    libraries: usize,
    runtime: usize,
    numbers: usize,
    environment: usize,
    environment_size: usize,
}

const WIDE: Shape = Shape {
    pointer: 8,
    fixed: FIXED,
    handles: [STANDARD_INPUT, STANDARD_OUTPUT, STANDARD_ERROR],
    texts: [CURRENT_DIRECTORY, IMAGE_PATH, COMMAND_LINE, WINDOW_TITLE, DESKTOP, SHELL_INFO],
    libraries: LIBRARIES,
    runtime: RUNTIME_INFO,
    numbers: STARTUP_NUMBERS,
    environment: ENVIRONMENT,
    environment_size: ENVIRONMENT_SIZE,
};

const NARROW: Shape = Shape {
    pointer: 4,
    fixed: 0x2a4,
    handles: [0x18, 0x1c, 0x20],
    texts: [0x24, 0x38, 0x40, 0x70, 0x78, 0x80],
    libraries: 0x30,
    runtime: 0x88,
    numbers: 0x4c,
    environment: 0x48,
    environment_size: 0x290,
};

const PEB_IMAGE_BASE: usize = 0x10;
pub const PEB_PARAMETERS: usize = 0x20;
/// 会话号（文档「PEB structure」有 SessionId；位置照 Wine 的 include/winternl.h，64 位，ADR 0185）。
/// kernelbase 照它找会话的 BaseNamedObjects，ProcessIdToSessionId 问自己时也读它
const PEB_SESSION: usize = 0x2c0;
/// 处理器个数（ADR 0309）。文档「PEB structure」里没写；位置照 Wine 的 include/winternl.h（64 位），真 Windows 实测那里是处理器个数
/// （`Peb/processors`）。Wine 的 cryptbase 照它算要多少随机数，是 0 就一个也取不到
const PEB_PROCESSORS: usize = 0xb8;
/// API 集合表放在哪（ADR 0165）。PEB 里这一项的位置照 Wine 的 ntdll.dll（Wine 的 include/winternl.h，64 位）
pub const PEB_API_SET_MAP: usize = 0x68;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// 长度只有 16 位。命令行连结尾的 0 最多 32767 个字（文档「CreateProcessW」）
    TooLong,
    /// 里面有 0：放进去会被当成结尾，后面的就丢了
    ZeroInside,
}

/// 开它的那一方在 STARTUPINFO 里填的，原样到程序手上（GetStartupInfo）：标志里没说用的数也带着，标志本身一位不少
/// （真 Windows 的 `Startup/no_flags`、`odd_flags`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Startup {
    /// dwX、dwY、dwXSize、dwYSize、dwXCountChars、dwYCountChars、dwFillAttribute、dwFlags、wShowWindow
    pub numbers: [u32; 9],
    /// 没填的是程序的路径，填了空的就是空的（`Startup/none`、`empty_title`）
    pub title: String,
    /// 没填的是开它的程序的那一串（`Startup/none`）
    pub desktop: String,
    pub shell: String,
    /// [`LIBRARIES`]，没说过的是空的
    pub libraries: String,
    /// 给 C 运行库的：msvcrt、libuv 在里面放文件描述符。多长都行，单数个字节也行（`Startup/blob_*`）
    pub runtime: Vec<u8>,
}

impl Startup {
    /// 没有别的 Windows 程序开它、底座自己开的第一个程序：和什么都没填一样（`Startup/none`）
    pub fn of_the_first(image: &str) -> Startup {
        Startup { title: image.to_string(), desktop: r"winsta0\default".to_string(), ..Startup::default() }
    }

    /// 标志里说了显示方式照给的（STARTF_USESHOWWINDOW，文档「STARTUPINFOW structure」）
    pub fn told_show(&self) -> Option<u32> {
        const STARTF_USESHOWWINDOW: u32 = 1;
        (self.numbers[7] & STARTF_USESHOWWINDOW != 0).then_some(self.numbers[8] & 0xffff)
    }

    /// 标志里说了三个标准句柄照给的（STARTF_USESTDHANDLES，文档「STARTUPINFOW structure」）
    pub fn told_standard_handles(&self) -> bool {
        const STARTF_USESTDHANDLES: u32 = 0x100;
        self.numbers[7] & STARTF_USESTDHANDLES != 0
    }
}

/// 启动一个程序要告诉它的。路径都是 Windows 的写法。
#[derive(Debug, Clone, Copy)]
pub struct Start<'a> {
    pub image: &'a str,
    /// 带最后的反斜杠
    pub directory: &'a str,
    pub command_line: &'a str,
    /// 每条是「名字=值」，照给的顺序放（start/environment）
    pub environment: &'a [String],
    pub input: Handle,
    pub output: Handle,
    pub error: Handle,
    pub startup: &'a Startup,
}

impl Start<'_> {
    /// 摆成程序看到的样子，里面的指针按放在 `base` 来写。多大和 `base` 无关。
    pub fn lay_out(&self, base: u64) -> Result<Vec<u8>, Error> {
        self.lay_out_as(&WIDE, base)
    }

    /// 同 [`Start::lay_out`]，32 位程序看到的那一份
    pub fn lay_out_32(&self, base: u32) -> Result<Vec<u8>, Error> {
        self.lay_out_as(&NARROW, base.into())
    }

    fn lay_out_as(&self, shape: &Shape, base: u64) -> Result<Vec<u8>, Error> {
        let pointer = shape.pointer;
        let mut block = vec![0; shape.fixed.next_multiple_of(8)];
        for (at, handle) in shape.handles.into_iter().zip([self.input, self.output, self.error]) {
            put(&mut block, at, &handle.to_le_bytes()[..pointer]);
        }
        for (i, number) in self.startup.numbers.iter().enumerate() {
            put(&mut block, shape.numbers + i * 4, &number.to_le_bytes());
        }
        let libraries = &*self.startup.libraries;
        let texts = [
            (self.directory, DIRECTORY_ROOM),
            (self.image, 0),
            (self.command_line, 0),
            (&*self.startup.title, 0),
            (&self.startup.desktop, 0),
            (&self.startup.shell, 0),
        ];
        let more = (!libraries.is_empty()).then_some((shape.libraries, (libraries, 0)));
        for (at, (text, room)) in shape.texts.into_iter().zip(texts).chain(more) {
            let text = wide(text)?;
            // UNICODE_STRING：长度、能放多少（都是字节数，长度不算结尾的 0），再是地址（64 位的先隔 4 个字节）
            let length = u16::try_from(text.len() - 2).map_err(|_| Error::TooLong)?;
            let whole = u16::try_from(text.len().max(room)).map_err(|_| Error::TooLong)?;
            let start = block.len();
            put(&mut block, at, &length.to_le_bytes());
            put(&mut block, at + 2, &whole.to_le_bytes());
            put(&mut block, at + pointer, &(base + start as u64).to_le_bytes()[..pointer]);
            block.extend(&text);
            block.resize(start + usize::from(whole).next_multiple_of(8), 0);
        }
        // 这一段不是字：两个长度一样，没有的话三格都是 0（`Startup/blob_*_raw`、`none_raw`）
        if !self.startup.runtime.is_empty() {
            let runtime = &self.startup.runtime;
            let length = u16::try_from(runtime.len()).map_err(|_| Error::TooLong)?;
            let start = block.len();
            put(&mut block, shape.runtime, &length.to_le_bytes());
            put(&mut block, shape.runtime + 2, &length.to_le_bytes());
            put(&mut block, shape.runtime + pointer, &(base + start as u64).to_le_bytes()[..pointer]);
            block.extend(runtime);
            block.resize(block.len().next_multiple_of(8), 0);
        }
        let start = block.len();
        for one in self.environment {
            block.extend(wide(one)?);
        }
        // 一条都没有时也是两个 0（文档「GetEnvironmentStringsW」：整块以两个 0 结尾）
        block.extend([0; 2]);
        if self.environment.is_empty() {
            block.extend([0; 2]);
        }
        let size = (block.len() - start) as u64;
        put(&mut block, shape.environment, &(base + start as u64).to_le_bytes()[..pointer]);
        put(&mut block, shape.environment_size, &size.to_le_bytes()[..pointer]);

        block.resize(block.len().next_multiple_of(8), 0);
        let whole = u32::try_from(block.len()).map_err(|_| Error::TooLong)?;
        put(&mut block, ALLOCATED, &whole.to_le_bytes());
        put(&mut block, USED, &whole.to_le_bytes());
        put(&mut block, FLAGS, &NORMALIZED.to_le_bytes());
        Ok(block)
    }
}

/// 在进程数据块里写上主程序放在哪、启动参数放在哪、会话号。
pub fn fill_peb(peb: &mut [u8], image_base: u64, parameters: u64, processors: u32) {
    put(peb, PEB_IMAGE_BASE, &image_base.to_le_bytes());
    put(peb, PEB_PROCESSORS, &processors.to_le_bytes());
    put(peb, PEB_PARAMETERS, &parameters.to_le_bytes());
    put(peb, PEB_SESSION, &crate::names::SESSION.to_le_bytes());
}

fn put(block: &mut [u8], at: usize, bytes: &[u8]) {
    block[at..at + bytes.len()].copy_from_slice(bytes);
}

/// UTF-16，带结尾的 0。
fn wide(text: &str) -> Result<Vec<u8>, Error> {
    if text.contains('\0') {
        return Err(Error::ZeroInside);
    }
    Ok(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect())
}

/// Mac 上的路径换成 Windows 的写法：整块磁盘算 Z 盘，和 Wine 的习惯一样。`path` 要是从 / 开始的。
///
/// 名字里有 Windows 不许用的字时返回 None（文档「Naming Files, Paths, and Namespaces」）：照抄过去，程序会当成别的路径。
pub fn windows_path(path: &str) -> Option<String> {
    windows_path_in(path, None)
}

/// 同 [`windows_path`]，`drive_c` 是 C 盘对的 Mac 文件夹：在它里面的写成 `C:\…`（ADR 0241）。和 Wine 一样挑最深的那个盘：
/// 在 C 盘里跑的程序，当前文件夹是 `C:\…`，`/dev/null` 这种写法找的是 `C:\dev\null`，不会碰到 Mac 自己的。
pub fn windows_path_in(path: &str, drive_c: Option<&str>) -> Option<String> {
    let forbidden = |c: char| c < ' ' || r#"<>:"\|?*"#.contains(c);
    if !path.starts_with('/') || path.contains(forbidden) {
        return None;
    }
    let in_c = drive_c.map(|c| c.trim_end_matches('/')).filter(|c| !c.is_empty()).and_then(|c| {
        let rest = path.strip_prefix(c)?;
        (rest.is_empty() || rest.starts_with('/')).then_some(rest)
    });
    Some(match in_c {
        Some("") => r"C:\".to_string(),
        Some(rest) => format!("C:{}", rest.replace('/', r"\")),
        None => format!("Z:{}", path.replace('/', r"\")),
    })
}

/// 把一个个参数拼成一行命令行，程序那边拆开以后和原来一样。
///
/// 规则见文档「Parsing C command-line arguments」「CommandLineToArgvW」：有空白或者是空的要加引号；
/// 反斜杠只有后面紧跟引号时才要写成两个。第一个（程序自己的名字）拆的时候不认反斜杠，所以只加引号；
/// 它里面不能有引号，Windows 的文件名本来也不许。
///
/// 和用户双击一样写（真机的 twenty/launchline.c）：程序自己的名字不管有没有空格都加引号，没有参数的后面也有一个空格。
/// 有的程序拿自己路径的长度加 2 去找参数从哪开始，没有引号就越界。
pub fn command_line(program: &str, arguments: &[String]) -> String {
    let mut line = format!("\"{program}\"");
    if arguments.is_empty() {
        line.push(' ');
    }
    for argument in arguments {
        line.push(' ');
        if !argument.is_empty() && !argument.contains([' ', '\t', '\n', '\u{b}', '"']) {
            line.push_str(argument);
            continue;
        }
        line.push('"');
        let mut slashes = 0;
        for c in argument.chars() {
            match c {
                '\\' => slashes += 1,
                // 引号前面的反斜杠都要写两遍，再多一个给引号自己
                '"' => line.extend(std::iter::repeat_n('\\', slashes + 1)),
                _ => {}
            }
            if c != '\\' {
                slashes = 0;
            }
            line.push(c);
        }
        line.extend(std::iter::repeat_n('\\', slashes));
        line.push('"');
    }
    line
}

/// 底座从 Mac 这边开的第一个进程用的用户名（ADR 0215）：固定的，不用 Mac 的登录名
pub const USER: &str = "Keainie";
/// 借来的 dll 从这个变量知道用户名（[`default_environment`]）
const USER_VARIABLE: &str = "KEAINIE_USERNAME";

/// 开子进程的人给的环境变量里没有 [`USER_VARIABLE`] 时补上。只给几条、一条都不给的不少（Node、Python 的 `env`、
/// CreateEnvironmentBlock，服务管理器开服务也是）；真 Windows 上用户名、用户的文件夹不看环境变量，照样答得对（bareenv.c）
pub fn with_user(mut environment: Vec<String>) -> Vec<String> {
    let named = |one: &String| one.split_once('=').is_some_and(|(name, _)| name.eq_ignore_ascii_case(USER_VARIABLE));
    if !environment.iter().any(named) {
        environment.push(format!("{USER_VARIABLE}={USER}"));
    }
    environment
}

/// 电脑名（ADR 0215「后来」）：每个环境第一次起时生成一次，之后不变；不用 Mac 的电脑名，大家也不同名（局域网里按电脑名认机器的不撞）。
/// 照新装的 Windows 常见的样子：`DESKTOP-` 加 7 个大写字母或数字，一共 15 个字（NetBIOS 名字最多 15 个）。
pub fn computer_name(random: [u8; 7]) -> String {
    const LETTERS: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let tail: String = random.iter().map(|b| LETTERS[usize::from(*b) % LETTERS.len()] as char).collect();
    format!("DESKTOP-{tail}")
}

/// 存下来的电脑名还能不能用：1 到 15 个字，只有大写字母、数字、连字符，不以连字符开头，不全是数字
pub fn valid_computer_name(name: &str) -> bool {
    (1..=15).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.bytes().all(|b| b.is_ascii_digit())
}

/// 第一个进程的起始环境（ADR 0215）：照第四十四批量到的真 Windows 默认环境（`CreateEnvironmentBlock`，不继承当前进程的）。
/// 处理器那几项照 `machine`，和底座在 `SystemBasicInformation`、`GetSystemInfo` 里报的对得上；`vendor` 是 CPUID 第 0 叶的厂商名；
/// `computer` 是这个环境的电脑名（[`computer_name`]），本机账户的 `USERDOMAIN` 也是它。
pub fn default_environment(machine: &crate::info::Machine, vendor: &str, computer: &str) -> Vec<String> {
    let profile = format!(r"C:\Users\{USER}");
    let local = format!(r"{profile}\AppData\Local");
    let temp = format!(r"{local}\Temp");
    let revision = machine.revision();
    // 厂商的叫法没有问真 Windows，照 Wine 当线索（ADR 0215）
    let family = if vendor == "GenuineIntel" { "Intel64" } else { "AMD64" };
    let identifier =
        format!("{family} Family {} Model {} Stepping {}, {vendor}", machine.level(), revision >> 8, revision & 0xff);
    [
        ("ALLUSERSPROFILE", r"C:\ProgramData".to_string()),
        ("APPDATA", format!(r"{profile}\AppData\Roaming")),
        ("CommonProgramFiles", r"C:\Program Files\Common Files".into()),
        ("CommonProgramFiles(x86)", r"C:\Program Files (x86)\Common Files".into()),
        ("CommonProgramW6432", r"C:\Program Files\Common Files".into()),
        ("COMPUTERNAME", computer.into()),
        ("ComSpec", r"C:\Windows\system32\cmd.exe".into()),
        ("DriverData", r"C:\Windows\System32\Drivers\DriverData".into()),
        ("HOMEDRIVE", "C:".into()),
        ("HOMEPATH", format!(r"\Users\{USER}")),
        ("LOCALAPPDATA", local.clone()),
        ("NUMBER_OF_PROCESSORS", machine.processors.to_string()),
        ("OS", "Windows_NT".into()),
        (
            "PATH",
            r"C:\Windows\system32;C:\Windows;C:\Windows\System32\Wbem;C:\Windows\System32\WindowsPowerShell\v1.0\;C:\Windows\System32\OpenSSH\"
                .into(),
        ),
        ("PATHEXT", ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC".into()),
        ("PROCESSOR_ARCHITECTURE", "AMD64".into()),
        ("PROCESSOR_IDENTIFIER", identifier),
        ("PROCESSOR_LEVEL", machine.level().to_string()),
        ("PROCESSOR_REVISION", format!("{revision:04x}")),
        ("ProgramData", r"C:\ProgramData".into()),
        ("ProgramFiles", r"C:\Program Files".into()),
        ("ProgramFiles(x86)", r"C:\Program Files (x86)".into()),
        ("ProgramW6432", r"C:\Program Files".into()),
        ("PSModulePath", r"C:\Program Files\WindowsPowerShell\Modules;C:\Windows\system32\WindowsPowerShell\v1.0\Modules".into()),
        ("PUBLIC", r"C:\Users\Public".into()),
        ("SystemDrive", "C:".into()),
        ("SystemRoot", r"C:\Windows".into()),
        ("TEMP", temp.clone()),
        ("TMP", temp),
        ("USERDOMAIN", computer.into()),
        ("USERNAME", USER.into()),
        ("USERPROFILE", profile),
        // 不是 Windows 的：运行时问用户名用它（我们自己的 Wine 补丁 patches/wine/0005，主线每个环境都设；ADR 0257）。
        // 没有它 advapi32 的 GetUserNameW 答 CrossOver 写死的 crossover，shell32 照用户名拼用户文件夹，
        // SHGetFolderPathW(CSIDL_APPDATA) 答 C:\users\crossover\…、文件夹不在答 0x80070002，游戏存不了档
        (USER_VARIABLE, USER.into()),
        ("windir", r"C:\Windows".into()),
    ]
    .into_iter()
    .map(|(name, value)| format!("{name}={value}"))
    .collect()
}

/// 起始环境里认人的那几个：摆机器的那一份时还没有它们（envblock 的 `NIE_PERSON`），摆完再放上。`TEMP`、`TMP` 不在里面：
/// 用户自己那一把里没写就是机器的（同一行）
const PERSONAL: [&str; 9] = [
    "APPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "LOGONSERVER",
    "USERDOMAIN",
    "USERDOMAIN_ROAMINGPROFILE",
    "USERNAME",
    "USERPROFILE",
];

/// 登记项里的环境变量：名字、种类（REG_SZ、REG_EXPAND_SZ）、内容，照登记项里的次序
pub type Variables = [(String, u32, String)];

/// 装上软件以后新开的程序的环境：安装包把自己的文件夹加进 `PATH`、写自己的变量，写的都是登记项
/// （文档「Environment Variables」）。从 [`default_environment`] 起，先摆机器的（`HKLM\SYSTEM\CurrentControlSet\Control\Session
/// Manager\Environment`），再用户的（`HKCU\Environment`），再这次登录的（`HKCU\Volatile Environment`）。
///
/// 规矩照真 Windows 2025 的 `CreateEnvironmentBlock`（`tools/nt-answers/chromium/envblock.windows-2025.txt`）：每一把先摆 REG_SZ 的、
/// 原样；再摆 REG_EXPAND_SZ 的，照次序一个个展开，只展开一遍，还没有的名字原样留着；后来的盖掉先来的，名字照先来的写法；
/// 后来的写成空的就是不要了；`Path`、`LIBPATH`、`OS2LIBPATH` 不盖，用分号接在后面。最后按名字排。
pub fn environment_with(
    start: Vec<String>,
    machine: &Variables,
    user: &Variables,
    volatile: &Variables,
) -> Vec<String> {
    let split = |line: String| line.split_once('=').map(|(name, value)| (name.to_string(), value.to_string()));
    let personal = |name: &str| PERSONAL.iter().any(|p| p.eq_ignore_ascii_case(name));
    let (person, mut all): (Vec<_>, Vec<_>) = start.into_iter().filter_map(split).partition(|(name, _)| personal(name));
    lay_variables(&mut all, machine, false);
    // 机器那一份里也写着 USERNAME（SYSTEM），认人的盖过它
    all.retain(|(name, _)| !person.iter().any(|(p, _)| same_variable(p, name)));
    all.extend(person);
    lay_variables(&mut all, user, true);
    lay_variables(&mut all, volatile, true);
    all.sort_by_cached_key(|(name, _)| name.to_uppercase());
    all.into_iter().map(|(name, value)| format!("{name}={value}")).collect()
}

fn same_variable(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_uppercase() == b.to_uppercase()
}

/// 摆一把键里的。`join`：几个找文件的变量接在后面，不盖掉
fn lay_variables(all: &mut Vec<(String, String)>, from: &Variables, join: bool) {
    const PLAIN: u32 = 1;
    for plain in [true, false] {
        for (name, kind, text) in from.iter().filter(|v| (v.1 == PLAIN) == plain && !v.0.is_empty()) {
            let text = if *kind == PLAIN { text.clone() } else { expanded(text, all) };
            let at = all.iter().position(|(n, _)| same_variable(n, name));
            let joins = join && ["PATH", "LIBPATH", "OS2LIBPATH"].iter().any(|n| n.eq_ignore_ascii_case(name));
            match at {
                Some(at) if text.is_empty() && !joins => drop(all.remove(at)),
                Some(at) if joins && !all[at].1.is_empty() => {
                    if !text.is_empty() {
                        let old = &mut all[at].1;
                        if !old.ends_with(';') {
                            old.push(';');
                        }
                        old.push_str(&text);
                    }
                }
                Some(at) => all[at].1 = text,
                None if text.is_empty() => {}
                None => all.push((name.clone(), text)),
            }
        }
    }
}

/// `%名字%` 换成它的值，没有这个名字的原样留着（文档「ExpandEnvironmentStringsW」）
fn expanded(text: &str, all: &[(String, String)]) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest[1..].find('%').map(|e| e + 1) else { break };
        match all.iter().find(|(name, _)| same_variable(name, &rest[1..end])) {
            Some((_, value)) => {
                out.push_str(value);
                rest = &rest[end + 1..];
            }
            None => {
                out.push_str(&rest[..end]);
                rest = &rest[end..];
            }
        }
    }
    out + rest
}

/// 起始环境里提到的、C: 盘上要先建好的文件夹（ADR 0215），从盘的根算起、用反斜杠分段。
/// 用户文件夹里游戏放存档的那几个也先建好（ADR 0257）：真 Windows 上它们本来就在，`SHGetKnownFolderPath`、`SHGetFolderPathW`
/// 不带「建」的标志问，不在就答 0x80070002（小游戏题的 `folder_*`）。文档「KNOWNFOLDERID」写了默认放在 %USERPROFILE% 下哪一层
pub fn default_folders() -> Vec<String> {
    vec![
        format!(r"Users\{USER}\AppData\Roaming"),
        format!(r"Users\{USER}\AppData\Local\Temp"),
        format!(r"Users\{USER}\AppData\LocalLow"),
        format!(r"Users\{USER}\Documents"),
        format!(r"Users\{USER}\Saved Games"),
        format!(r"Users\{USER}\Desktop"),
        format!(r"Users\{USER}\Pictures"),
        r"Users\Public".into(),
        "ProgramData".into(),
        r"Program Files\Common Files".into(),
        r"Program Files (x86)\Common Files".into(),
    ]
}

/// `system32`、`syswow64` 里程序当它一定在的文件夹：驱动、配置、打印、控件的安装程序往里放东西，不先建
pub fn system_folders() -> Vec<String> {
    [
        r"drivers\etc",
        "config",
        r"spool\drivers\color",
        r"spool\printers",
        "wbem",
        "Tasks",
        "Com",
        "LogFiles",
        "catroot",
        "en-US",
    ]
    .map(String::from)
    .into()
}

/// `system32\drivers\etc` 里的四份文本（sysfiles.c：都在，管理员改得了）。程序读它们认协议和端口的名字，
/// 改 hosts 的程序要它先在。名字和号是公开的（IANA「Protocol Numbers」「Service Name and Port Number Registry」），字自己写
pub const NETWORK_FILES: [(&str, &str); 4] = [
    ("hosts", include_str!("etc/hosts")),
    ("networks", include_str!("etc/networks")),
    ("protocol", include_str!("etc/protocol")),
    ("services", include_str!("etc/services")),
];

/// 不在 system32 里的系统文件：夹子和里头的名字，从盘的根算起（sysfiles.c，Server 2022、2025 一致；wordpad、wmic
/// 是 2022 上有的）。程序照全路径开它们、装 ADO 的先看它在不在。`system` 是 `system32` 或 `syswow64`，`files` 是对应的程序夹
pub fn placed_files(system: &str, files: &str) -> [(String, &'static [&'static str]); 7] {
    [
        (
            format!(r"windows\{system}\wbem"),
            &["wmic.exe", "mofcomp.exe", "wbemprox.dll", "wbemdisp.dll", "wmiutils.dll"],
        ),
        (format!(r"windows\{system}\Speech\Common"), &["sapi.dll"]),
        (format!(r"{files}\Internet Explorer"), &["iexplore.exe"]),
        (format!(r"{files}\Windows Media Player"), &["wmplayer.exe"]),
        (format!(r"{files}\Windows NT\Accessories"), &["wordpad.exe"]),
        (format!(r"{files}\Common Files\System\ado"), &["msado15.dll"]),
        (format!(r"{files}\Common Files\System\Ole DB"), &["oledb32.dll", "msdaps.dll", "msdasql.dll"]),
    ]
}

/// 头一次用时建好、以后程序自己管的文件夹，从盘的根算起（twenty/knownfolders.c，Server 2022、2025 都有）：
/// `C:\Windows` 下面程序会直接往里写或者列的，安装程序放快捷方式的「快速启动」，公用的「下载」。
/// 只列空着也说得通的；system32 里的归挂上去的那个文件夹管，`Microsoft.NET`、`assembly`、`Fonts`、`winsxs` 各有各的来处
pub fn first_folders() -> Vec<String> {
    const WINDOWS: [&str; 13] = [
        "Temp",
        "Cursors",
        "Downloaded Program Files",
        "Help",
        "INF",
        "Installer",
        "Logs",
        "Media",
        "Prefetch",
        "System",
        "Tasks",
        "debug",
        "Web",
    ];
    let mut all: Vec<String> = WINDOWS.iter().map(|name| format!(r"windows\{name}")).collect();
    for (system, files) in [("system32", "Program Files"), ("syswow64", "Program Files (x86)")] {
        all.extend(placed_files(system, files).map(|(folder, _)| folder));
    }
    all.push(r"Users\Public\Downloads".into());
    all.push(format!(r"Users\{USER}\AppData\Roaming\Microsoft\Internet Explorer\Quick Launch"));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照文档的规则拆命令行。
    fn split(line: &str) -> Vec<String> {
        let mut all = Vec::new();
        let mut rest = line.chars().peekable();
        // 第一个：引号成对，反斜杠就是反斜杠
        let (mut first, mut quoted) = (String::new(), false);
        while let Some(c) = rest.next_if(|c| quoted || ![' ', '\t'].contains(c)) {
            if c == '"' {
                quoted = !quoted;
            } else {
                first.push(c);
            }
        }
        all.push(first);
        loop {
            while rest.next_if(|c| [' ', '\t'].contains(c)).is_some() {}
            if rest.peek().is_none() {
                return all;
            }
            let (mut one, mut quoted) = (String::new(), false);
            while let Some(&c) = rest.peek() {
                let mut slashes = 0;
                while rest.next_if_eq(&'\\').is_some() {
                    slashes += 1;
                }
                if rest.peek() == Some(&'"') {
                    one.extend(std::iter::repeat_n('\\', slashes / 2));
                    rest.next();
                    if slashes % 2 == 1 {
                        one.push('"');
                    } else {
                        quoted = !quoted;
                    }
                    continue;
                }
                one.extend(std::iter::repeat_n('\\', slashes));
                if slashes > 0 {
                    continue;
                }
                if !quoted && [' ', '\t'].contains(&c) {
                    break;
                }
                one.push(c);
                rest.next();
            }
            all.push(one);
        }
    }

    #[test]
    fn the_splitter_agrees_with_the_documented_examples() {
        // 文档「Parsing C command-line arguments」的表
        for (line, want) in [
            (r#"x "abc" d e"#, ["abc", "d", "e"]),
            (r#"x a\\b d"e f"g h"#, [r"a\\b", "de fg", "h"]),
            (r#"x a\\\"b c d"#, [r#"a\"b"#, "c", "d"]),
            (r#"x a\\\\"b c" d e"#, [r"a\\b c", "d", "e"]),
        ] {
            assert_eq!(split(line)[1..], want, "{line}");
        }
    }

    #[test]
    fn arguments_survive_the_command_line() {
        let parts = [
            "",
            "a",
            "two words",
            r"C:\a b\",
            r"C:\a\",
            r#"say "hi""#,
            r#"\"#,
            r#"\\""#,
            r#"a\\\"b c\\"#,
            "表 情😀",
            "\t",
            "a\nb",
        ];
        for a in parts {
            for b in parts {
                let given = [a.to_string(), b.to_string()];
                for program in [r"C:\app\x.exe", r"C:\Program Files\x.exe", r"C:\end slash\"] {
                    let line = command_line(program, &given);
                    let got = split(&line);
                    assert_eq!((got[0].as_str(), &got[1..]), (program, &given[..]), "{line}");
                }
            }
        }
    }

    #[test]
    fn peb_says_how_many_processors() {
        let mut peb = [0u8; 0x1000];
        fill_peb(&mut peb, 0x1_4000_0000, 0x2_0000, 6);
        assert_eq!(peb[0xb8..0xbc], 6u32.to_le_bytes());
        assert_eq!(peb[0x10..0x18], 0x1_4000_0000u64.to_le_bytes());
    }

    #[test]
    fn mac_paths_become_windows_paths() {
        assert_eq!(windows_path("/").as_deref(), Some(r"Z:\"));
        let c = Some("/Users/某人/.keainie/base/drive_c");
        assert_eq!(windows_path_in("/Users/某人/.keainie/base/drive_c", c).as_deref(), Some(r"C:\"));
        assert_eq!(windows_path_in("/Users/某人/.keainie/base/drive_c/a b/x.exe", c).as_deref(), Some(r"C:\a b\x.exe"));
        assert_eq!(
            windows_path_in("/Users/某人/.keainie/base/drive_cc/x.exe", c).as_deref(),
            Some(r"Z:\Users\某人\.keainie\base\drive_cc\x.exe")
        );
        assert_eq!(windows_path_in("/tmp/x.exe", c).as_deref(), Some(r"Z:\tmp\x.exe"));
        assert_eq!(windows_path_in("/Users/某人/.keainie/base/drive_c/a|b", c), None);
        assert_eq!(windows_path("/Users/某人/a b.exe").as_deref(), Some(r"Z:\Users\某人\a b.exe"));
        for bad in ["relative", "", r"/a\b", "/a:b", "/a\"b", "/a\nb", "/a?"] {
            assert_eq!(windows_path(bad), None, "{bad}");
        }
    }

    /// 位置和两个长度照真 Windows 的 `Startup/full_raw`、`none_raw`、`empty_title_raw`、`blob_3_raw`
    #[test]
    fn what_the_parent_filled_in_arrives_as_it_is() {
        let empty = Startup::default();
        let start = Start {
            image: "",
            directory: "",
            command_line: "",
            environment: &[],
            input: 0,
            output: 0,
            error: 0,
            startup: &empty,
        };
        let raw = |startup: &Startup| {
            let block = Start { startup, ..start }.lay_out(0).unwrap();
            let u16_at = |at: usize| u16::from_le_bytes([block[at], block[at + 1]]);
            let pointer = |at: usize| u64::from_le_bytes(block[at + 8..at + 16].try_into().unwrap()) as usize;
            let four = [WINDOW_TITLE, DESKTOP, SHELL_INFO, RUNTIME_INFO];
            let shape = four.map(|at| (u16_at(at), u16_at(at + 2), pointer(at) != 0));
            let bytes = four.map(|at| block[pointer(at)..][..usize::from(u16_at(at))].to_vec());
            (block, shape, bytes)
        };
        let full = Startup {
            numbers: [11, 22, 333, 444, 55, 66, 0x1e, 0x9f, 3],
            title: "标题 abc".into(),
            desktop: r"winsta0\default".into(),
            shell: String::new(),
            libraries: String::new(),
            runtime: (0..=254).chain(0..45).collect(),
        };
        let (block, shape, bytes) = raw(&full);
        assert_eq!(shape, [(12, 14, true), (30, 32, true), (0, 2, true), (300, 300, true)]);
        assert_eq!(bytes[3], full.runtime);
        assert_eq!(bytes[0], "标题 abc".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        let numbers: Vec<u32> = block[STARTUP_NUMBERS..WINDOW_TITLE - 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|n| u32::from_le_bytes(*n))
            .collect();
        assert_eq!(numbers, full.numbers);
        assert_eq!(raw(&empty).1, [(0, 2, true), (0, 2, true), (0, 2, true), (0, 0, false)]);
        let three = Startup { runtime: vec![1, 2, 3], ..Startup::default() };
        let (block, shape, bytes) = raw(&three);
        assert_eq!((shape[3], bytes[3].as_slice()), ((3, 3, true), &[1u8, 2, 3][..]));
        let environment = u64::from_le_bytes(block[ENVIRONMENT..ENVIRONMENT + 8].try_into().unwrap());
        assert_eq!(environment % 8, 0, "后面的还是按 8 对齐");
        // SetDllDirectory 说过的：没说过的整格是 0
        let told = |libraries: &str| {
            let (block, ..) = raw(&Startup { libraries: libraries.into(), ..Startup::default() });
            let at = u64::from_le_bytes(block[LIBRARIES + 8..LIBRARIES + 16].try_into().unwrap()) as usize;
            (block[LIBRARIES..LIBRARIES + 4].to_vec(), (at != 0).then(|| block[at..at + 6].to_vec()))
        };
        assert_eq!(told(""), (vec![0; 4], None));
        assert_eq!(told(r"C:"), (vec![4, 0, 6, 0], Some(vec![b'C', 0, b':', 0, 0, 0])));
        let long = Startup { runtime: vec![0; 65534], ..Startup::default() };
        assert_eq!(raw(&long).1[3], (65534, 65534, true));
        let long = Startup { runtime: vec![0; 65536], ..Startup::default() };
        assert_eq!(Start { startup: &long, ..start }.lay_out(0), Err(Error::TooLong));
        let first = Startup::of_the_first(r"Z:\a.exe");
        assert_eq!((first.title.as_str(), first.desktop.as_str()), (r"Z:\a.exe", r"winsta0\default"));
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let start = Start {
            image: "",
            directory: "",
            command_line: "",
            environment: &[],
            input: 0,
            output: 0,
            error: 0,
            startup: &Startup::default(),
        };
        let long = "x".repeat(32766);
        assert!(Start { command_line: &long, ..start }.lay_out(0).is_ok());
        let long = "x".repeat(32767);
        assert_eq!(Start { command_line: &long, ..start }.lay_out(0), Err(Error::TooLong));
        assert_eq!(Start { image: "a\0b", ..start }.lay_out(0), Err(Error::ZeroInside));
        assert_eq!(Start { environment: &["a=\0".into()], ..start }.lay_out(0), Err(Error::ZeroInside));
        // 没有环境变量时也有两个 0
        let block = start.lay_out(0).unwrap();
        let at = |at: usize| u64::from_le_bytes(block[at..at + 8].try_into().unwrap()) as usize;
        assert_eq!((at(ENVIRONMENT_SIZE), &block[at(ENVIRONMENT)..][..4]), (4, &[0; 4][..]));
    }

    /// 装上软件以后新开的程序的环境：和 `envblock.c` 写同样的几个值，逐行对真 Windows 2025 的 `CreateEnvironmentBlock`
    /// 少的补在最后，有的不动，别的一条不改
    #[test]
    fn a_bare_environment_still_says_who_the_user_is() {
        let own = |given: &[&str]| given.iter().map(|one| one.to_string()).collect::<Vec<_>>();
        assert_eq!(with_user(Vec::new()), own(&["KEAINIE_USERNAME=Keainie"]));
        let some = own(&["=C:=C:\\", "KEAINIE_USERNAMES=1", "PATH=a"]);
        assert_eq!(with_user(some.clone()), [&some[..], &own(&["KEAINIE_USERNAME=Keainie"])].concat());
        let there = own(&["keainie_username=Other", "PATH=a"]);
        assert_eq!(with_user(there.clone()), there);
    }

    #[test]
    fn environment_from_the_registry_is_like_windows() {
        let machine: &[(&str, u32, &str)] = &[
            (r"NIE_SZ", 1, r"%SystemRoot%\sz"),
            (r"NIE_EXP", 2, r"%SystemRoot%\exp"),
            (r"NIE_A", 2, r"[%NIE_Z%][%NIE_PLAIN%]"),
            (r"NIE_Z", 2, r"<%NIE_A%><%NIE_PLAIN%>"),
            (r"NIE_PLAIN", 1, r"plain"),
            (r"NIE_NONE", 2, r"%NIE_NO_SUCH%/%/%%"),
            (r"NIE_HALF", 2, r"%NIE_NO_SUCH%SystemRoot%|%%SystemRoot%%|%SystemRoot"),
            (r"NIE_PERSON", 2, r"%USERPROFILE%|%APPDATA%|%TEMP%|%USERNAME%"),
            (r"NIE_EMPTY", 1, r""),
            (r"NIE_BOTH", 1, r"machine"),
            (r"NIE_THREE", 1, r"machine"),
            (r"NIE_GONE", 1, r"machine"),
            (r"nie_case", 1, r"machine"),
            (r"NIE_LIBPATH", 1, r"machine"),
            (r"LIBPATH", 1, r"machine"),
            (r"OS2LIBPATH", 1, r"machine"),
            (r"LIB", 1, r"machine"),
            (r"PSModulePath2", 1, r"machine"),
            (r"NIE_GONE2", 1, r"machine"),
        ];
        let user: &[(&str, u32, &str)] = &[
            (r"NIE_BOTH", 2, r"user(%NIE_BOTH%)"),
            (r"NIE_THREE", 1, r"user"),
            (r"NIE_GONE", 1, r""),
            (r"NIE_CASE", 1, r"user"),
            (r"NIE_GONE2", 2, r""),
            (r"NIE_USER", 2, r"%NIE_EXP%|%USERPROFILE%|%NIE_VOL%|%TEMP%"),
            (r"NIE_USER_SZ", 1, r"%NIE_EXP%"),
            (r"Path", 2, r"C:\nie user;%NIE_EXP%"),
            (r"LIBPATH", 1, r"user"),
            (r"OS2LIBPATH", 1, r"user"),
            (r"LIB", 1, r"user"),
            (r"PSModulePath2", 1, r"user"),
        ];
        let volatile: &[(&str, u32, &str)] =
            &[(r"NIE_THREE", 1, r"volatile"), (r"NIE_VOL", 2, r"%NIE_USER%+%NIE_PLAIN%")];
        let owned = |table: &[(&str, u32, &str)]| -> Vec<(String, u32, String)> {
            table.iter().map(|(name, kind, text)| (name.to_string(), *kind, text.to_string())).collect()
        };
        let line = |text: &str| text.to_string();
        // 那台机器自己原来就有的几个（认人的名字、机器的 TEMP 和 USERNAME）
        let start = vec![
            line(r"SystemRoot=C:\Windows"),
            line(r"USERPROFILE=C:\Users\me"),
            line("USERNAME=me"),
            line(r"Path=C:\Windows"),
        ];
        let mut machine = owned(machine);
        machine.insert(0, (line("USERNAME"), 1, line("SYSTEM")));
        machine.insert(0, (line("TEMP"), 2, line(r"%SystemRoot%\TEMP")));
        let mut user = owned(user);
        user.insert(0, (line("TEMP"), 2, line(r"%USERPROFILE%\Temp")));
        // 名字里带 0 的登记项（`envblock.c` 拿 NtSetValueKey 写的那三个）
        let registry = crate::registry::Registry::new("S-1-5-21-0-0-0-1000");
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let (key, _) = registry.create(None, &wide(r"\REGISTRY\MACHINE\SOFTWARE\Odd"), &[], 0, 0).unwrap();
        for (name, text) in [("nie_zero\0\0CD", "bad"), ("\0", "nie_alone"), ("\0nie_after", "after")] {
            let bytes: Vec<u8> = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
            key.set_value(&wide(name), 1, &bytes).unwrap();
        }
        user.extend(key.texts());
        let got = environment_with(start.clone(), &machine, &user, &owned(volatile));
        let tidy = |text: &str| text.replace(r"C:\Windows", "{SystemRoot}").replace(r"C:\Users\me", "{USERPROFILE}");
        let real = include_str!("../../../../tools/nt-answers/chromium/envblock.windows-2025.txt");
        let real = real
            .split("EV/machine 1")
            .next()
            .unwrap()
            .replace(r"C:\Users\RUNNER~1\AppData\Local\Temp", r"{USERPROFILE}\Temp");
        let want: Vec<&str> = real.lines().filter_map(|l| l.strip_prefix("EV/one ")).collect();
        let own = |l: &&str| !["SystemRoot=", "USER", "TEMP=", "Path="].iter().any(|n| l.starts_with(n));
        assert_eq!(
            got.iter().map(|l| tidy(l)).collect::<Vec<_>>().iter().map(String::as_str).filter(own).collect::<Vec<_>>(),
            want
        );
        // Path 接在后面，用户的不盖掉机器的
        assert!(got.contains(&line(r"Path=C:\Windows;C:\nie user;C:\Windows\exp")), "{got:?}");
        assert!(got.contains(&line("USERNAME=me")) && got.contains(&line(r"TEMP=C:\Users\me\Temp")), "{got:?}");
        // 什么都没写：和原来一样，只是排过
        let mut sorted = start.clone();
        sorted.sort_by_key(|l| l.to_uppercase());
        assert_eq!(environment_with(start, &[], &[], &[]), sorted);
    }

    /// 第一个进程的起始环境（ADR 0215）：照第四十四批真 Windows 的默认环境（q_env.h 的 env_default_*）
    #[test]
    fn first_process_environment_is_like_windows() {
        let machine = crate::info::Machine { processors: 8, physical_pages: 0, signature: 0x0005_0657 };
        let environment = default_environment(&machine, "GenuineIntel", "DESKTOP-K4E1N2E");
        let value = |name: &str| {
            environment.iter().find_map(|e| {
                e.split_once('=').filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_string())
            })
        };
        // q_env.h 问的 34 个名字：64 位进程只有 PROCESSOR_ARCHITEW6432 没有（env_default_names）
        let names = [
            "SystemRoot",
            "windir",
            "ComSpec",
            "PATH",
            "PATHEXT",
            "TEMP",
            "TMP",
            "USERPROFILE",
            "ALLUSERSPROFILE",
            "ProgramData",
            "PUBLIC",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "CommonProgramFiles",
            "CommonProgramFiles(x86)",
            "CommonProgramW6432",
            "SystemDrive",
            "OS",
            "PROCESSOR_ARCHITECTURE",
            "PROCESSOR_ARCHITEW6432",
            "NUMBER_OF_PROCESSORS",
            "PROCESSOR_IDENTIFIER",
            "PROCESSOR_LEVEL",
            "PROCESSOR_REVISION",
            "COMPUTERNAME",
            "USERNAME",
            "USERDOMAIN",
            "APPDATA",
            "LOCALAPPDATA",
            "HOMEDRIVE",
            "HOMEPATH",
            "DriverData",
            "PSModulePath",
        ];
        let got: String = names.iter().map(|n| if value(n).is_some() { '1' } else { '0' }).collect();
        assert_eq!(got, "1111111111111111111101111111111111");
        // 次序（env_default_order，补题）：按名字排、不分大小写；每个字是上面第几个名字（0-9、a-z）
        let digits = "0123456789abcdefghijklmnopqrstuvwxyz".as_bytes();
        let order: String = environment
            .iter()
            .filter_map(|e| {
                names.iter().position(|n| e.split_once('=').is_some_and(|(name, _)| name.eq_ignore_ascii_case(n)))
            })
            .map(|i| digits[i] as char)
            .collect();
        assert_eq!(order, "8sefgp2wuvtli34jmno9bcdxah056rq71");
        // 运行时问用户名的那个变量（ADR 0257）：和 USERNAME 一样，不然 advapi32 答 crossover、shell32 的用户文件夹全对不上
        assert_eq!(value("KEAINIE_USERNAME").as_deref(), Some(USER));
        for (name, want) in [
            ("SystemRoot", r"C:\Windows"),
            ("windir", r"C:\Windows"),
            ("ComSpec", r"C:\Windows\system32\cmd.exe"),
            ("OS", "Windows_NT"),
            ("SystemDrive", "C:"),
            ("ProgramFiles", r"C:\Program Files"),
            ("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            ("ProgramW6432", r"C:\Program Files"),
            ("CommonProgramFiles", r"C:\Program Files\Common Files"),
            ("ProgramData", r"C:\ProgramData"),
            ("ALLUSERSPROFILE", r"C:\ProgramData"),
            ("PUBLIC", r"C:\Users\Public"),
            ("PROCESSOR_ARCHITECTURE", "AMD64"),
            ("DriverData", r"C:\Windows\System32\Drivers\DriverData"),
            // 补题
            ("PATHEXT", ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC"),
            ("HOMEDRIVE", "C:"),
            ("CommonProgramFiles(x86)", r"C:\Program Files (x86)\Common Files"),
            ("CommonProgramW6432", r"C:\Program Files\Common Files"),
        ] {
            assert_eq!(value(name).as_deref(), Some(want), "{name}");
        }
        // PATH：system32、Windows、Wbem、PowerShell、OpenSSH，就这个次序（env_default_path 是 abcde；不分大小写，末尾的 \ 不算）
        let path = value("PATH").unwrap();
        let path: Vec<String> = path.split(';').map(|p| p.trim_end_matches('\\').to_ascii_lowercase()).collect();
        assert_eq!(
            path,
            [
                r"c:\windows\system32",
                r"c:\windows",
                r"c:\windows\system32\wbem",
                r"c:\windows\system32\windowspowershell\v1.0",
                r"c:\windows\system32\openssh"
            ]
        );
        // 用户的几样的关系（env_default_user）：TEMP 照标准装好的 Windows，在 LOCALAPPDATA\Temp（ADR 0215）
        let profile = value("USERPROFILE").unwrap();
        assert!(profile.starts_with(r"C:\Users\"), "{profile}");
        assert_eq!(value("APPDATA").unwrap(), format!(r"{profile}\AppData\Roaming"));
        assert_eq!(value("LOCALAPPDATA").unwrap(), format!(r"{profile}\AppData\Local"));
        assert_eq!(format!("{}{}", value("HOMEDRIVE").unwrap(), value("HOMEPATH").unwrap()), profile);
        assert_eq!(value("TEMP").unwrap(), format!(r"{profile}\AppData\Local\Temp"));
        assert_eq!(value("TMP"), value("TEMP"));
        assert!(profile.ends_with(&format!(r"\Users\{}", value("USERNAME").unwrap())));
        assert_eq!(value("USERDOMAIN"), value("COMPUTERNAME"));
        assert_eq!(value("COMPUTERNAME").as_deref(), Some("DESKTOP-K4E1N2E"));
        // 处理器那几项和 GetSystemInfo 拿到的对得上（env_default_agree）：级别 6，修订号 0x5507（型号 85，步进 7）
        assert_eq!(value("NUMBER_OF_PROCESSORS").as_deref(), Some("8"));
        assert_eq!(value("PROCESSOR_LEVEL").as_deref(), Some("6"));
        assert_eq!(value("PROCESSOR_REVISION").as_deref(), Some("5507"));
        assert_eq!(
            value("PROCESSOR_IDENTIFIER").as_deref(),
            Some("Intel64 Family 6 Model 85 Stepping 7, GenuineIntel")
        );
        // PSModulePath（补题）：ProgramFiles 下的那段排在系统目录下的那段前面（真 Windows 一共 5 段，另外 3 段没量，不加）
        let modules = value("PSModulePath").unwrap();
        let parts: Vec<&str> = modules.split(';').collect();
        assert_eq!(
            parts,
            [r"C:\Program Files\WindowsPowerShell\Modules", r"C:\Windows\system32\WindowsPowerShell\v1.0\Modules"]
        );
        // 没有 =C: 这种隐藏的（env_default_shape 的 hidden=0），每条都有名字；摆得进进程参数
        assert!(environment.iter().all(|e| e.find('=').is_some_and(|at| at > 0)));
        let start = Start {
            image: "",
            directory: "",
            command_line: "",
            environment: &environment,
            input: 0,
            output: 0,
            error: 0,
            startup: &Startup::default(),
        };
        assert!(start.lay_out(0).is_ok());
        // 要先建好的文件夹里有 TEMP 和用户文件夹；游戏放存档的那几个也在（小游戏题的 folder_*，ADR 0257）
        let folders = default_folders();
        let user = |tail: &str| format!(r"{}\{tail}", &profile[3..]);
        let games = [
            "Documents",
            "Saved Games",
            r"AppData\LocalLow",
            r"AppData\Local",
            r"AppData\Roaming",
            "Desktop",
            "Pictures",
        ]
        .map(user);
        for want in [&value("TEMP").unwrap()[3..], &profile[3..], r"Users\Public", "ProgramData"]
            .into_iter()
            .chain(games.iter().map(String::as_str))
        {
            assert!(
                folders.iter().any(|f| f.eq_ignore_ascii_case(want)
                    || f.to_ascii_lowercase().starts_with(&format!("{}\\", want.to_ascii_lowercase()))),
                "{want}"
            );
        }
    }

    /// 电脑名（ADR 0215「后来」）：DESKTOP- 加 7 个大写字母或数字，一共 15 个字（NetBIOS 名字最多 15 个）；给的随机字节不同，名字就不同
    #[test]
    fn computer_names_look_like_new_windows_installs() {
        assert_eq!(computer_name([0; 7]), "DESKTOP-AAAAAAA");
        let name = computer_name([1, 25, 26, 35, 36, 200, 255]);
        assert_eq!(name.len(), 15);
        assert!(
            name.starts_with("DESKTOP-") && name[8..].bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()),
            "{name}"
        );
        assert_ne!(name, computer_name([1, 25, 26, 35, 36, 200, 254]));
        assert!(valid_computer_name(&name) && valid_computer_name("KEAINIE"));
        for bad in ["", "DESKTOP-ABCDEFGH", "desktop-abc", "DESKTOP ABC", "-DESKTOP", "DESKTOP-ABC\n"] {
            assert!(!valid_computer_name(bad), "{bad:?}");
        }
    }
}
