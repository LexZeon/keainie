// SPDX-License-Identifier: MIT
//! 老的安装包没在清单里写要不要管理员，Windows 自己认出来、照要管理员的开（文档「User Account Control architecture」的
//! Installer detection technology）。没提权就装，这种安装包查一下自己不是管理员就不装了。
//!
//! 文档写的条件：只认 32 位程序；清单里没写 requestedExecutionLevel；开它的没提权。再看文件名、版本资源里有没有 install、setup、update
//! 这样的词。文档还列了清单里的词、字符串表里的词、程序里特定的字节，没说是哪些，不认。答题的机器关着 UAC，问不到，照文档。

const WORDS: [&str; 3] = ["install", "setup", "update"];
/// 版本资源里看哪几项（文档列的；Vendor、Export Name 不是「VERSIONINFO resource」里有的名字）
const FIELDS: [&str; 5] = ["CompanyName", "ProductName", "FileDescription", "OriginalFilename", "InternalName"];

/// `file_name` 是不带文件夹的，`manifests`、`versions` 是程序里的清单和版本资源（类型 24、16）
pub fn detected(file_name: &str, manifests: &[&[u8]], versions: &[&[u8]]) -> bool {
    let telling = |text: &str| {
        let text = text.to_ascii_lowercase();
        WORDS.iter().any(|word| text.contains(word))
    };
    if manifests.iter().any(|manifest| says_level(manifest)) {
        return false;
    }
    telling(file_name) || versions.iter().any(|version| FIELDS.iter().any(|f| telling(&field(version, f))))
}

/// 清单写没写要什么权限。清单多半是 UTF-8 的，也有 UTF-16 的
fn says_level(manifest: &[u8]) -> bool {
    const LEVEL: &str = "requestedExecutionLevel";
    let wide = utf16(LEVEL);
    manifest.windows(LEVEL.len()).any(|w| w == LEVEL.as_bytes()) || manifest.windows(wide.len()).any(|w| w == wide)
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// 版本资源里的一项（文档「String structure」：名字、0、对齐到 4 字节、内容、0）。没有的是空的
fn field(version: &[u8], name: &str) -> String {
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
    const LEVEL: &[u8] = b"<assembly><trustInfo><requestedExecutionLevel level=\"asInvoker\"/></trustInfo></assembly>";

    /// 一项「String」，前面垫 `before` 字节的别的东西
    fn version(before: usize, name: &str, value: &str) -> Vec<u8> {
        let mut out = vec![0xee; before];
        out.extend(utf16(&format!("{name}\0")));
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(utf16(&format!("{value}\0")));
        out
    }

    #[test]
    fn names_tell() {
        for name in ["setup.exe", "MyApp-Install.exe", "UPDATER.EXE", "uninstall.exe"] {
            assert!(detected(name, &[], &[]), "{name}");
            assert!(detected(name, &[PLAIN], &[]), "{name}");
        }
        assert!(!detected("paint.exe", &[PLAIN], &[]));
    }

    /// 清单里说了的照它说的，不猜
    #[test]
    fn a_manifest_that_says_a_level_wins() {
        assert!(!detected("setup.exe", &[LEVEL], &[]));
        let wide = utf16(std::str::from_utf8(LEVEL).unwrap());
        assert!(!detected("setup.exe", &[PLAIN, &wide], &[]));
    }

    #[test]
    fn version_fields_tell() {
        for before in [0, 6, 10] {
            assert!(detected("a.exe", &[], &[&version(before, "FileDescription", "Paint Setup")]));
            assert!(!detected("a.exe", &[], &[&version(before, "FileDescription", "Paint")]));
            // 别的项里有这个词不算
            assert!(!detected("a.exe", &[], &[&version(before, "Comments", "Setup")]));
        }
        assert!(!detected("a.exe", &[], &[&utf16("FileDescription\0")]));
    }
}
