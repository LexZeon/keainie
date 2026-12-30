// SPDX-License-Identifier: LGPL-2.1-or-later
//! B271。少了哪个 dll 时，看名字认得出是微软另外发的哪个运行库，好告诉用户装什么。
//! 名字和年份照微软公开的「Microsoft Visual C++ Redistributable latest supported downloads」
//! 「C++ binary compatibility between Visual Studio versions」和 DirectX End-User Runtime 的文件名单。
//! 只认运行库自己的文件名，不认软件。

/// Visual C++ 各版的编号和年份
const YEARS: [(&str, &str); 6] =
    [("140", "2015–2022"), ("120", "2013"), ("110", "2012"), ("100", "2010"), ("90", "2008"), ("80", "2005")];
const VISUAL_CPP: [&str; 10] =
    ["vcruntime", "vccorlib", "msvcp", "msvcr", "concrt", "vcomp", "vcamp", "mfcm", "mfc", "atl"];
const DIRECTX: [&str; 7] = ["d3dx9_", "d3dx10", "d3dx11_", "d3dcsx_", "xactengine", "x3daudio1_", "xapofx1_"];

/// `dll` 属于哪个另外发的运行库。带 d 的调试版不许再发，装运行库也补不上，不算；认不出的答 None
pub fn package(dll: &str, wide: bool) -> Option<String> {
    let name = dll.to_ascii_lowercase();
    let name = name.strip_suffix(".dll").unwrap_or(&name);
    let bits = if wide { "x64" } else { "x86" };
    let family = VISUAL_CPP.iter().find_map(|family| name.strip_prefix(family));
    if let Some(tail) = family {
        let (number, year) = YEARS.iter().find(|(number, _)| tail.starts_with(number))?;
        let rest = &tail[number.len()..];
        // 后面可以是 u（宽字符）、语言三个字母、_1、_atomic_wait 这些
        let debug =
            matches!(rest, "d" | "ud") || rest.starts_with("d_") || rest.starts_with('_') && rest.ends_with('d');
        return (!debug && !rest.starts_with(|c: char| c.is_ascii_digit()))
            .then(|| format!("Microsoft Visual C++ {year} Redistributable ({bits})"));
    }
    // d3dcompiler_47、xaudio2_8 起、xinput1_4 系统自带，不在这份安装包里
    let old = |prefix: &str, last: u32| {
        name.strip_prefix(prefix).and_then(|tail| tail.parse::<u32>().ok()).is_some_and(|number| number <= last)
    };
    let listed = DIRECTX.iter().any(|family| name.starts_with(family));
    if listed || old("d3dcompiler_", 43) || old("xinput1_", 3) || old("xaudio2_", 7) {
        return Some("DirectX End-User Runtime (June 2010)".into());
    }
    (name == "msvbvm60" && !wide).then(|| "Visual Basic 6.0 SP6 Runtime".into())
}

#[cfg(test)]
mod tests {
    use super::package;

    #[test]
    fn known_runtimes() {
        let cpp = |year: &str, bits: &str| Some(format!("Microsoft Visual C++ {year} Redistributable ({bits})"));
        assert_eq!(package("VCRUNTIME140_1.dll", true), cpp("2015–2022", "x64"));
        assert_eq!(package("msvcp140_atomic_wait.dll", false), cpp("2015–2022", "x86"));
        assert_eq!(package("mfc140u.dll", true), cpp("2015–2022", "x64"));
        assert_eq!(package("mfc140chs.dll", true), cpp("2015–2022", "x64"));
        assert_eq!(package("MSVCR100.dll", false), cpp("2010", "x86"));
        assert_eq!(package("atl90.dll", false), cpp("2008", "x86"));
        assert_eq!(package("d3dx9_43.dll", false).as_deref(), Some("DirectX End-User Runtime (June 2010)"));
        assert_eq!(package("XINPUT1_3.dll", true).as_deref(), Some("DirectX End-User Runtime (June 2010)"));
        assert_eq!(package("MSVBVM60.DLL", false).as_deref(), Some("Visual Basic 6.0 SP6 Runtime"));
    }

    #[test]
    fn others_are_not_guessed() {
        for name in [
            "msvcp140d.dll",
            "vcruntime140_1d.dll",
            "mfc140ud.dll",
            "msvcr71.dll",
            "msvcrt.dll",
            "mfc42.dll",
            "atlas.dll",
            "d3dcompiler_47.dll",
            "xinput1_4.dll",
            "xaudio2_9.dll",
            "nosuch1.dll",
            "",
        ] {
            assert_eq!(package(name, true), None, "{name}");
        }
    }
}
