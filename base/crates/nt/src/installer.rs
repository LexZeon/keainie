// SPDX-License-Identifier: MIT
//! 哪些程序开起来就要是管理员。
//!
//! 一、清单里写了 requestedExecutionLevel 的照它说的（文档「Application manifests」）：requireAdministrator 要管理员，
//! highestAvailable 要这个用户能有的最高的，底座的用户是管理员（[`crate::token::Token::this_process`]），所以也是管理员；asInvoker 不换。
//!
//! 二、没写的老安装包，Windows 自己认出来、照要管理员的开（文档「User Account Control architecture」的
//! Installer detection technology）。没提权就装，这种安装包查一下自己不是管理员就不装了。
//! 文档写的条件：只认 32 位程序；清单里没写 requestedExecutionLevel；开它的没提权。再看文件名、版本资源里有没有 install、setup、update
//! 这样的词。文档还列了清单里的词、字符串表里的词、程序里特定的字节，没说是哪些，不认。答题的机器关着 UAC，问不到，照文档。

const WORDS: [&str; 3] = ["install", "setup", "update"];
/// 版本资源里看哪几项（文档列的；Vendor、Export Name 不是「VERSIONINFO resource」里有的名字）
const FIELDS: [&str; 5] = ["CompanyName", "ProductName", "FileDescription", "OriginalFilename", "InternalName"];

/// `file_name` 是不带文件夹的，`manifests`、`versions` 是程序里的清单和版本资源（类型 24、16），`narrow` 是 32 位程序
pub fn wants_administrator(file_name: &str, manifests: &[&[u8]], versions: &[&[u8]], narrow: bool) -> bool {
    if let Some(level) = manifests.iter().find_map(|manifest| level(manifest)) {
        return ["requireAdministrator", "highestAvailable"].iter().any(|want| level.eq_ignore_ascii_case(want));
    }
    let telling = |text: &str| {
        let text = text.to_ascii_lowercase();
        WORDS.iter().any(|word| text.contains(word))
    };
    narrow && (telling(file_name) || versions.iter().any(|version| FIELDS.iter().any(|f| telling(&field(version, f)))))
}

/// 清单里写的要什么权限：requestedExecutionLevel 的 level 那一项，没写这个元素答 None。清单多半是 UTF-8 的，也有 UTF-16 的。
/// 注释里的不算：开发工具给的样子把几种写法都放在注释里
fn level(manifest: &[u8]) -> Option<String> {
    const ELEMENT: &str = "requestedExecutionLevel";
    let text = match manifest {
        [0xff, 0xfe, ..] | [_, 0, ..] => {
            let units: Vec<u16> = manifest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(manifest).into_owned(),
    };
    let mut said = String::new();
    let mut rest = text.as_str();
    while let Some((before, comment)) = rest.split_once("<!--") {
        said.push_str(before);
        rest = comment.split_once("-->").map_or("", |(_, after)| after);
    }
    said.push_str(rest);
    // 元素的名字前面可以有命名空间：<ms_asmv3:requestedExecutionLevel …>
    let (_, after) = said.split_once(ELEMENT)?;
    let inside = after.split('>').next().unwrap_or_default();
    let value = inside.split_once("level").and_then(|(_, value)| value.trim_start().strip_prefix('='));
    let value = value.map(str::trim_start).unwrap_or_default();
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
    Some(quote.and_then(|quote| value[1..].split(quote).next()).unwrap_or_default().to_string())
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// 版本资源里的一项（文档「String structure」：名字、0、对齐到 4 字节、内容、0）。没有的是空的
pub fn field(version: &[u8], name: &str) -> String {
    let name = utf16(&format!("{name}\0"));
    let Some(at) = version.windows(name.len()).position(|w| w == name) else { return String::new() };
    let from = (at + name.len()).next_multiple_of(4);
    let units = version.get(from..).unwrap_or_default().as_chunks::<2>().0.iter();
    let text: Vec<u16> = units.map(|c| u16::from_le_bytes(*c)).take_while(|unit| *unit != 0).collect();
    String::from_utf16_lossy(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &[u8] = b"<assembly><assemblyIdentity name=\"a\"/></assembly>";

    /// 一项「String」，前面垫 `before` 字节的别的东西
    fn version(before: usize, name: &str, value: &str) -> Vec<u8> {
        let mut out = vec![0xee; before];
        out.extend(utf16(&format!("{name}\0")));
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(utf16(&format!("{value}\0")));
        out
    }

    fn said(level: &str) -> Vec<u8> {
        format!(
            "<assembly><trustInfo><requestedExecutionLevel level={level} uiAccess=\"false\"/></trustInfo></assembly>"
        )
        .into()
    }

    #[test]
    fn names_tell() {
        for name in ["setup.exe", "MyApp-Install.exe", "UPDATER.EXE", "uninstall.exe"] {
            assert!(wants_administrator(name, &[], &[], true), "{name}");
            assert!(wants_administrator(name, &[PLAIN], &[], true), "{name}");
            assert!(!wants_administrator(name, &[PLAIN], &[], false), "只认 32 位的");
        }
        assert!(!wants_administrator("paint.exe", &[PLAIN], &[], true));
    }

    /// 清单里说了的照它说的，两种位数都一样；不猜
    #[test]
    fn a_manifest_that_says_a_level_wins() {
        for narrow in [false, true] {
            let wants = |manifest: &[u8]| wants_administrator("setup.exe", &[PLAIN, manifest], &[], narrow);
            assert!(!wants(&said("\"asInvoker\"")));
            assert!(wants(&said("\"requireAdministrator\"")));
            assert!(wants(&said("'requireAdministrator'")));
            assert!(wants(&said(" \"highestAvailable\"")));
            assert!(!wants(&said("\"")), "写坏了的当没要");
            assert!(!wants(&said("")));
            for level in ["asInvoker", "requireAdministrator"] {
                let text = String::from_utf8(said(&format!("\"{level}\""))).unwrap();
                let wide = utf16(&text);
                assert_eq!(wants(&wide), level != "asInvoker");
                assert_eq!(wants(&[&[0xff, 0xfe], wide.as_slice()].concat()), level != "asInvoker");
            }
        }
    }

    /// 注释里的几种写法不算（开发工具给的清单就是这样）
    #[test]
    fn a_level_in_a_comment_does_not_count() {
        let admin = String::from_utf8(said("\"requireAdministrator\"")).unwrap();
        let invoker = String::from_utf8(said("\"asInvoker\"")).unwrap();
        let wants = |text: String, narrow| wants_administrator("setup.exe", &[text.as_bytes()], &[], narrow);
        assert!(!wants(format!("<!-- {admin} -->{invoker}"), true));
        assert!(wants(format!("<!-- {invoker} --><!-- -->{admin}"), true));
        assert!(!wants(format!("<!-- {admin} -->"), false));
        assert!(wants(format!("<!-- {invoker} "), true), "没写的照名字猜");
    }

    #[test]
    fn version_fields_tell() {
        let detected = |versions: &[&[u8]]| wants_administrator("a.exe", &[], versions, true);
        for before in [0, 6, 10] {
            assert!(detected(&[&version(before, "FileDescription", "Paint Setup")]));
            assert!(!detected(&[&version(before, "FileDescription", "Paint")]));
            // 别的项里有这个词不算
            assert!(!detected(&[&version(before, "Comments", "Setup")]));
        }
        assert!(!detected(&[&utf16("FileDescription\0")]));
    }
}
