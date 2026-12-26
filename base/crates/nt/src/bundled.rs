// SPDX-License-Identifier: MIT
//! 运行时带着的两大件：.NET 程序要的 Mono、网页控件要的 Gecko。它们各自放在写着版本号的文件夹里
//! （`share/wine/mono/wine-mono-10.4.1`、`share/wine/gecko/wine-gecko-2.47.4-x86_64`）。这里只管从名字里认版本、挑最新的一份，
//! 和在程序那边挂在哪：借来的 dll 只认装好以后的样子。

/// 借来的 mscoree.dll 头一个就看这里（Wine `dlls/mscoree/metahost.c` 的 get_mono_path_local，只为接口）
pub const MONO: &str = r"windows\mono\mono-2.0";

/// 借来的 mshtml.dll 照 `HKLM\Software\Wine\MSHTML\<版本>` 里的 `GeckoPath` 找（Wine `dlls/mshtml/nsembed.c` 的 find_wine_gecko_reg，
/// 只为接口）。放的地方照 Gecko 自己的安装包：系统文件夹下面。32 位程序说的 system32 会换成 syswow64，所以两种位数写的是同一句
pub fn gecko(system: &str, version: &str) -> String {
    format!(r"windows\{system}\gecko\{version}\wine_gecko")
}

/// `names` 里叫 `<头><版本><尾>` 的，挑版本最新的：答（名字，版本）。版本只认点隔开的数，写着别的（`-rc1`）的不要
pub fn newest<'a>(names: impl IntoIterator<Item = &'a str>, head: &str, tail: &str) -> Option<(&'a str, &'a str)> {
    let version = |name: &'a str| {
        let version = name.strip_prefix(head)?.strip_suffix(tail)?;
        let numbers: Option<Vec<u32>> = version.split('.').map(|part| part.parse().ok()).collect();
        Some((numbers?, name, version))
    };
    names.into_iter().filter_map(version).max().map(|(_, name, version)| (name, version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_version_is_chosen_by_its_numbers() {
        let names = ["wine-mono-9.4.0", "wine-mono-10.4.1", "wine-mono-10.4", "wine-mono-11.0-rc1", "wine-mono-", "x"];
        assert_eq!(newest(names, "wine-mono-", ""), Some(("wine-mono-10.4.1", "10.4.1")));
        assert_eq!(newest(["wine-mono-x", ".DS_Store"], "wine-mono-", ""), None);
    }

    /// 两种位数的 Gecko 名字只差最后一截：`x86` 的不能认成 `x86_64` 的，反过来也是
    #[test]
    fn the_two_widths_of_gecko_are_told_apart() {
        let names = ["wine-gecko-2.47.4-x86", "wine-gecko-2.47.4-x86_64", "wine-gecko-2.47.3-x86_64"];
        assert_eq!(newest(names, "wine-gecko-", "-x86"), Some((names[0], "2.47.4")));
        assert_eq!(newest(names, "wine-gecko-", "-x86_64"), Some((names[1], "2.47.4")));
        assert_eq!(gecko("system32", "2.47.4"), r"windows\system32\gecko\2.47.4\wine_gecko");
    }
}
