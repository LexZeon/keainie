// SPDX-License-Identifier: LGPL-2.1-or-later
//! 运行时带着 Mono 时，装软件的程序和 .NET 程序常查的那几处怎么答：登记项（[`KEYS`]）、`C:\Windows\Microsoft.NET\Framework{,64}`
//! 下面有哪些文件。没有 Mono 时一样都不摆：答了「有」就要开得了 .NET 程序。
//!
//! 有哪些键、值是什么种类、怎么写，照真 Windows Server 2025 的答案（`tools/nt-answers/dotnet.c`）。装的是哪一版照我们报的 Windows 10 22H2：
//! 文档「How to determine which .NET Framework versions are installed」的表里它自带 4.8，`Release` 是 528372（文档说认版本只看它）；
//! `Version` 文档没写，照同一批文件自己的版本号 4.8.4084。3.5 那几把（2.0、3.0、3.5）在 Windows 10 上要另外打开，
//! 这里一直有：Mono 拿 4.x 的那一套跑老程序，不用另装。Workflow Foundation 没有，它的那把不写。

use crate::system_keys::Cell::{Number, Text};
use crate::system_keys::Table;

/// 文档「How to determine which .NET Framework versions are installed」：Windows 10 2004 到 22H2 自带的 4.8
const RELEASE: u32 = 528_372;
const VERSION: &str = "4.8.04084";

/// 都在 HKEY_LOCAL_MACHINE 下面。路径写的是 64 位的，32 位程序看到的那一份换成 `Framework`（[`narrow_text`]）
pub(crate) const KEYS: Table = &[
    (
        r"SOFTWARE\Microsoft\.NETFramework",
        &[
            ("InstallRoot", Text(r"C:\Windows\Microsoft.NET\Framework64\")),
            ("Enable64Bit", Number(1)),
            ("UseRyuJIT", Number(1)),
        ],
    ),
    (r"SOFTWARE\Microsoft\.NETFramework\policy\v2.0", &[("50727", Text("50727-50727"))]),
    (r"SOFTWARE\Microsoft\.NETFramework\policy\v4.0", &[("30319", Text("30319-30319"))]),
    (
        r"SOFTWARE\Microsoft\.NETFramework\policy\Upgrades",
        &[("2.0.50727", Text("1.0.0-2.0.50727")), ("4.0.30319", Text("4.0.0-4.0.30319"))],
    ),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\Client", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\Default", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0,Profile=Client", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0.1", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0.1,Profile=Client", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0.2", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0.2,Profile=Client", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0.3", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.0.3,Profile=Client", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.5", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.5.1", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.5.2", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.5.3", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.6", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.6.1", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.6.2", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.7", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.7.1", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.7.2", &[]),
    (r"SOFTWARE\Microsoft\.NETFramework\v4.0.30319\SKUs\.NETFramework,Version=v4.8", &[]),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v2.0.50727",
        &[
            ("CBS", Number(1)),
            ("Increment", Text("4927")),
            ("Install", Number(1)),
            ("OCM", Number(1)),
            ("SP", Number(2)),
            ("Version", Text("2.0.50727.4927")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v2.0.50727\1033",
        &[("CBS", Number(1)), ("Increment", Text("4927")), ("SP", Number(2)), ("Version", Text("2.0.50727.4927"))],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.0",
        &[
            ("CBS", Number(1)),
            ("Increment", Text("4926")),
            ("Install", Number(1)),
            ("SP", Number(2)),
            ("Version", Text("3.0.30729.4926")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.0\Setup",
        &[("InstallSuccess", Number(1)), ("Version", Text("3.0.30729.4926"))],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.0\Setup\1033",
        &[
            ("CBS", Number(1)),
            ("Increment", Text("4926")),
            ("Install", Number(1)),
            ("InstallSuccess", Number(1)),
            ("SP", Number(2)),
            ("Version", Text("3.0.30729.4926")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.0\Setup\Windows Communication Foundation",
        &[("InstallSuccess", Number(1)), ("Version", Text("3.0.4506.4926"))],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.0\Setup\Windows Presentation Foundation",
        &[
            ("", Text("WPF v3.0.6920.4902")),
            ("InstallSuccess", Number(1)),
            ("ProductVersion", Text("3.0.6920.4902")),
            ("Version", Text("3.0.6920.4902")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5",
        &[
            ("CBS", Number(1)),
            ("Install", Number(1)),
            ("InstallPath", Text(r"C:\Windows\Microsoft.NET\Framework64\v3.5\")),
            ("SP", Number(1)),
            ("Version", Text("3.5.30729.4926")),
        ],
    ),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5\1033",
        &[("CBS", Number(1)), ("Install", Number(1)), ("SP", Number(1)), ("Version", Text("3.5.30729.4926"))],
    ),
    (r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Client", FOUR),
    (r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Client\1033", FOUR_ENGLISH),
    (r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full", FOUR),
    (r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full\1033", FOUR_ENGLISH),
    (r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4.0", &[("", Text("deprecated"))]),
    (
        r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v4.0\Client",
        &[("Install", Number(1)), ("Version", Text("4.0.0.0"))],
    ),
];

const FOUR: &[(&str, crate::system_keys::Cell)] = &[
    ("CBS", Number(1)),
    ("Install", Number(1)),
    ("InstallPath", Text(r"C:\Windows\Microsoft.NET\Framework64\v4.0.30319\")),
    ("Release", Number(RELEASE)),
    ("Servicing", Number(0)),
    ("TargetVersion", Text("4.0.0")),
    ("Version", Text(VERSION)),
];

const FOUR_ENGLISH: &[(&str, crate::system_keys::Cell)] = &[
    ("CBS", Number(1)),
    ("Install", Number(1)),
    ("Release", Number(RELEASE)),
    ("Servicing", Number(0)),
    ("TargetVersion", Text("4.0.0")),
    ("Version", Text(VERSION)),
];

/// 32 位程序看到的那一份里没有的（真 Windows 的 32 位那边也没有）
pub(crate) const WIDE_ONLY: [&str; 2] = ["Enable64Bit", "UseRyuJIT"];

/// 32 位程序看到的那一份写的是 32 位的文件夹
pub(crate) fn narrow_text(text: &str) -> String {
    text.replace(r"\Microsoft.NET\Framework64\", r"\Microsoft.NET\Framework\")
}

/// 两个系统文件夹（64 位、32 位的），从 C: 的根算起
pub const FOLDERS: [&str; 2] = [r"windows\Microsoft.NET\Framework64", r"windows\Microsoft.NET\Framework"];

/// 真 Windows 的 `Framework64\v4.0.30319` 里有的程序集放在哪（`tools/nt-answers/dotnet.c` 列过）：WPF 那几个在 `WPF` 里，别的直接在里面；
/// 编译的程序、安装包拿它们的完整路径当引用。Mono 自己的那些（`Mono.*`、`I18N.*`）不是它的，None
pub fn assembly_folder(name: &str) -> Option<&'static str> {
    const WPF: [&str; 11] = [
        "Presentation",
        "ReachFramework",
        "System.Printing",
        "System.Speech",
        "System.Windows.Controls.Ribbon",
        "System.Windows.Input.Manipulations",
        "System.Windows.Presentation",
        "UIAutomation",
        "WindowsBase",
        "WindowsFormsIntegration",
        "wpfgfx",
    ];
    const PLAIN: [&str; 6] = ["System", "Microsoft.", "mscorlib", "Accessibility", "CustomMarshalers", "SMDiagnostics"];
    if !name.to_ascii_lowercase().ends_with(".dll") {
        None
    } else if WPF.iter().any(|head| name.starts_with(head)) {
        Some("WPF")
    } else {
        PLAIN.iter().any(|head| name.starts_with(head)).then_some("")
    }
}

/// wine-mono 自己的清单（`support/dotnetfakedlls.inf`）说运行时的哪些 dll、小工具要在哪个文件夹里也有一份：（文件夹，文件），
/// 文件夹从 `Microsoft.NET\` 往后算。`section` 是 `FakeDlls`（32 位的）、`FakeDlls64`
pub fn stand_ins(inf: &str, section: &str) -> Vec<(String, String)> {
    let mut here = false;
    let mut found = Vec::new();
    for line in inf.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[') {
            here = name.trim_end_matches(']').eq_ignore_ascii_case(section);
        } else if here {
            // 10 是 Windows 文件夹（文档「Using Dirids」）
            let mut parts = line.splitn(3, ',');
            let (Some("10"), Some(folder), Some(file)) = (parts.next(), parts.next(), parts.next()) else { continue };
            if let Some(folder) = folder.strip_prefix(r"Microsoft.NET\") {
                found.push((folder.to_string(), file.trim().to_string()));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assemblies_go_where_windows_keeps_them() {
        for (name, want) in [
            ("System.dll", Some("")),
            ("System.Windows.Forms.dll", Some("")),
            ("mscorlib.dll", Some("")),
            ("PresentationFramework.Aero2.dll", Some("WPF")),
            ("WindowsBase.dll", Some("WPF")),
            ("Mono.Cairo.dll", None),
            ("System.dll.config", None),
        ] {
            assert_eq!(assembly_folder(name), want, "{name}");
        }
    }

    #[test]
    fn the_list_of_stand_ins_is_read_by_section() {
        let inf = "; x\r\n[version]\r\nsignature=\"$CHICAGO$\"\r\n[FakeDlls]\r\n\
                   10,Microsoft.NET\\Framework\\v4.0.30319,ngen.exe\r\n11,,other.dll\r\n[FakeDlls64]\r\n\
                   10,Microsoft.NET\\Framework64\\v3.0\\windows communication foundation,servicemodelreg.exe\r\n";
        assert_eq!(stand_ins(inf, "FakeDlls"), [(r"Framework\v4.0.30319".into(), "ngen.exe".into())]);
        let wide = stand_ins(inf, "fakedlls64");
        assert_eq!(wide, [(r"Framework64\v3.0\windows communication foundation".into(), "servicemodelreg.exe".into())]);
        assert!(stand_ins(inf, "None").is_empty());
    }
}
