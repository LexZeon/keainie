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
use keainie_core::{env, msi, winpath, EnvConfig, GraphicsBackend, Home, Runtime};

use crate::archive::{self, Unpacked};
use crate::disc::{self, Disc};
use crate::recovery::Advice;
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
        "scr" => bail!(tr!("open.plan.screen_saver")),
        "dll" | "ocx" => bail!(tr!("open.plan.dll")),
        "sys" | "drv" => bail!(tr!("open.plan.driver")),
        "inf" => bail!(tr!("open.plan.inf")),
        "cpl" => bail!(tr!("open.plan.control_panel")),
        "appx" | "msix" | "appxbundle" | "msixbundle" => bail!(tr!("open.plan.store_package")),
        "img" => bail!(tr!("open.plan.img")),
        "cab" => bail!(tr!("open.plan.cab")),
        // 下面这些按 ADR 0066：Wine 里实测或者看源码确认运行不了的，说明为什么
        "vbe" | "jse" => {
            let plain = if ext == "jse" { ".js" } else { ".vbs" };
            bail!(tr!("open.plan.encoded_script", ext, plain))
        }
        "wsf" => bail!(tr!("open.plan.wsf")),
        "js" => bail!(tr!("open.plan.javascript")),
        "msu" => bail!(tr!("open.plan.update_package")),
        "appref-ms" | "application" => bail!(tr!("open.plan.clickonce", ext)),
        "hta" => bail!(tr!("open.plan.hta")),
        "pif" => bail!(tr!("open.plan.pif")),
        "" => bail!(tr!("open.plan.no_extension", path.display())),
        other => bail!(tr!("open.plan.unknown_extension", other)),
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
    /// 走了以后要不要看它装了什么：Keainie.app 据此建 Mac 启动器（B60，ADR 0103）。安装包（.msi 或者认得出的安装程序）要；
    /// 底座的环境里不管认不认得出都要，它放没放快捷方式一看就知道（ADR 0320）。
    pub installer: bool,
    /// 认得出是安装包：没装完就关了的，只有它才能说「没有装完」。认不出的可能是个游戏，那是出错了
    pub recognized_installer: bool,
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
    /// 用户给的文件夹（[`keainie_core::runtime::LaunchRequest`]）：打开的文件在的那个、光盘、解开的压缩包
    pub share: Vec<PathBuf>,
}

/// 看文件、选环境，不改任何东西。例外：光盘映像要先只读挂载，才能看光盘上有什么；
/// 压缩包在 `unpack` 时解压（`--dry-run` 只看目录）。`env` 是用户指定的环境（只用于 .reg）。
pub fn plan(home: &Home, path: &Path, unpack: bool, env: Option<&str>) -> Result<Plan> {
    let program =
        path.canonicalize().with_context(|| Advice::File.reason(tr!("open.plan.not_found", path.display())))?;
    if !program.is_file() {
        bail!(Advice::File.reason(tr!("open.plan.not_file", program.display())));
    }
    let kind = kind_of(&program).map_err(|e| Advice::File.described(e))?;
    if env.is_some() && kind != Kind::Reg {
        bail!(tr!("open.plan.env_for_reg"));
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
                bail!(Advice::Arch.reason(tr!("open.plan.dos_com")));
            }
            Some(pe::inspect(&program)?)
        }
        Kind::Lnk => {
            let mut s = lnk::read(&program)?;
            let Some(cfg) = &inside else {
                match s.target.as_deref() {
                    Some(t) => bail!(tr!("open.plan.shortcut_outside_target", t)),
                    None => bail!(tr!("open.plan.shortcut_outside")),
                }
            };
            // ADR 0353、[MS-SHLLINK] EnvironmentVariableDataBlock。仅底座使用固定的用户目录。
            // 与自动建图标共用路径规则；参数原样交给程序，不展开其中的变量。
            let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
            if keainie_wine::base::made_by(&prefix) == Some(keainie_core::RuntimeKind::Base) {
                for path in [&mut s.target, &mut s.working_dir].into_iter().flatten() {
                    *path = crate::shortcuts::expanded(path);
                }
            }
            let t = shortcut_target(home, cfg, &program, &s)?;
            if kind_of(&t).ok() != Some(Kind::Exe) {
                bail!(tr!("open.plan.shortcut_not_program", t.display()));
            }
            let i = pe::inspect(&t)?;
            (shortcut, target) = (Some(s), Some(t));
            Some(i)
        }
        Kind::Msi => {
            match msi::state(&program)? {
                msi::State::Whole => {}
                msi::State::Cut => bail!(Advice::Verify.reason(tr!("open.plan.cut"))),
                msi::State::Other => bail!(Advice::File.reason(tr!("open.plan.not_msi"))),
            }
            notes.push(tr!("open.plan.msi"));
            None
        }
        Kind::Msp => {
            if inside.is_none() && !opened_before(home, &program) {
                bail!(tr!("open.plan.msp_needs_environment"));
            }
            notes.push(tr!("open.plan.msp"));
            None
        }
        Kind::Batch => {
            notes.push(tr!("open.plan.batch"));
            None
        }
        Kind::Script => {
            notes.push(tr!("open.plan.vbscript"));
            None
        }
        Kind::Chm => None,
        Kind::Iso => {
            let d = disc.as_ref().with_context(|| tr!("open.plan.disc_missing"))?;
            if kind_of(&d.program).ok() != Some(Kind::Exe) {
                bail!(tr!("open.plan.disc_not_exe", d.program.display()));
            }
            let mut i = pe::inspect(&d.program)?;
            refuse(&i)?;
            // 防拷贝的文件常在光盘根目录或下一层（TAGES 的驱动在 NT\、Sys\ 里），不一定在安装程序旁边
            for p in pe::copy_protection(&d.mount, 1) {
                if !i.copy_protection.contains(&p) {
                    i.copy_protection.push(p);
                }
            }
            notes.push(tr!("open.plan.disc_mounted", d.mount.display()));
            target = Some(d.program.clone());
            Some(i)
        }
        Kind::Reg => unreachable!("上面已经处理"), // 不是界面文字
        Kind::Archive => {
            let u = archive::unpack(&program, unpack)?;
            if u.size > archive::BIG {
                notes.push(tr!("open.plan.archive_large", archive::human(u.size)));
            }
            let inspection = match (&u.program, u.extracted) {
                (Some(p), true) => {
                    let i = pe::inspect(p)?;
                    notes.push(tr!("open.plan.archive_extracted", u.dest.display()));
                    Some(i)
                }
                (Some(p), false) => {
                    notes.push(tr!("open.plan.archive_preview", u.dest.display(), p.display()));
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
    // 只用 D3D12 的程序默认走 wined3d（DXMT 的 dxgi 和 Wine 的 D3D12 配不上，ADR 0042）；环境选了我们自己写的（试验）就走它；
    // 同时导入 D3D11 的，大多能在游戏设置里选 DirectX 11，按 auto 走 DXMT 更快。
    let d3d12_only = has("d3d12") && !has("d3d11") && !has("d3d10");
    let d3d12_at = notes.len(); // 说不说、说什么要看环境选的后端，下面找到环境再填
    if let Some(i) = inspection.as_ref().filter(|i| !i.copy_protection.is_empty()) {
        notes.push(copy_protection_note(&i.copy_protection, kind == Kind::Iso));
    }
    if let Some(i) = inspection.as_ref().filter(|i| !i.anti_cheat_remind.is_empty()) {
        let name = i.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        notes.push(crate::steam::remind_note(&name, &i.anti_cheat_remind));
    }
    if let (Some(pe), Some(i)) = (pe, &inspection) {
        if !pe.gui() {
            notes.push(tr!("open.plan.console"));
        }
        if i.uninstaller {
            notes.push(tr!("open.plan.uninstaller"));
        } else if let Some(kind) = pe.installer {
            notes.push(tr!("open.plan.installer", installer_name(kind)));
        } else if i.named_like_installer {
            notes.push(tr!("open.plan.likely_installer"));
        }
    }

    // 压缩包按解压出来的程序记（以后直接双击那个程序也用同一个环境）
    let key = if kind == Kind::Archive { target.clone() } else { Some(program.clone()) };
    let found = inside.map(|cfg| (cfg, "inside-env")).or_else(|| {
        let key = key.as_deref()?;
        env::list(home).0.into_iter().find(|c| c.opened_from.as_deref() == Some(key)).map(|c| (c, "opened-before"))
    });
    // 我们自己的 D3D12 只有 64 位的，32 位的程序选了它也用不上
    let wide = pe.is_some_and(|p| p.arch == "x86_64");
    let own_d3d12 = wide && found.as_ref().is_some_and(|(cfg, _)| cfg.graphics == GraphicsBackend::KeainieD3d12);
    // 底座没有图形后端可换（ADR 0320），下面这些话都是说给 Wine 的
    let chosen = crate::choice::usable(home);
    let on_base = match &found {
        Some((cfg, _)) => {
            let dir = home.env_dir(&cfg.name).map(|d| EnvConfig::prefix_dir(&d));
            dir.is_ok_and(|p| keainie_wine::base::made_by(&p) == Some(keainie_core::RuntimeKind::Base))
        }
        None => chosen.as_ref().is_some_and(|(_, kind)| *kind == keainie_core::RuntimeKind::Base),
    };
    if has("d3d12") && !own_d3d12 && !on_base {
        let mut said = vec![if d3d12_only { tr!("open.plan.d3d12") } else { tr!("open.plan.d3d12_alternative") }];
        if wide && own_d3d12_here() {
            said.push(tr!("open.plan.d3d12_own"));
        }
        notes.splice(d3d12_at..d3d12_at, said);
    }
    let dotnet = pe.is_some_and(|p| p.dotnet);
    if dotnet && on_base {
        let id = found.as_ref().map(|(cfg, _)| &cfg.runtime).or(chosen.as_ref().map(|(id, _)| id));
        let w = crate::texts::wine_words();
        let lacking = id.and_then(|id| keainie_wine::addons::missing(home, id, Some("mono"), &w).ok());
        if let Some([addon, ..]) = lacking.as_deref() {
            notes.push(tr!("open.plan.dotnet_first", addon.pin.size_bytes >> 20));
        }
    }
    let host = keainie_core::HostInfo::probe(home.root());
    let dxmt_installed = keainie_wine::components::installed_dxmt(home).is_some();
    let plan = match found {
        Some((cfg, reason)) => {
            let rt = super::pick_runtime(home, Some(&cfg.runtime))?;
            let f = rt.info().features;
            if d3d12_only && !own_d3d12 && !on_base && cfg.graphics != GraphicsBackend::Wined3d {
                notes.push(tr!("open.plan.d3d12_backend", cfg.name, cfg.graphics.id(), cfg.name));
            }
            if dotnet && !f.mono && !on_base {
                notes.push(tr!("open.plan.missing_mono", cfg.runtime));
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
                installer: on_base,
                recognized_installer: false,
                document: None,
            }
        }
        None => {
            let default = keainie_wine::pins::DEFAULT;
            let installed =
                chosen.is_some() || home.runtimes().join(default).join(keainie_core::runtime::MANIFEST_FILE).exists();
            if !installed && !host.rosetta {
                bail!(Advice::Rosetta.reason(tr!("open.plan.rosetta_required")));
            }
            match (&chosen, crate::choice::chosen(home)) {
                (Some((id, _)), _) if on_base => notes.push(tr!("open.plan.on_base", id)),
                (None, Some(id)) => notes.push(tr!("open.plan.chosen_missing", id)),
                _ => {}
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
                runtime: chosen.map_or_else(|| default.to_string(), |(id, _)| id),
                graphics: if d3d12_only && !on_base { GraphicsBackend::Wined3d } else { GraphicsBackend::Auto },
                install_runtime: (!installed).then_some(default),
                // 默认运行时支持 DXMT；底座画图不靠它
                install_dxmt: !dxmt_installed && !d3d12_only && !on_base,
                notes,
                inspection,
                shortcut,
                target,
                disc,
                archive: unpacked,
                registry: None,
                installer: on_base,
                recognized_installer: false,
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

    /// 肯定是安装包：.msi，或者格式、文件名认得出。只有版本信息里写着的不算，做安装包的软件自己也写着 Setup
    pub fn is_certainly_installer(&self) -> bool {
        self.kind == Kind::Msi || self.inspection.as_ref().is_some_and(|i| i.installer_among_programs())
    }

    /// 把 is_installer 的结果写进 installer、recognized_installer，输出 JSON 时带上。
    pub fn with_installer_flag(mut self) -> Self {
        self.recognized_installer = self.is_installer();
        self.installer |= self.recognized_installer;
        self
    }

    /// 用这个程序打开 Mac 上的文件 `doc`（`open <文件> --with <程序>`，B61b，ADR 0107）。只有程序（exe、环境里的快捷方式）
    /// 能用来打开文件。文件所在的文件夹会映射成环境的盘符、一直留着，所以和共享盘一样：不能是用户主目录或它的上级，
    /// 不能是 Keainie 的数据目录（这个环境自己的 C 盘里的文件除外，不用映射）。
    pub fn with_document(mut self, home: &Home, mac_home: &Path, doc: &Path) -> Result<Self> {
        if !matches!(self.kind, Kind::Exe | Kind::Lnk) {
            bail!(tr!("open.document.program"));
        }
        let doc = doc.canonicalize().with_context(|| tr!("open.plan.not_found", doc.display()))?;
        if !doc.is_file() {
            bail!(tr!("open.plan.not_file", doc.display()));
        }
        if !doc.file_name().is_some_and(winpath::windows_file_name) {
            bail!(tr!("open.document.file_name", doc.display()));
        }
        let folder = doc.parent().with_context(|| tr!("open.document.no_parent"))?;
        let own_drive = home.env_dir(&self.env).ok().and_then(|d| EnvConfig::prefix_dir(&d).canonicalize().ok());
        if !own_drive.is_some_and(|c| folder.starts_with(c)) {
            keainie_core::share::shareable_with(home, mac_home, folder, &crate::texts::share_words())
                .map_err(|e| anyhow::anyhow!(tr!("open.document.cannot_share", doc.display(), e)))?;
            self.notes.push(tr!("open.document.folder_mapping", doc.display(), folder.display(), self.env));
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
        let utf8 = |p: &Path| p.to_str().map(str::to_string).with_context(|| tr!("open.launch.path_utf8", p.display()));
        let tool = |program: &str, args: Vec<String>| Launch {
            program: program.into(),
            args,
            cwd: here.clone(),
            share: vec![],
        };
        let beside = |program: &Path| program.parent().map(Path::to_path_buf).into_iter().collect();
        Ok(match self.kind {
            Kind::Exe | Kind::Batch => {
                Launch { program: utf8(&self.program)?, args: vec![], cwd: None, share: beside(&self.program) }
            }
            Kind::Msi => tool("msiexec", vec!["/i".into(), win()?]),
            Kind::Msp => tool("msiexec", vec!["/p".into(), win()?]),
            Kind::Script => tool("wscript", vec![win()?]),
            Kind::Chm => tool("hh", vec![win()?]),
            // 和 Windows 的自动播放一样，在光盘根目录运行
            Kind::Iso => {
                let d = self.disc.as_ref().with_context(|| tr!("open.launch.no_disc"))?;
                let (cwd, share) = (Some(d.mount.clone()), vec![d.mount.clone()]);
                Launch { program: utf8(&d.program)?, args: d.args.clone(), cwd, share }
            }
            Kind::Reg => tool("reg", vec!["import".into(), win()?]),
            Kind::Archive => {
                let p = self.target.as_deref().with_context(|| tr!("open.launch.no_archive_target"))?;
                Launch { program: utf8(p)?, args: vec![], cwd: None, share: beside(p) }
            }
            Kind::Lnk => {
                let s = self.shortcut.as_ref().with_context(|| tr!("open.launch.no_shortcut"))?;
                let target = self.target.as_deref().with_context(|| tr!("open.launch.no_shortcut_target"))?;
                let cwd = s.working_dir.as_deref().and_then(|w| winpath::to_mac(prefix, w)).filter(|d| d.is_dir());
                // 里面写的都不是用户给的，给的只有快捷方式这个文件：它旁边、下面的算（一整个文件夹拷过来的软件），别处的不替它开门
                let seen = winpath::to_windows(prefix, target).is_some();
                let share: Vec<PathBuf> = beside(&self.program);
                if !seen && !share.iter().any(|folder| target.starts_with(folder)) {
                    bail!(tr!("open.shortcut.outside", target.display()));
                }
                Launch {
                    share: if seen { vec![] } else { share },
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
        bail!(tr!("open.document.file_name", file.display()));
    }
    if let Some(dir) = file.parent() {
        winpath::map_folder(prefix, dir)?;
    }
    winpath::to_windows(prefix, file).with_context(|| tr!("open.launch.no_windows_path", file.display()))
}

/// 快捷方式指向的程序在 Mac 上的路径：完整路径按环境的盘符换算；没有完整路径时用相对路径（相对于快捷方式所在的文件夹）。
fn shortcut_target(home: &Home, cfg: &EnvConfig, link: &Path, s: &Shortcut) -> Result<PathBuf> {
    let prefix = EnvConfig::prefix_dir(&home.env_dir(&cfg.name)?);
    let mac = match (&s.target, &s.relative_path) {
        (Some(t), _) => winpath::to_mac(&prefix, t).with_context(|| tr!("open.shortcut.nonlocal", t))?,
        (None, Some(r)) => link.parent().with_context(|| tr!("open.shortcut.no_parent"))?.join(r.replace('\\', "/")),
        (None, None) => bail!(tr!("open.shortcut.unknown_target")),
    };
    mac.canonicalize().with_context(|| {
        let target = s.target.clone().unwrap_or_else(|| tr!("open.shortcut.fallback"));
        tr!("open.shortcut.target_missing", target)
    })
}

/// 压缩包里定不下来运行哪个程序时的说明。`preview`：还没解压。
fn ambiguous(u: &Unpacked, preview: bool) -> String {
    let d = u.dest.display();
    let what = match u.candidates.len() {
        0 => tr!("open.archive.no_exe"),
        n => tr!("open.archive.candidates", n, u.candidates.join(&tr!("open.list_separator"))),
    };
    if preview {
        tr!("open.archive.preview", d, what)
    } else {
        tr!("open.archive.extracted", d, what)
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
        let pin = keainie_wine::pins::find(id).with_context(|| tr!("open.install.missing_runtime"))?;
        if !quiet {
            println!("{}", tr!("open.install.runtime", id, keainie_wine::pins::download_bytes(pin) >> 20));
        }
        keainie_wine::install::install_with(home, pin, quiet, &super::waits(quiet), &crate::texts::wine_words())
            .with_context(|| Advice::Install.reason(pin.id.into()))?;
        super::addons_later(home, pin.id);
        plan.install_runtime = None;
    }
    if plan.install_dxmt {
        let pin = keainie_wine::components::find(keainie_wine::components::DXMT)
            .with_context(|| tr!("open.install.missing_dxmt"))?;
        if !quiet {
            println!("{}", tr!("open.install.dxmt", pin.size_bytes >> 20));
        }
        keainie_wine::components::install_with(home, pin, quiet, &super::waits(quiet), &crate::texts::wine_words())
            .with_context(|| Advice::Install.reason(pin.id.into()))?;
        plan.install_dxmt = false;
    }
    if plan.env_state == "create" {
        if !quiet {
            println!("{}", tr!("open.install.environment", plan.env));
        }
        let graphics = plan.graphics.id();
        // 压缩包记解压出来的程序：以后直接双击它也用这个环境
        let from = if plan.kind == Kind::Archive { plan.target.clone() } else { Some(plan.program.clone()) };
        let mut settings = vec!["--graphics", graphics];
        if plan.runtime != keainie_wine::pins::DEFAULT {
            settings.extend(["--runtime", &plan.runtime]);
        }
        super::create_env(home, &plan.env, &settings, from)
            .with_context(|| Advice::Install.reason(tr!("open.install.environment", plan.env)))?;
        plan.env_state = "created";
    }
    Ok(())
}

pub fn print_plan(plan: &Plan) {
    let what = match (plan.kind, &plan.inspection) {
        (Kind::Msi, _) => tr!("open.kind.msi"),
        (Kind::Msp, _) => tr!("open.kind.msp"),
        (Kind::Batch, _) => tr!("open.kind.batch"),
        (Kind::Script, _) => tr!("open.kind.script"),
        (Kind::Chm, _) => tr!("open.kind.chm"),
        (Kind::Lnk, Some(i)) => tr!(
            "open.kind.shortcut",
            plan.shortcut.as_ref().and_then(|s| s.target.as_deref()).unwrap_or("?"),
            describe(i)
        ),
        (Kind::Iso, Some(i)) => tr!(
            "open.kind.disc",
            plan.disc.as_ref().map(|d| d.program.display().to_string()).unwrap_or_default(),
            describe(i)
        ),
        (Kind::Archive, Some(i)) => tr!(
            "open.kind.archive_target",
            plan.target.as_ref().map(|t| t.display().to_string()).unwrap_or_default(),
            describe(i)
        ),
        (Kind::Archive, None) => tr!("open.kind.archive_pending"),
        (Kind::Reg, _) => tr!("open.kind.registry", plan.registry.as_ref().map(|r| r.format.as_str()).unwrap_or("?")),
        (_, Some(i)) => describe(i),
        (_, None) => "?".to_string(),
    };
    let label = if plan.kind == Kind::Reg { tr!("open.label.file") } else { tr!("open.label.program") };
    println!("{}", tr!("open.summary.file", label, plan.program.display(), what));
    if plan.kind == Kind::Reg {
        print_reg(plan);
        return;
    }
    let state = match plan.env_state {
        "create" => tr!("open.state.new"),
        "created" => tr!("open.state.created"),
        _ if plan.reason == "inside-env" => tr!("open.state.installed"),
        _ => tr!("open.state.opened"),
    };
    println!("{}", tr!("open.summary.environment", plan.env, state, plan.runtime, plan.graphics.id()));
    for n in &plan.notes {
        println!("{}", tr!("open.warning", n));
    }
}

fn print_reg(plan: &Plan) {
    match plan.env_state {
        "choose" => println!("{}", tr!("open.registry.choose")),
        _ => {
            let why = match plan.reason {
                "inside-env" => tr!("open.registry.inside"),
                "near-program" => tr!("open.registry.near"),
                _ => tr!("open.registry.chosen"),
            };
            println!("{}", tr!("open.registry.environment", plan.env, why));
        }
    }
    let Some(r) = &plan.registry else { return };
    println!("{}", tr!("open.registry.counts", r.keys, r.values, r.deleted_keys, r.deleted_values));
    for w in &r.warnings {
        println!("{}", tr!("open.warning", w));
    }
    for n in &plan.notes {
        println!("{}", tr!("open.warning", n));
    }
    for l in &r.lines {
        println!("  {l}");
    }
    if r.more > 0 {
        println!("{}", tr!("open.registry.more", r.more));
    }
}

/// .reg：选环境（不新建环境：往新环境里导入设置没有意义）、做预览。
fn reg_plan(home: &Home, program: PathBuf, env: Option<&str>) -> Result<Plan> {
    let words = crate::texts::reg_words();
    let registry = regfile::preview_with(&regfile::read_file_with(&program, &words)?, &words)?;
    let notes = Vec::new();
    let (cfg, reason) = match env {
        Some(name) => {
            let cfg = crate::load_environment(&home.env_dir(name)?)?;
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
        recognized_installer: false,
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
            Exe::Ne => tr!("open.describe.win16"),
            Exe::Le => tr!("open.describe.le"),
            _ => tr!("open.describe.dos"),
        };
    };
    let bits = match pe.arch.as_str() {
        "i386" => tr!("open.describe.x86"),
        "x86_64" => tr!("open.describe.x64"),
        "arm64" => "ARM64".to_string(),
        "arm" => "ARM".to_string(),
        _ => tr!("open.describe.unknown_arch"),
    };
    let kind = if pe.dll {
        "DLL".to_string()
    } else if pe.gui() {
        tr!("open.describe.gui")
    } else {
        tr!("open.describe.console")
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
        s += &tr!("open.describe.dotnet");
    }
    if let Some(p) = pe.product() {
        s += &tr!("open.describe.product", p);
    }
    if !i.graphics_apis.is_empty() {
        s += &tr!("open.describe.graphics", i.graphics_apis.join(&tr!("open.list_separator")));
    }
    s
}

/// 这份 Keainie 有没有带自己写的 D3D12
fn own_d3d12_here() -> bool {
    use keainie_wine::components::{app_folders, own_d3d12};
    own_d3d12(&app_folders(), &crate::texts::wine_words()).is_ok_and(|dir| dir.is_some())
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
        bail!(Advice::Arch.reason(tr!("open.refuse.legacy", describe(i))));
    };
    if pe.dll {
        bail!(Advice::File.reason(tr!("open.plan.dll")));
    }
    if !pe.complete {
        bail!(Advice::Verify.reason(tr!("open.plan.cut")));
    }
    match pe.arch.as_str() {
        "i386" | "x86_64" => {}
        "arm64" | "arm" => bail!(Advice::Arch.reason(tr!("open.refuse.arm"))),
        other => bail!(Advice::Arch.reason(tr!("open.refuse.cpu", other))),
    }
    if !i.anti_cheat.is_empty() {
        bail!(Advice::File.reason(tr!("open.refuse.anti_cheat", i.anti_cheat.join(&tr!("open.list_separator")))));
    }
    Ok(pe)
}

/// 认出光盘防拷贝时的提示（ADR 0074）：只提示，照样能装能运行；不提任何绕过的办法（LEGAL.md）。
fn copy_protection_note(found: &[&str], on_disc: bool) -> String {
    let place = if on_disc { tr!("open.protection.disc") } else { tr!("open.protection.near") };
    tr!("open.protection.notice", place, found.join(&tr!("open.list_separator")))
}

/// program 已经规范化。确定了所属环境后，配置读不了也不能改按新程序处理。
fn env_containing(home: &Home, program: &Path) -> Result<Option<EnvConfig>> {
    let root = match home.envs().canonicalize() {
        Ok(root) => root,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| tr!("open.environment.locate", home.envs().display())),
    };
    let Ok(relative) = program.strip_prefix(root) else { return Ok(None) };
    // 直接放在 envs 下的文件没有所属环境。
    let Some(parent) = relative.parent() else { return Ok(None) };
    let Some(name) = parent.iter().next().and_then(|n| n.to_str()) else { return Ok(None) };
    crate::load_environment(&home.env_dir(name)?).map(Some)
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
            recognized_installer: false,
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

        // 快捷方式不是用户给的程序：指到环境外面、又不在它自己那个文件夹里的不开，也不配盘符
        let mut away = bare_plan(Kind::Lnk, docs.join("G.lnk").to_str().unwrap());
        away.shortcut = Some(Shortcut::default());
        away.target = Some(dir.join("else/g.exe"));
        assert!(away.launch(&prefix).err().unwrap().to_string().contains("请直接双击那个程序"));
        // 和它放在一起的软件算
        away.target = Some(docs.join("bin/g.exe"));
        fs::remove_file(prefix.join("dosdevices/y:")).unwrap();
        assert_eq!(away.launch(&prefix).unwrap().share, std::slice::from_ref(&docs));
        assert!(!prefix.join("dosdevices/y:").exists());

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
        assert_eq!((&json["installer"], &json["recognized_installer"]), (&true.into(), &true.into()));
        // 底座的环境里认不出的也要看它装了什么，可是不能当它是安装包
        let game = Plan { installer: true, ..bare(Kind::Exe) }.with_installer_flag();
        assert_eq!((game.installer, game.recognized_installer), (true, false));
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
