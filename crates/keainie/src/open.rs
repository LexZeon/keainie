//! `keainie open <文件>`：给一个 exe，自动选环境和图形后端，第一次用时自动装运行时和 DXMT，然后运行
//! （B50a，ADR 0047）。双击 exe（Keainie.app）背后就是这个命令。
//! 也能打开 .msi、.msp（msiexec）、.bat、.cmd（交给 Wine，ADR 0054）、.chm（hh）和环境里的快捷方式 .lnk（B50c，ADR 0053）；
//! 光盘映像 .iso 先挂载，再运行光盘的安装程序（ADR 0057）；压缩包 .zip .7z .rar 解压到旁边再运行里面的程序（ADR 0059）；
//! 注册表文件 .reg 先给人看会改什么，确认后导入已有的环境（ADR 0061）；
//! 不能运行的类型（驱动、商店应用包、屏幕保护程序……）用人话说明原因。
//!
//! 选环境：程序就在某个环境里的，用那个环境；以前用 open 打开过的，用当时新建的环境；
//! 都不是的（下载的安装程序、Mac 上的绿色版游戏）新建一个环境，名字取产品名，一个程序一个环境。

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use keainie_core::lnk::{self, Shortcut};
use keainie_core::pe::{self, Exe, Inspection};
use keainie_core::regfile::{self, Preview};
use keainie_core::{env, winpath, EnvConfig, GraphicsBackend, Home, Runtime};

use crate::archive::{self, Unpacked};
use crate::disc::{self, Disc};
use serde::Serialize;

/// 文件类型，决定怎么运行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// 直接运行（.exe，还有 .com：大多是 DOS 程序，会说明原因）
    Exe,
    /// `msiexec /i`
    Msi,
    /// `msiexec /p`
    Msp,
    /// 直接交给 Wine 运行（.bat、.cmd）：Wine 的 CreateProcess 会包成 `cmd /s/c "<带引号的路径>"`，路径里有 & ^ ( ) % 也不会被拆开。
    /// 不要自己拼 `cmd /c 路径`：没有 /s 时 cmd 会去掉引号，& 被当成命令分隔符（顾问审查 B50c）。
    Batch,
    /// `wscript`（VBScript 脚本 .vbs；Wine 的 wscript 认 .vbs 和 .js，不认 .vbe .jse .wsf，ADR 0066）
    Script,
    /// `hh`（帮助文档）
    Chm,
    /// 快捷方式：运行它指向的程序
    Lnk,
    /// 光盘映像：只读挂载，运行 autorun.inf 指定的程序或者 setup.exe（Wine 自己把它接成光驱盘）
    Iso,
    /// 压缩包（.zip .7z .rar）：解压到旁边的文件夹，运行里面的程序
    Archive,
    /// 注册表文件：确认后用 `reg import` 导入已有的环境
    Reg,
}

/// 按扩展名分类；不能运行的说明原因。
pub fn kind_of(path: &Path) -> Result<Kind> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    Ok(match ext.as_str() {
        "exe" | "com" => Kind::Exe,
        "msi" => Kind::Msi,
        "msp" => Kind::Msp,
        "bat" | "cmd" => Kind::Batch,
        "vbs" => Kind::Script,
        "chm" => Kind::Chm,
        "lnk" => Kind::Lnk,
        "iso" => Kind::Iso,
        "zip" | "7z" | "rar" => Kind::Archive,
        "reg" => Kind::Reg,
        "scr" => bail!(
            "这是屏幕保护程序（.scr）。它其实就是 exe，常被用来伪装病毒，所以不直接打开；\
             确定来源可靠的话，用 keainie run <环境> <文件> /s 运行"
        ),
        "dll" | "ocx" => bail!("这是 DLL（给别的程序用的库），不能单独运行"),
        "sys" | "drv" => bail!("这是 Windows 的驱动程序，Wine 加载不了驱动（要驱动的反作弊、加密狗、虚拟光驱都不行）"),
        "inf" => bail!("这是驱动或组件的安装说明（.inf），Wine 里装不了驱动"),
        "cpl" => bail!("这是控制面板项（.cpl），现在不能直接打开"),
        "appx" | "msix" | "appxbundle" | "msixbundle" => {
            bail!("这是 Microsoft Store 的应用包，Wine 不支持；找一下这个程序的普通安装版（exe 或 msi）")
        }
        "img" => bail!("这是 .img 映像，格式不一定是光盘映像：先在访达里双击试着挂载，挂上了再打开里面的 setup.exe"),
        "cab" => bail!("这是 Windows 的 .cab 压缩包，一般是驱动、系统更新或者安装程序自己用的组件，不能单独打开"),
        // 下面这些按 ADR 0066：Wine 里实测或者看源码确认运行不了的，说明为什么
        "vbe" | "jse" => {
            let plain = if ext == "jse" { ".js" } else { ".vbs" };
            bail!(
                "这是加密过的 Windows 脚本（.{ext}）。Wine 的 wscript 不认这种格式，运行不了；病毒也常用它藏代码。\
                 要运行的话请找没加密的版本（{plain}）"
            )
        }
        "wsf" => bail!("这是 Windows 脚本文件（.wsf）。Wine 的 wscript 还不支持这种格式，运行不了"),
        "js" => bail!(
            "Mac 上的 .js 一般是网页或者 Node.js 用的 JavaScript 源码，Keainie 不打开。确定是 Windows 脚本（JScript）、\
             来源可靠的话，用 keainie run <环境> wscript <文件的 Windows 路径> 运行"
        ),
        "msu" => bail!(
            "这是 Windows 更新包（.msu），只能装在真的 Windows 上，Wine 里装不了，也用不着。\
             如果是某个程序要求先装的组件（比如 .NET、VC++ 运行库），找那个组件的普通安装包（exe）"
        ),
        "appref-ms" | "application" => bail!(
            "这是 ClickOnce 应用的入口（.{ext}），要从发布者的网站在线安装，Wine 里没有 ClickOnce；\
             找一下这个程序的普通安装版（exe 或 msi）"
        ),
        "hta" => bail!("这是 HTML 应用（.hta）。Wine 里运行它的 mshta 只是个空壳，运行不了；病毒也常用 .hta"),
        "pif" => bail!(
            "这是老式 DOS 程序的设置文件（.pif）。Mac 上的 Wine 运行不了 DOS 程序；病毒也常把 exe 改名成 .pif。\
             DOS 游戏可以用 DOSBox 这类模拟器"
        ),
        "" => bail!("{} 没有扩展名，不知道是什么文件", path.display()),
        other => bail!(
            "不认识 .{other} 文件：Keainie 能打开 .exe、.msi、.msp、.bat、.cmd、.vbs、.lnk、.chm、.iso、.zip、.7z、.rar、.reg"
        ),
    })
}

#[derive(Debug, Serialize)]
pub struct Plan {
    /// 打开的文件在 Mac 上的完整路径。
    pub program: PathBuf,
    pub kind: Kind,
    pub env: String,
    /// existing：用已有的环境；create：要新建；created：刚新建好。
    pub env_state: &'static str,
    /// inside-env：程序就在这个环境里；opened-before：以前用 open 打开过；new：新程序。
    pub reason: &'static str,
    pub runtime: String,
    pub graphics: GraphicsBackend,
    /// 要先装的运行时（还没装默认运行时的时候）。
    pub install_runtime: Option<&'static str>,
    /// 要先装 DXMT（D3D10/11 走 Metal）。
    pub install_dxmt: bool,
    /// 给用户看的提醒。
    pub notes: Vec<String>,
    /// 程序文件的分析（exe 和快捷方式指向的程序才有）。
    pub inspection: Option<Inspection>,
    /// 快捷方式的内容。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    /// 快捷方式指向的程序、光盘上要运行的程序在 Mac 上的路径。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<PathBuf>,
    /// 光盘映像挂载在哪里、运行光盘上的哪个程序。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc: Option<Disc>,
    /// 压缩包解压到哪里、运行里面的哪个程序。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive: Option<Unpacked>,
    /// 注册表文件会改什么。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry: Option<Preview>,
    /// 是安装包（.msi 或者认得出的安装程序）：Keainie.app 据此在装好后建 Mac 启动器（B60，ADR 0103）。
    pub installer: bool,
    /// `open <文件> --with <程序>` 时交给程序的 Mac 文件（B61b，ADR 0107），作为最后一个参数。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<PathBuf>,
}

/// 实际要运行的命令。
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    /// None：程序所在的文件夹。
    pub cwd: Option<PathBuf>,
}

/// 看文件、选环境，不改任何东西。例外：光盘映像要先只读挂载，才能看光盘上有什么；
/// 压缩包在 `unpack` 时解压（`--dry-run` 只看目录）。`env` 是用户指定的环境（只用于 .reg）。
pub fn plan(home: &Home, path: &Path, unpack: bool, env: Option<&str>) -> Result<Plan> {
    let program = path.canonicalize().with_context(|| format!("找不到 {}", path.display()))?;
    if !program.is_file() {
        bail!("{} 不是文件", program.display());
    }
    let kind = kind_of(&program)?;
    if env.is_some() && kind != Kind::Reg {
        bail!("--env 只用于 .reg；在指定的环境里运行程序用 keainie run <环境> <程序>");
    }
    if kind == Kind::Iso {
        let (mount, newly_mounted) = disc::mount(&program)?;
        return disc::with_program(&mount, newly_mounted, disc::eject, |d| {
            plan_file(home, program, kind, unpack, env, Some(d)).map(Plan::with_installer_flag)
        });
    }
    plan_file(home, program, kind, unpack, env, None).map(Plan::with_installer_flag)
}

fn plan_file(
    home: &Home,
    program: PathBuf,
    kind: Kind,
    unpack: bool,
    env: Option<&str>,
    disc: Option<Disc>,
) -> Result<Plan> {
    let mut notes = Vec::new();
    if kind == Kind::Reg {
        return reg_plan(home, program, env);
    }
    let inside = env_containing(home, &program)?;
    let (mut shortcut, mut target, mut unpacked) = (None, None, None);
    let inspection = match kind {
        Kind::Exe => {
            if is_dos_com(&program) {
                bail!("这是 DOS 程序（.com）。Mac 上的 Wine 只能运行 32 位和 64 位的 Windows 程序；DOS 游戏可以用 DOSBox 这类模拟器");
            }
            Some(pe::inspect(&program)?)
        }
        Kind::Lnk => {
            let s = lnk::read(&program)?;
            let Some(cfg) = &inside else {
                bail!(
                    "这是 Windows 快捷方式{}。它不在 Keainie 的环境里，不知道指的是哪个环境的盘：请打开环境里的那个程序",
                    s.target.as_deref().map(|t| format!("，指向 {t}")).unwrap_or_default()
                );
            };
            let t = shortcut_target(home, cfg, &program, &s)?;
            if kind_of(&t).ok() != Some(Kind::Exe) {
                bail!("这个快捷方式指向的不是程序：{}", t.display());
            }
            let i = pe::inspect(&t)?;
            (shortcut, target) = (Some(s), Some(t));
            Some(i)
        }
        Kind::Msi => {
            notes.push("这是 Windows Installer 安装包：用 msiexec 装进这个环境".into());
            None
        }
        Kind::Msp => {
            if inside.is_none() && !opened_before(home, &program) {
                bail!("这是 Windows Installer 补丁（.msp），要打在装了原程序的环境里：keainie run <环境> msiexec /p <补丁的 Windows 路径>");
            }
            notes.push("这是 Windows Installer 补丁：用 msiexec 打补丁".into());
            None
        }
        Kind::Batch => {
            notes.push("这是批处理文件：会运行里面写的命令，没有窗口时输出写在日志里".into());
            None
        }
        Kind::Script => {
            notes
                .push("这是 VBScript 脚本：用 Wine 的 wscript 运行，它和 Windows 程序一样能读写你 Mac 上的文件".into());
            None
        }
        Kind::Chm => None,
        Kind::Iso => {
            let d = disc.as_ref().context("没有找到已挂载的光盘")?;
            if kind_of(&d.program).ok() != Some(Kind::Exe) {
                bail!("光盘指定的安装程序不是 exe：{}", d.program.display());
            }
            let mut i = pe::inspect(&d.program)?;
            refuse(&i)?;
            // 防拷贝的文件常在光盘根目录或下一层（TAGES 的驱动在 NT\、Sys\ 里），不一定在安装程序旁边
            for p in pe::copy_protection(&d.mount, 1) {
                if !i.copy_protection.contains(&p) {
                    i.copy_protection.push(p);
                }
            }
            notes.push(format!(
                "光盘映像已挂载在 {}，Wine 里是一个光驱盘。装好以后不用了，在访达里推出；装到一半要下一张盘时，在访达里推出这张、双击下一张挂上",
                d.mount.display()
            ));
            target = Some(d.program.clone());
            Some(i)
        }
        Kind::Reg => unreachable!("上面已经处理"),
        Kind::Archive => {
            let u = archive::unpack(&program, unpack)?;
            if u.size > archive::BIG {
                notes.push(format!("解压出来约 {}，要一会儿", archive::human(u.size)));
            }
            let inspection = match (&u.program, u.extracted) {
                (Some(p), true) => {
                    let i = pe::inspect(p)?;
                    notes.push(format!("解压在 {}", u.dest.display()));
                    Some(i)
                }
                (Some(p), false) => {
                    notes.push(format!("会先解压到 {}，再运行 {}", u.dest.display(), p.display()));
                    None
                }
                (None, true) => {
                    // 定不下来运行哪个：打开文件夹让用户自己选
                    let _ = std::process::Command::new("/usr/bin/open").arg(&u.dest).status();
                    bail!("{}", ambiguous(&u, false));
                }
                (None, false) => {
                    notes.push(ambiguous(&u, true));
                    None
                }
            };
            target = u.program.clone();
            unpacked = Some(u);
            inspection
        }
    };
    let pe = inspection.as_ref().map(refuse).transpose()?;
    let apis = inspection.as_ref().map(|i| i.graphics_apis.clone()).unwrap_or_default();
    let has = |api: &str| apis.contains(&api);
    // 只用 D3D12 的程序要 wined3d（DXMT 的 dxgi 和 Wine 的 D3D12 配不上，ADR 0042）；
    // 同时导入 D3D11 的，大多能在游戏设置里选 DirectX 11，按 auto 走 DXMT 更快。
    let d3d12_only = has("d3d12") && !has("d3d11") && !has("d3d10");
    if has("d3d12") {
        notes.push(
            "这个程序用 D3D12：现在只支持到功能级别 11_0，启动就要求 12_0 的游戏会报错".to_string()
                + if d3d12_only {
                    ""
                } else {
                    "；它也能用 D3D11，游戏设置里有 DirectX 11 的话选它更稳"
                },
        );
    }
    if let Some(i) = inspection.as_ref().filter(|i| !i.copy_protection.is_empty()) {
        notes.push(copy_protection_note(&i.copy_protection, kind == Kind::Iso));
    }
    if let Some(i) = inspection.as_ref().filter(|i| !i.anti_cheat_remind.is_empty()) {
        let name = i.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        notes.push(crate::steam::remind_note(&name, &i.anti_cheat_remind));
    }
    if let (Some(pe), Some(i)) = (pe, &inspection) {
        if !pe.gui() {
            notes.push("这是命令行程序：没有窗口，输出写在日志里".into());
        }
        if i.uninstaller {
            notes.push("看名字是卸载程序：会把程序从这个环境里删掉".into());
        } else if let Some(kind) = pe.installer {
            notes.push(format!("这是安装程序（{}）：程序会装进这个环境", installer_name(kind)));
        } else if i.named_like_installer {
            notes.push("看名字是安装程序：程序会装进这个环境".into());
        }
    }

    // 压缩包按解压出来的程序记（以后直接双击那个程序也用同一个环境）
    let key = if kind == Kind::Archive { target.clone() } else { Some(program.clone()) };
    let found = inside.map(|cfg| (cfg, "inside-env")).or_else(|| {
        let key = key.as_deref()?;
        env::list(home).0.into_iter().find(|c| c.opened_from.as_deref() == Some(key)).map(|c| (c, "opened-before"))
    });
    let dotnet = pe.is_some_and(|p| p.dotnet);
    let host = keainie_core::HostInfo::probe(home.root());
    let dxmt_installed = keainie_wine::components::installed_dxmt(home).is_some();
    let plan = match found {
        Some((cfg, reason)) => {
            let rt = super::pick_runtime(home, Some(&cfg.runtime))?;
            let f = rt.info().features;
            if d3d12_only && cfg.graphics != GraphicsBackend::Wined3d {
                notes.push(format!(
                    "环境 {} 的图形后端是 {}，D3D12 要 wined3d：keainie env set {} --graphics wined3d",
                    cfg.name,
                    cfg.graphics.id(),
                    cfg.name
                ));
            }
            if dotnet && !f.mono {
                notes.push(format!("这是 .NET 程序，运行时 {} 没带 Mono，可能打不开", cfg.runtime));
            }
            Plan {
                program,
                kind,
                env_state: "existing",
                reason,
                runtime: cfg.runtime.clone(),
                graphics: cfg.graphics,
                install_runtime: None,
                install_dxmt: f.dxmt() && !dxmt_installed && cfg.graphics != GraphicsBackend::Wined3d,
                env: cfg.name,
                notes,
                inspection,
                shortcut,
                target,
                disc,
                archive: unpacked,
                registry: None,
                installer: false,
                document: None,
            }
        }
        None => {
            let runtime = keainie_wine::pins::DEFAULT;
            let installed = home.runtimes().join(runtime).join(keainie_core::runtime::MANIFEST_FILE).exists();
            if !installed && !host.rosetta {
                bail!("要先装 Rosetta 2：请用户本人在「终端」里运行 softwareupdate --install-rosetta（要同意苹果的许可协议）");
            }
            Plan {
                // 光盘的安装程序的产品名常是 InstallShield 这类通用名字，用映像的文件名；
                // 压缩包也用文件名，预览（还没解压、读不了程序）和真正运行时取的名字一样
                env: new_env_name(
                    home,
                    &program,
                    inspection.as_ref().filter(|_| !matches!(kind, Kind::Iso | Kind::Archive)),
                ),
                program,
                kind,
                env_state: "create",
                reason: "new",
                runtime: runtime.to_string(),
                graphics: if d3d12_only { GraphicsBackend::Wined3d } else { GraphicsBackend::Auto },
                install_runtime: (!installed).then_some(runtime),
                // 默认运行时支持 DXMT
                install_dxmt: !dxmt_installed && !d3d12_only,
                notes,
                inspection,
                shortcut,
                target,
                disc,
                archive: unpacked,
                registry: None,
                installer: false,
                document: None,
            }
        }
    };
    Ok(plan)
}

impl Plan {
    /// 是不是安装包：.msi，或者程序文件认得出是安装程序（不算卸载程序）。
    pub fn is_installer(&self) -> bool {
        self.kind == Kind::Msi || self.inspection.as_ref().is_some_and(|i| i.installer())
    }

    /// 把 is_installer 的结果写进 installer，输出 JSON 时带上。
    pub fn with_installer_flag(mut self) -> Self {
        self.installer = self.is_installer();
        self
    }

    /// 用这个程序打开 Mac 上的文件 `doc`（`open <文件> --with <程序>`，B61b，ADR 0107）。只有程序（exe、环境里的快捷方式）
    /// 能用来打开文件。文件所在的文件夹会映射成环境的盘符、一直留着，所以和共享盘一样：不能是用户主目录或它的上级，
    /// 不能是 Keainie 的数据目录（这个环境自己的 C 盘里的文件除外，不用映射）。
    pub fn with_document(mut self, home: &Home, mac_home: &Path, doc: &Path) -> Result<Self> {
        if !matches!(self.kind, Kind::Exe | Kind::Lnk) {
            bail!("--with 后面要是 Windows 程序（.exe）或者环境里的快捷方式（.lnk），不能用它打开别的文件");
        }
        let doc = doc.canonicalize().with_context(|| format!("找不到 {}", doc.display()))?;
        if !doc.is_file() {
            bail!("{} 不是文件", doc.display());
        }
        if !doc.file_name().is_some_and(winpath::windows_file_name) {
            bail!("{} 的文件名不能逐字换成普通 Windows 文件名，请改名后打开", doc.display());
        }
        let folder = doc.parent().context("文件没有上级目录")?;
        let own_drive = home.env_dir(&self.env).ok().and_then(|d| EnvConfig::prefix_dir(&d).canonicalize().ok());
        if !own_drive.is_some_and(|c| folder.starts_with(c)) {
            keainie_core::share::shareable(home, mac_home, folder).map_err(|e| {
                anyhow::anyhow!(
                    "不能把 {} 交给 Windows 程序：{e}。把文件挪到一个单独的文件夹里（比如在「文稿」里新建一个）再打开",
                    doc.display()
                )
            })?;
            self.notes.push(format!(
                "会把 {} 交给这个程序：它所在的文件夹 {} 映射成环境 {} 的一个盘符（一直留着），这个环境里的程序都能读写这个文件夹",
                doc.display(),
                folder.display(),
                self.env
            ));
        }
        self.document = Some(doc);
        Ok(self)
    }

    /// 在环境里实际运行的命令。`prefix` 是环境的 Wine 前缀（还没建好时按默认的 Z: 盘换算路径）。
    pub fn launch(&self, prefix: &Path) -> Result<Launch> {
        let mut l = self.command(prefix)?;
        if let Some(doc) = &self.document {
            l.args.push(windows_path(prefix, doc)?);
        }
        Ok(l)
    }

    fn command(&self, prefix: &Path) -> Result<Launch> {
        let win = || windows_path(prefix, &self.program);
        let here = self.program.parent().map(Path::to_path_buf);
        let utf8 =
            |p: &Path| p.to_str().map(str::to_string).with_context(|| format!("路径不是 UTF-8：{}", p.display()));
        let tool = |program: &str, args: Vec<String>| Launch { program: program.into(), args, cwd: here.clone() };
        Ok(match self.kind {
            Kind::Exe | Kind::Batch => Launch { program: utf8(&self.program)?, args: vec![], cwd: None },
            Kind::Msi => tool("msiexec", vec!["/i".into(), win()?]),
            Kind::Msp => tool("msiexec", vec!["/p".into(), win()?]),
            Kind::Script => tool("wscript", vec![win()?]),
            Kind::Chm => tool("hh", vec![win()?]),
            // 和 Windows 的自动播放一样，在光盘根目录运行
            Kind::Iso => {
                let d = self.disc.as_ref().context("没有光盘的内容")?;
                Launch { program: utf8(&d.program)?, args: d.args.clone(), cwd: Some(d.mount.clone()) }
            }
            Kind::Reg => tool("reg", vec!["import".into(), win()?]),
            Kind::Archive => {
                let p = self.target.as_deref().context("压缩包里没有定下来要运行的程序")?;
                Launch { program: utf8(p)?, args: vec![], cwd: None }
            }
            Kind::Lnk => {
                let s = self.shortcut.as_ref().context("没有快捷方式的内容")?;
                let target = self.target.as_deref().context("没有快捷方式指向的程序")?;
                let cwd = s.working_dir.as_deref().and_then(|w| winpath::to_mac(prefix, w)).filter(|d| d.is_dir());
                Launch {
                    program: utf8(target)?,
                    args: s.arguments.as_deref().map(lnk::split_args).unwrap_or_default(),
                    cwd,
                }
            }
        })
    }
}

/// Mac 上的文件在环境里的 Windows 路径。新环境没有整盘的 Z:，文件所在的文件夹先映射成盘符（ADR 0075）。
fn windows_path(prefix: &Path, file: &Path) -> Result<String> {
    if !file.file_name().is_some_and(winpath::windows_file_name) {
        bail!("{} 的文件名不能逐字换成普通 Windows 文件名，请改名后打开", file.display());
    }
    if let Some(dir) = file.parent() {
        winpath::map_folder(prefix, dir)?;
    }
    winpath::to_windows(prefix, file).with_context(|| format!("换算不出 {} 的 Windows 路径", file.display()))
}

/// 快捷方式指向的程序在 Mac 上的路径：完整路径按环境的盘符换算；没有完整路径时用相对路径（相对于快捷方式所在的文件夹）。
fn shortcut_target(home: &Home, cfg: &EnvConfig, link: &Path, s: &Shortcut) -> Result<PathBuf> {
    let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
    let mac = match (&s.target, &s.relative_path) {
        (Some(t), _) => winpath::to_mac(&prefix, t).with_context(|| format!("快捷方式指向 {t}，不是本机的盘"))?,
        (None, Some(r)) => link.parent().context("快捷方式没有上级目录")?.join(r.replace('\\', "/")),
        (None, None) => bail!("读不出这个快捷方式指向哪里（可能是安装程序建的「通告式」快捷方式）"),
    };
    mac.canonicalize().with_context(|| format!("快捷方式指向的 {} 不存在", s.target.as_deref().unwrap_or("程序")))
}

/// 压缩包里定不下来运行哪个程序时的说明。`preview`：还没解压。
fn ambiguous(u: &Unpacked, preview: bool) -> String {
    let d = u.dest.display();
    let what = match u.candidates.len() {
        0 => "里面没有 Windows 程序（exe）".to_string(),
        n => format!("里面有 {n} 个程序（{}），双击你要运行的那个", u.candidates.join("、")),
    };
    if preview {
        format!("会解压到 {d}，再在访达里打开这个文件夹：{what}")
    } else {
        format!("解压到了 {d}，已在访达里打开：{what}")
    }
}

/// .com 文件没有 MZ 头：DOS 程序（有 MZ 头的按 exe 检查）。
fn is_dos_com(path: &Path) -> bool {
    use std::io::Read;
    let is_com = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("com"));
    let mut head = [0u8; 2];
    let mz = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"MZ";
    is_com && !mz
}

fn opened_before(home: &Home, program: &Path) -> bool {
    env::list(home).0.iter().any(|c| c.opened_from.as_deref() == Some(program))
}

/// 准备好环境：装运行时和 DXMT、新建环境。`quiet` 时不打印下载进度（给 --json 用）。
pub fn prepare(home: &Home, plan: &mut Plan, quiet: bool) -> Result<()> {
    if let Some(id) = plan.install_runtime {
        let pin = keainie_wine::pins::find(id).context("默认运行时不在钉死的列表里")?;
        if !quiet {
            println!("第一次使用，先装运行时 {id}（约 {} MB）……", keainie_wine::pins::download_bytes(pin) >> 20);
        }
        keainie_wine::install::install(home, pin, quiet)?;
        plan.install_runtime = None;
    }
    if plan.install_dxmt {
        let pin = keainie_wine::components::find(keainie_wine::components::DXMT).context("DXMT 不在钉死的列表里")?;
        if !quiet {
            println!("先装 DXMT（D3D10/11 走 Metal，约 {} MB）……", pin.size_bytes >> 20);
        }
        keainie_wine::components::install(home, pin, quiet)?;
        plan.install_dxmt = false;
    }
    if plan.env_state == "create" {
        if !quiet {
            println!("新建环境 {}（约 10 秒）……", plan.env);
        }
        let graphics = plan.graphics.id();
        // 压缩包记解压出来的程序：以后直接双击它也用这个环境
        let from = if plan.kind == Kind::Archive { plan.target.clone() } else { Some(plan.program.clone()) };
        super::create_env(home, &plan.env, &["--graphics", graphics], from)?;
        plan.env_state = "created";
    }
    Ok(())
}

pub fn print_plan(plan: &Plan) {
    let what = match (plan.kind, &plan.inspection) {
        (Kind::Msi, _) => "Windows Installer 安装包".to_string(),
        (Kind::Msp, _) => "Windows Installer 补丁".to_string(),
        (Kind::Batch, _) => "批处理文件".to_string(),
        (Kind::Script, _) => "VBScript 脚本".to_string(),
        (Kind::Chm, _) => "帮助文档".to_string(),
        (Kind::Lnk, Some(i)) => format!(
            "快捷方式 → {}，{}",
            plan.shortcut.as_ref().and_then(|s| s.target.as_deref()).unwrap_or("?"),
            describe(i)
        ),
        (Kind::Iso, Some(i)) => format!(
            "光盘映像 → {}，{}",
            plan.disc.as_ref().map(|d| d.program.display().to_string()).unwrap_or_default(),
            describe(i)
        ),
        (Kind::Archive, Some(i)) => format!(
            "压缩包 → {}，{}",
            plan.target.as_ref().map(|t| t.display().to_string()).unwrap_or_default(),
            describe(i)
        ),
        (Kind::Archive, None) => "压缩包（还没解压）".to_string(),
        (Kind::Reg, _) => format!("注册表文件，{}", plan.registry.as_ref().map(|r| r.format.as_str()).unwrap_or("?")),
        (_, Some(i)) => describe(i),
        (_, None) => "?".to_string(),
    };
    let label = if plan.kind == Kind::Reg { "文件" } else { "程序" };
    println!("{label}：{}（{what}）", plan.program.display());
    if plan.kind == Kind::Reg {
        print_reg(plan);
        return;
    }
    let state = match plan.env_state {
        "create" => "新建",
        "created" => "刚建好",
        _ if plan.reason == "inside-env" => "程序装在这个环境里",
        _ => "以前打开过",
    };
    println!("环境：{}（{state}，运行时 {}，图形 {}）", plan.env, plan.runtime, plan.graphics.id());
    for n in &plan.notes {
        println!("！{n}");
    }
}

fn print_reg(plan: &Plan) {
    match plan.env_state {
        "choose" => println!("环境：还没定，用 --env <环境> 指定"),
        _ => {
            let why = match plan.reason {
                "inside-env" => "文件就在这个环境里",
                "near-program" => "旁边的程序装在这个环境里",
                _ => "你指定的",
            };
            println!("环境：{}（{why}）", plan.env);
        }
    }
    let Some(r) = &plan.registry else { return };
    println!("会改：{} 个键、{} 个值；删除 {} 个键、{} 个值", r.keys, r.values, r.deleted_keys, r.deleted_values);
    for w in &r.warnings {
        println!("！{w}");
    }
    for n in &plan.notes {
        println!("！{n}");
    }
    for l in &r.lines {
        println!("  {l}");
    }
    if r.more > 0 {
        println!("  ……还有 {} 行", r.more);
    }
}

/// .reg：选环境（不新建环境：往新环境里导入设置没有意义）、做预览。
fn reg_plan(home: &Home, program: PathBuf, env: Option<&str>) -> Result<Plan> {
    let registry = regfile::preview(&regfile::read_file(&program)?)?;
    let notes = Vec::new();
    let (cfg, reason) = match env {
        Some(name) => {
            let cfg = EnvConfig::load(&home.env_dir(name)?).with_context(|| format!("没有环境 {name}"))?;
            (Some(cfg), "chosen")
        }
        None => match env_containing(home, &program)? {
            Some(c) => (Some(c), "inside-env"),
            None => (env_near(home, &program), "near-program"),
        },
    };
    let (env, env_state, reason) = match &cfg {
        Some(c) => (c.name.clone(), "existing", reason),
        None => (String::new(), "choose", "none"),
    };
    Ok(Plan {
        program,
        kind: Kind::Reg,
        env,
        env_state,
        reason,
        runtime: cfg.as_ref().map(|c| c.runtime.clone()).unwrap_or_else(|| keainie_wine::pins::DEFAULT.into()),
        graphics: cfg.as_ref().map(|c| c.graphics).unwrap_or(GraphicsBackend::Auto),
        install_runtime: None,
        install_dxmt: false,
        notes,
        inspection: None,
        shortcut: None,
        target: None,
        disc: None,
        archive: None,
        registry: Some(registry),
        installer: false,
        document: None,
    })
}

/// .reg 旁边（同一个文件夹或者上级文件夹里）有用 open 打开过的程序：用那个程序的环境。有几个时取最近的。
fn env_near(home: &Home, reg: &Path) -> Option<EnvConfig> {
    env::list(home)
        .0
        .into_iter()
        .filter_map(|c| {
            let dir = c.opened_from.as_deref()?.parent()?.to_path_buf();
            reg.starts_with(&dir).then_some((dir.components().count(), c))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, c)| c)
}

/// 一句话说明程序：架构、窗口还是命令行、产品名、图形接口。
pub fn describe(i: &Inspection) -> String {
    let Some(pe) = i.pe() else {
        return match i.exe {
            Exe::Ne => "16 位 Windows 程序".into(),
            Exe::Le => "LE/LX 格式（OS/2 或驱动）".into(),
            _ => "DOS 程序".into(),
        };
    };
    let bits = match pe.arch.as_str() {
        "i386" => "32 位",
        "x86_64" => "64 位",
        "arm64" => "ARM64",
        "arm" => "ARM",
        _ => "未知架构的",
    };
    let kind = if pe.dll {
        "DLL"
    } else if pe.gui() {
        "窗口程序"
    } else {
        "命令行程序"
    };
    // 中文和英文、数字之间留空格
    let gap = if bits.ends_with(|c: char| c.is_ascii_alphanumeric())
        || kind.starts_with(|c: char| c.is_ascii_alphanumeric())
    {
        " "
    } else {
        ""
    };
    let mut s = format!("{bits}{gap}{kind}");
    if pe.dotnet {
        s += "，.NET";
    }
    if let Some(p) = pe.product() {
        s += &format!("，{p}");
    }
    if !i.graphics_apis.is_empty() {
        s += &format!("，用 {}", i.graphics_apis.join("、"));
    }
    s
}

fn installer_name(kind: &str) -> &str {
    match kind {
        "inno" => "Inno Setup",
        "nsis" => "NSIS",
        "installshield" => "InstallShield",
        "wix-burn" => "WiX",
        other => other,
    }
}

/// 不能打开的程序：说清楚为什么。能打开时返回 PE 信息。
pub(crate) fn refuse(i: &Inspection) -> Result<&pe::PeInfo> {
    let Some(pe) = i.pe() else {
        bail!(
            "这是 {}。Mac 上的 Wine 只能运行 32 位和 64 位的 Windows 程序；DOS 游戏可以用 DOSBox 这类模拟器",
            describe(i)
        );
    };
    if pe.dll {
        bail!("这是 DLL（给别的程序用的库），不能单独运行");
    }
    match pe.arch.as_str() {
        "i386" | "x86_64" => {}
        "arm64" | "arm" => bail!("这是 ARM 版的 Windows 程序，现在只能运行 x86 和 x64 程序；找一下这个程序的 x64 版"),
        other => bail!("不认识这个程序的 CPU 架构（{other}）"),
    }
    if !i.anti_cheat.is_empty() {
        bail!(
            "这个游戏带 {} 反作弊，现在不支持：反作弊程序不认 Wine，进不了游戏，还可能被当成作弊封号",
            i.anti_cheat.join("、")
        );
    }
    Ok(pe)
}

/// 认出光盘防拷贝时的提示（ADR 0074）：只提示，照样能装能运行；不提任何绕过的办法（LEGAL.md）。
fn copy_protection_note(found: &[&str], on_disc: bool) -> String {
    format!(
        "{}有 {} 防拷贝的标记文件：这类防拷贝要装 Windows 驱动，Wine 对它的支持不完整，能装上，但游戏可能启动不了，\
         或者说找不到光盘（Keainie 不做任何绕过）。这个游戏在 Steam、GOG 这类商店有重新发行的版本的话，那种版本一般不用光盘",
        if on_disc { "光盘上" } else { "程序旁边" },
        found.join("、")
    )
}

/// program 已经规范化。确定了所属环境后，配置读不了也不能改按新程序处理。
fn env_containing(home: &Home, program: &Path) -> Result<Option<EnvConfig>> {
    let root = match home.envs().canonicalize() {
        Ok(root) => root,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("无法定位环境目录 {}", home.envs().display())),
    };
    let Ok(relative) = program.strip_prefix(root) else { return Ok(None) };
    // 直接放在 envs 下的文件没有所属环境。
    let Some(parent) = relative.parent() else { return Ok(None) };
    let Some(name) = parent.iter().next().and_then(|n| n.to_str()) else { return Ok(None) };
    EnvConfig::load(&home.env_dir(name)?).map(Some)
}

/// 新环境的名字：产品名或文件名，去掉 setup、版本号这类词，只留字母、数字和 -；重名时加 -2、-3。
fn new_env_name(home: &Home, path: &Path, i: Option<&Inspection>) -> String {
    let product = i.and_then(|i| i.pe()).and_then(|p| p.product()).map(slug).filter(|s| !s.is_empty());
    let stem = path.file_stem().map(|s| slug(&s.to_string_lossy())).filter(|s| !s.is_empty());
    let base = product.or(stem).unwrap_or_else(|| "app".into());
    let taken = |n: &str| home.env_dir(n).map(|d| d.join(env::CONFIG_FILE).exists()).unwrap_or(true);
    if !taken(&base) {
        return base;
    }
    (2..1000)
        .map(|k| format!("{base}-{k}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{base}-{}", std::process::id()))
}

fn slug(s: &str) -> String {
    const DROP: &[&str] = &["setup", "installer", "install", "x64", "x86", "win64", "win32", "amd64", "64bit", "32bit"];
    let words: Vec<String> = s
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
        .map(|w| w.trim_matches('.').to_ascii_lowercase())
        .filter(|w| !w.is_empty())
        .map(|w| {
            // SteamSetup → steam
            ["setup", "installer", "install"]
                .iter()
                .find_map(|suf| w.strip_suffix(suf).filter(|r| !r.is_empty()).map(str::to_string))
                .unwrap_or(w)
        })
        .filter(|w| !DROP.contains(&w.as_str()) && !is_version(w))
        .collect();
    let mut out = words.join("-");
    out.truncate(40);
    out.trim_matches(|c| c == '-' || c == '.').to_string()
}

/// 1.2.3、v2.0.1 这样的版本号（至少有一个点）。
fn is_version(w: &str) -> bool {
    let w = w.strip_prefix('v').unwrap_or(w);
    w.contains('.') && w.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_kinds() {
        let k = |name: &str| kind_of(Path::new(name));
        assert_eq!(k("/a/Setup.EXE").unwrap(), Kind::Exe);
        assert_eq!(k("/a/x.msi").unwrap(), Kind::Msi);
        assert_eq!(k("/a/x.MSP").unwrap(), Kind::Msp);
        assert_eq!(k("/a/run.bat").unwrap(), Kind::Batch);
        assert_eq!(k("/a/run.cmd").unwrap(), Kind::Batch);
        assert_eq!(k("/a/help.chm").unwrap(), Kind::Chm);
        assert_eq!(k("/a/Steam.lnk").unwrap(), Kind::Lnk);
        assert_eq!(k("/a/Game Disc.ISO").unwrap(), Kind::Iso);
        assert_eq!(k("/a/fix.REG").unwrap(), Kind::Reg);
        assert_eq!(k("/a/hello.VBS").unwrap(), Kind::Script);
        for a in ["/a/g.zip", "/a/g.7Z", "/a/g.rar"] {
            assert_eq!(k(a).unwrap(), Kind::Archive);
        }
        for (name, why) in [
            ("x.scr", "屏幕保护"),
            ("x.dll", "DLL"),
            ("x.sys", "驱动"),
            ("x.inf", "驱动"),
            ("x.msix", "Store"),
            ("x.img", "映像"),
            ("x.cab", "cab"),
            ("x.vbe", "加密"),
            ("x.jse", "加密"),
            ("x.wsf", "Windows 脚本文件"),
            ("x.js", "JavaScript"),
            ("x.msu", "更新包"),
            ("x.appref-ms", "ClickOnce"),
            ("x.application", "ClickOnce"),
            ("x.hta", "mshta"),
            ("x.pif", "DOS"),
            ("x.txt", "不认识 .txt"),
            ("README", "没有扩展名"),
        ] {
            let e = k(name).unwrap_err().to_string();
            assert!(e.contains(why), "{name}: {e}");
        }
    }

    /// Keainie.app 登记的扩展名和 `kind_of` 一致：登记了的要么能打开、要么有说明；.js 不登记；排名按 ADR 0066。
    #[test]
    fn app_file_types_match_open() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/macos");
        let plist = std::fs::read_to_string(dir.join("Info.plist")).unwrap();
        let after = |s: &str, key: &str| s.split_once(key).map(|(_, rest)| rest.to_string());
        let mut ranks = std::collections::HashMap::new();
        for d in plist.split("<dict>").skip(2) {
            let d = d.split("</dict>").next().unwrap();
            let rank = after(d, "<key>LSHandlerRank</key>").unwrap();
            let rank = rank.split("<string>").nth(1).unwrap().split("</string>").next().unwrap().to_string();
            let Some(exts) = after(d, "<key>CFBundleTypeExtensions</key>") else { continue };
            let exts = exts.split("</array>").next().unwrap();
            for e in exts.split("<string>").skip(1) {
                ranks.insert(e.split("</string>").next().unwrap().to_string(), rank.clone());
            }
        }
        let swift = std::fs::read_to_string(dir.join("main.swift")).unwrap();
        let line = swift.lines().find(|l| l.starts_with("let openableTypes")).unwrap();
        let openable: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        for (ext, rank) in &ranks {
            match kind_of(Path::new(&format!("/a/x.{ext}"))) {
                Ok(_) => assert!(openable.contains(&ext.as_str()), "{ext} 能打开，「选择程序…」里也要有"),
                Err(e) => {
                    let e = e.to_string();
                    assert!(!e.contains("不认识"), "{ext}: {e}");
                    assert_eq!(rank, "Alternate", "{ext} 打不开，只该排 Alternate");
                }
            }
        }
        for ext in &openable {
            assert!(kind_of(Path::new(&format!("/a/x.{ext}"))).is_ok(), "{ext}");
        }
        assert!(!ranks.contains_key("js"), ".js 在 Mac 上是 JavaScript 源码，不登记");
        for (ext, rank) in [("reg", "Default"), ("vbs", "Default"), ("rar", "Alternate"), ("hta", "Alternate")] {
            assert_eq!(ranks.get(ext).map(String::as_str), Some(rank), "{ext}");
        }
    }

    /// 测试用的计划：已有的环境 e，什么都不用装。
    fn bare_plan(kind: Kind, program: &str) -> Plan {
        Plan {
            program: PathBuf::from(program),
            kind,
            env: "e".into(),
            env_state: "existing",
            reason: "opened-before",
            runtime: "r".into(),
            graphics: GraphicsBackend::Auto,
            install_runtime: None,
            install_dxmt: false,
            notes: vec![],
            inspection: None,
            shortcut: None,
            target: None,
            disc: None,
            archive: None,
            registry: None,
            installer: false,
            document: None,
        }
    }

    #[test]
    fn open_a_mac_file_with_a_windows_program() {
        // keainie open <文件> --with <程序>（B61b，ADR 0107）：文件所在的文件夹映射成盘符，Windows 路径作为最后一个参数
        use std::fs;
        let dir = std::env::temp_dir().join(format!("keainie-with-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (root, user) = (dir.join("keainie"), dir.join("user"));
        fs::create_dir_all(root.join("envs")).unwrap();
        let home = Home::at(&root);
        let prefix = root.join("envs/e/prefix");
        fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        fs::create_dir_all(prefix.join("drive_c/users/user/Documents")).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        let docs = user.join("Documents/报告 2026");
        fs::create_dir_all(&docs).unwrap();
        let doc = docs.join("a b & c.txt");
        fs::write(&doc, b"hi").unwrap();

        let exe = || bare_plan(Kind::Exe, "/g/notepad.exe");
        let p = exe().with_document(&home, &user, &doc).unwrap();
        assert_eq!(p.document.as_deref(), Some(doc.canonicalize().unwrap().as_path()));
        assert!(p.notes.iter().any(|n| n.contains("报告 2026") && n.contains("盘符")), "{:?}", p.notes);
        let l = p.launch(&prefix).unwrap();
        assert_eq!(
            (l.program.as_str(), l.args.clone(), l.cwd),
            ("/g/notepad.exe", vec![r"Y:\a b & c.txt".to_string()], None)
        );
        assert_eq!(fs::read_link(prefix.join("dosdevices/y:")).unwrap(), docs.canonicalize().unwrap());
        // 同一个文件夹再打开一次用同一个盘符，不再加
        let l = exe().with_document(&home, &user, &doc).unwrap().launch(&prefix).unwrap();
        assert_eq!(l.args, [r"Y:\a b & c.txt"]);
        assert!(!prefix.join("dosdevices/x:").exists());
        // 环境 C 盘里的文件不加盘符
        let inside = prefix.join("drive_c/users/user/Documents/x.txt");
        fs::write(&inside, b"x").unwrap();
        let l = exe().with_document(&home, &user, &inside).unwrap().launch(&prefix).unwrap();
        assert_eq!(l.args, [r"C:\users\user\Documents\x.txt"]);
        // 快捷方式：原来的参数在前，文件在最后
        let mut lnk = bare_plan(Kind::Lnk, "/e/prefix/drive_c/G.lnk");
        lnk.target = Some(PathBuf::from("/e/prefix/drive_c/G/g.exe"));
        lnk.shortcut = Some(Shortcut { arguments: Some("-a".into()), ..Default::default() });
        let l = lnk.with_document(&home, &user, &doc).unwrap().launch(&prefix).unwrap();
        assert_eq!(l.args, ["-a", r"Y:\a b & c.txt"]);

        let err = |r: Result<Plan>| r.err().map(|e| format!("{e:#}")).unwrap_or_default();
        // 只有程序能用来打开文件
        let e = err(bare_plan(Kind::Msi, "/a/x.msi").with_document(&home, &user, &doc));
        assert!(e.contains("--with 后面要是 Windows 程序"), "{e}");
        // 不存在的文件、文件夹
        assert!(err(exe().with_document(&home, &user, &docs.join("nope.txt"))).contains("找不到"));
        assert!(err(exe().with_document(&home, &user, &docs)).contains("不是文件"));
        // 直接放在用户主目录里的文件：不把整个主目录交给 Windows 程序
        let loose = user.join("loose.txt");
        fs::write(&loose, b"x").unwrap();
        let e = err(exe().with_document(&home, &user, &loose));
        assert!(e.contains("用户主目录") && e.contains("挪到"), "{e}");
        // Keainie 的数据目录里的文件（环境以外）也不行
        fs::create_dir_all(root.join("logs")).unwrap();
        fs::write(root.join("logs/x.log"), b"x").unwrap();
        let e = err(exe().with_document(&home, &user, &root.join("logs/x.log")));
        assert!(e.contains("Keainie 的数据目录"), "{e}");
        // 文件名换不成普通 Windows 文件名
        let odd = docs.join("a:b.txt");
        fs::write(&odd, b"x").unwrap();
        assert!(err(exe().with_document(&home, &user, &odd)).contains("请改名"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn plan_says_whether_it_installs() {
        // Keainie.app 只给安装包加 --create-launcher（B60，ADR 0103），靠的是计划里的 installer
        let bare = |kind: Kind| bare_plan(kind, "/a/x");
        assert!(bare(Kind::Msi).is_installer());
        assert!(!bare(Kind::Exe).is_installer());
        assert!(!bare(Kind::Batch).is_installer());
        let json = serde_json::to_value(bare(Kind::Msi).with_installer_flag()).unwrap();
        assert_eq!(json["installer"], true);
    }

    #[test]
    fn launch_commands_per_kind() {
        let plan = bare_plan;
        // 不存在的前缀：按默认的 Z: 换算
        let prefix = Path::new("/nonexistent-keainie-prefix");
        let l = plan(Kind::Msi, "/Users/a/Down loads/x.msi").launch(prefix).unwrap();
        assert_eq!(
            (l.program.as_str(), l.args.clone()),
            ("msiexec", vec!["/i".into(), r"Z:\Users\a\Down loads\x.msi".to_string()])
        );
        assert_eq!(l.cwd, Some(PathBuf::from("/Users/a/Down loads")));
        let name = "中文 O'Brien & 100% ^.msi";
        let l = plan(Kind::Msi, &format!("/p/{name}")).launch(prefix).unwrap();
        assert_eq!(l.args, ["/i".to_string(), format!("Z:\\p\\{name}")]);
        assert!(plan(Kind::Msi, "/p/a\"b.msi").launch(prefix).is_err_and(|e| e.to_string().contains("请改名")));
        let l = plan(Kind::Msp, "/p/x.msp").launch(prefix).unwrap();
        assert_eq!(l.args, ["/p", r"Z:\p\x.msp"]);
        // 批处理直接交给 Wine（它会加 cmd /s/c 和引号），路径原样
        let l = plan(Kind::Batch, "/g/a & b (1)/run.bat").launch(prefix).unwrap();
        assert_eq!((l.program.as_str(), l.args.len(), l.cwd), ("/g/a & b (1)/run.bat", 0, None));
        // VBScript 交给 wscript，在脚本所在的文件夹运行
        let l = plan(Kind::Script, "/g/a b/t.vbs").launch(prefix).unwrap();
        assert_eq!((l.program.as_str(), l.args.clone()), ("wscript", vec![r"Z:\g\a b\t.vbs".to_string()]));
        assert_eq!(l.cwd, Some(PathBuf::from("/g/a b")));
        let l = plan(Kind::Chm, "/g/h.chm").launch(prefix).unwrap();
        assert_eq!((l.program.as_str(), l.args.clone()), ("hh", vec![r"Z:\g\h.chm".to_string()]));
        let l = plan(Kind::Exe, "/g/game.exe").launch(prefix).unwrap();
        assert_eq!((l.program.as_str(), l.args.len(), l.cwd), ("/g/game.exe", 0, None));
        let mut p = plan(Kind::Lnk, "/e/prefix/drive_c/users/Public/Desktop/G.lnk");
        p.target = Some(PathBuf::from("/e/prefix/drive_c/G/g.exe"));
        p.shortcut = Some(Shortcut {
            target: Some(r"C:\G\g.exe".into()),
            working_dir: Some(r"C:\nowhere".into()),
            arguments: Some(r#"-a "b c""#.into()),
            ..Default::default()
        });
        let l = p.launch(prefix).unwrap();
        assert_eq!(
            (l.program.as_str(), l.args.clone()),
            ("/e/prefix/drive_c/G/g.exe", vec!["-a".into(), "b c".to_string()])
        );
        // 工作目录不存在时用程序所在的文件夹
        assert_eq!(l.cwd, None);
        // 光盘防拷贝的提示：说清哪种、说清只是可能启动不了，不提绕过
        let n = copy_protection_note(&["SafeDisc", "TAGES"], true);
        assert!(n.starts_with("光盘上有 SafeDisc、TAGES 防拷贝") && n.contains("不做任何绕过"), "{n}");
        assert!(!n.contains("免") && !n.contains("破解") && !n.contains("crack"), "{n}");
        assert!(copy_protection_note(&["SecuROM"], false).starts_with("程序旁边有 SecuROM"));
        // 光盘：运行光盘上的程序，带 autorun.inf 的参数，在光盘根目录运行
        let mut p = plan(Kind::Iso, "/Users/a/Game Disc.iso");
        p.disc = Some(Disc {
            mount: "/Volumes/GAMEDISC".into(),
            program: "/Volumes/GAMEDISC/Setup/SETUP.EXE".into(),
            args: vec!["/auto".into()],
            autorun: true,
            newly_mounted: true,
        });
        let l = p.launch(prefix).unwrap();
        assert_eq!(
            (l.program.as_str(), l.args.clone(), l.cwd),
            ("/Volumes/GAMEDISC/Setup/SETUP.EXE", vec!["/auto".to_string()], Some(PathBuf::from("/Volumes/GAMEDISC")))
        );
        // 注册表文件：reg import 它的 Windows 路径
        let l = plan(Kind::Reg, "/Users/a/fix.reg").launch(prefix).unwrap();
        assert_eq!(
            (l.program.as_str(), l.args.clone()),
            ("reg", vec!["import".into(), r"Z:\Users\a\fix.reg".to_string()])
        );
        // 压缩包：运行解压出来的程序，在它所在的文件夹
        let mut p = plan(Kind::Archive, "/Users/a/Downloads/Game.7z");
        assert!(p.launch(prefix).is_err(), "还没定下来运行哪个程序");
        p.target = Some("/Users/a/Downloads/Game/Game.exe".into());
        let l = p.launch(prefix).unwrap();
        assert_eq!((l.program.as_str(), l.args.len(), l.cwd), ("/Users/a/Downloads/Game/Game.exe", 0, None));
    }

    #[test]
    fn dos_com_files() {
        let dir = std::env::temp_dir().join(format!("keainie-com-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("game.com"), [0xB4, 0x09, 0xCD, 0x21]).unwrap();
        std::fs::write(dir.join("mz.COM"), b"MZ\x90\0").unwrap();
        std::fs::write(dir.join("empty.com"), b"").unwrap();
        std::fs::write(dir.join("x.exe"), [0xB4, 0x09]).unwrap();
        assert!(is_dos_com(&dir.join("game.com")));
        assert!(is_dos_com(&dir.join("empty.com")));
        assert!(!is_dos_com(&dir.join("mz.COM")));
        // exe 不按这条规则（交给 pe::inspect 报错）
        assert!(!is_dos_com(&dir.join("x.exe")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn msi_environment_ownership() {
        use std::fs;

        let dir = std::env::temp_dir().join(format!("keainie-msi-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let home = Home::at(&dir);
        let msi = |folder: PathBuf| {
            fs::create_dir_all(&folder).unwrap();
            let file = folder.join("demo.msi");
            fs::write(&file, b"demo").unwrap();
            file.canonicalize().unwrap()
        };
        let outside = msi(dir.join("envs-other"));
        assert_eq!(env_containing(&home, &outside).unwrap(), None);
        assert!(!home.envs().exists());

        let good = home.env_dir("good").unwrap();
        let inside = msi(good.join("prefix/drive_c"));
        let cfg = EnvConfig::new("good", "test").unwrap();
        cfg.save(&good).unwrap();
        assert_eq!(env_containing(&home, &inside).unwrap(), Some(cfg));

        let mut newer = EnvConfig::new("newer", "test").unwrap();
        newer.schema = env::SCHEMA + 1;
        for (name, data, reason) in
            [("broken", b"{".to_vec(), "格式不对"), ("newer", serde_json::to_vec(&newer).unwrap(), "请先升级 Keainie")]
        {
            let root = home.env_dir(name).unwrap();
            let file = msi(root.join("prefix/drive_c"));
            let config = root.join(env::CONFIG_FILE);
            fs::write(&config, &data).unwrap();
            let err = super::plan(&home, &file, false, None).unwrap_err().to_string();
            assert!(err.contains(&config.display().to_string()) && err.contains(reason), "{err}");
            assert_eq!(fs::read(config).unwrap(), data);
        }
        assert_eq!(env_containing(&home, &outside).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn env_names_come_from_the_product() {
        assert_eq!(slug("Steam"), "steam");
        assert_eq!(slug("SteamSetup"), "steam");
        assert_eq!(slug("MyGame-Setup-1.2.3"), "mygame");
        assert_eq!(slug("Portal 2"), "portal-2");
        assert_eq!(slug("GOG Galaxy Installer v2.0.75"), "gog-galaxy");
        // 文件名（去掉 .exe 以后）
        assert_eq!(slug("setup_witcher3_x64_4.04"), "witcher3");
        assert_eq!(slug("原神"), "");
        assert_eq!(slug("..hidden.."), "hidden");
        assert!(slug(&"a".repeat(100)).len() <= 40);
        // 结果都是合法的环境名
        for s in ["Steam", "Portal 2", "a b c", "x.y.z"] {
            keainie_core::paths::validate_name(&slug(s)).unwrap();
        }
    }
}
