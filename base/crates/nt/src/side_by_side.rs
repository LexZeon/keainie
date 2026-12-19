// SPDX-License-Identifier: LGPL-2.1-or-later
//! 运行时的 dll 自己带的程序集清单怎么摆进 `C:\windows\winsxs`（M5：Notepad++ 的清单要第 6 版公共控件）。
//!
//! 真 Windows 上要「某个程序集」的程序（exe 里的清单写着 `Microsoft.Windows.Common-Controls` 6.0）拿到的是 WinSxS 里那一份，
//! 不是 system32 里的旧版；清单放在 `WinSxS\Manifests`，dll 放在同名的文件夹里（文档「Assembly Manifests」「Side-by-side Assemblies」）。
//! 底座借来的 ntdll.dll（Wine 的）照这个找：列 `C:\windows\winsxs\manifests` 里对得上名字、公钥、主次版本的 `.manifest`，
//! 再装同名文件夹里的 dll。运行时（Wine）把每个程序集的清单放在 dll 的 `RT_MANIFEST` 类、名字以 `WINE_MANIFEST` 开头的资源里，
//! Wine 建前缀时照它摆（setupapi 的 fakedll.c，只当线索）；底座照同样的名字摆：
//! `<处理器>_<名字>_<公钥>_<版本>_<语言>_deadbeef`，只留字母、数字、`-`、`.`，处理器最多 16 个、名字 40 个、语言 8 个，
//! 长了中间换成 `..`，全小写；没写语言的是 `none`。清单里处理器写空的，填上这个运行时的（`amd64`）。
//!
//! - 一份清单只认它自己的身份：开头那个 `assemblyIdentity`（文档「Assembly Manifests」：`dependentAssembly` 里的是它依赖的程序集，
//!   不是它自己）；没有名字、版本、公钥的不进 WinSxS（共享的程序集都有公钥）。
//! - `<file name="…">` 列的是程序集里的文件：第一个就是带这份清单的 dll（换成清单里写的名字），后面的从同一个文件夹里拿。

/// 一份清单摆出来的样子
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// `winsxs` 下面的文件夹名，清单是 `manifests\<它>.manifest`
    pub folder: String,
    /// 清单的内容（处理器空着的已经填上）
    pub manifest: Vec<u8>,
    /// 程序集里的文件名，第一个是带清单的 dll 自己
    pub files: Vec<String>,
}

/// `manifest` 是一个 dll 带的一份清单，`arch` 是这个运行时的处理器（`amd64`）。不该进 WinSxS 的答 None
pub fn place(manifest: &[u8], arch: &str) -> Option<Placed> {
    let text = std::str::from_utf8(manifest).ok()?;
    let mut identity = None;
    let mut files = Vec::new();
    for element in elements(text) {
        match element.name {
            "assemblyIdentity" if identity.is_none() => identity = Some(element),
            "file" => {
                if let Some(name) = attribute(element.attributes, "name") {
                    files.push(name.to_owned());
                }
            }
            _ => {}
        }
    }
    let identity = identity?;
    let get = |key| attribute(identity.attributes, key);
    let (name, version, key) = (get("name")?, get("version")?, get("publicKeyToken")?);
    let given_arch = get("processorArchitecture")?;
    let lang = get("language").unwrap_or("none");
    let mut manifest = manifest.to_vec();
    let arch = if given_arch.is_empty() {
        // 填进 processorArchitecture="" 的引号中间
        let at = identity.offset + identity.attributes.find("processorArchitecture")?;
        let quote = at + text[at..].find(['"', '\''])? + 1;
        manifest.splice(quote..quote, arch.bytes());
        arch
    } else {
        given_arch
    };
    if files.is_empty() {
        return None;
    }
    Some(Placed { folder: folder_name(arch, name, key, version, lang), manifest, files })
}

/// `<处理器>_<名字>_<公钥>_<版本>_<语言>_deadbeef`（见模块说明）
pub fn folder_name(arch: &str, name: &str, key: &str, version: &str, lang: &str) -> String {
    let mut out = String::new();
    field(&mut out, arch, 16);
    field(&mut out, name, 40);
    out.push_str(key);
    out.push('_');
    out.push_str(version);
    out.push('_');
    field(&mut out, lang, 8);
    out.push_str("deadbeef");
    out.to_lowercase()
}

/// 只留字母、数字、`-`、`.`；长过 `limit` 的中间换成 `..`（前一半少一个、后一半）；后面跟 `_`
fn field(out: &mut String, text: &str, limit: usize) {
    let kept: Vec<char> = text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.').collect();
    if kept.is_empty() {
        return;
    }
    if kept.len() > limit {
        let half = limit / 2;
        out.extend(&kept[..half - 1]);
        out.push_str("..");
        out.extend(&kept[kept.len() - (limit - half - 1)..]);
    } else {
        out.extend(&kept);
    }
    out.push('_');
}

/// 一个元素：名字、属性那一段、属性那一段在整份里从哪开始
#[derive(Clone, Copy)]
struct Element<'a> {
    name: &'a str,
    attributes: &'a str,
    offset: usize,
}

/// 按次序列出开始标签（`<?…?>`、`<!--…-->`、结束标签跳过）
fn elements(text: &str) -> Vec<Element<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find('<') {
        let start = at + open + 1;
        let rest = &text[start..];
        if rest.starts_with("!--") {
            at = start + rest.find("-->").map_or(rest.len(), |e| e + 3);
            continue;
        }
        let Some(close) = rest.find('>') else { break };
        at = start + close + 1;
        if rest.starts_with(['?', '/', '!']) {
            continue;
        }
        let tag = &rest[..close];
        let name_end = tag.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(tag.len());
        // 带前缀的（`asmv1:assemblyIdentity`）只看冒号后面
        let name = tag[..name_end].rsplit(':').next().unwrap_or("");
        found.push(Element { name, attributes: &tag[name_end..], offset: start + name_end });
    }
    found
}

/// 属性的值（单双引号都认）；没有这个属性答 None
fn attribute<'a>(attributes: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = attributes;
    loop {
        let at = rest.find(key)?;
        let before_ok = at == 0 || rest[..at].ends_with(char::is_whitespace);
        let after = rest[at + key.len()..].trim_start();
        if let Some(value) = after.strip_prefix('=').filter(|_| before_ok) {
            let value = value.trim_start();
            let quote = value.chars().next()?;
            if quote == '"' || quote == '\'' {
                let end = value[1..].find(quote)?;
                return Some(&value[1..1 + end]);
            }
        }
        rest = &rest[at + key.len()..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMCTL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.2600.2982" processorArchitecture="" publicKeyToken="6595b64144ccf1df"/>
  <file name="comctl32.dll">
    <windowClass>Button</windowClass>
  </file>
</assembly>"#;

    /// 运行时的第 6 版公共控件：处理器填上，文件夹名照 Wine 建前缀时的写法（ntdll.dll 照这个找）
    #[test]
    fn the_common_controls_go_where_the_loader_looks() {
        let placed = place(COMCTL.as_bytes(), "amd64").unwrap();
        assert_eq!(
            placed.folder,
            "amd64_microsoft.windows.common-controls_6595b64144ccf1df_6.0.2600.2982_none_deadbeef"
        );
        assert_eq!(placed.files, ["comctl32.dll"]);
        let text = String::from_utf8(placed.manifest).unwrap();
        assert!(text.contains(r#"processorArchitecture="amd64" publicKeyToken"#), "{text}");
        assert_eq!(text.len(), COMCTL.len() + 5);
    }

    /// 一个程序集几个文件；依赖的程序集的身份不算这一份的；没有公钥的不进 WinSxS；写了处理器的不动
    #[test]
    fn only_the_assembly_itself_counts() {
        let crt = r#"<assembly><assemblyIdentity type="win32" name="Microsoft.VC80.CRT" version="8.0.50727.9672" processorArchitecture="x86" publicKeyToken="1fc8b3b9a1e18e3b"/>
<file name="msvcr80.dll"/><file name="msvcp80.dll"/><file name='msvcm80.dll'/></assembly>"#;
        let placed = place(crt.as_bytes(), "amd64").unwrap();
        assert_eq!(placed.folder, "x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.9672_none_deadbeef");
        assert_eq!(placed.files, ["msvcr80.dll", "msvcp80.dll", "msvcm80.dll"]);
        assert_eq!(placed.manifest, crt.as_bytes());
        let shell = r#"<assembly><assemblyIdentity type="win32" name="Uxtheme" version="1.0.0.0"/>
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df"/></dependentAssembly></dependency></assembly>"#;
        assert_eq!(place(shell.as_bytes(), "amd64"), None);
    }

    /// 长名字中间换成 `..`，不认的字去掉，语言写了就用
    #[test]
    fn long_names_are_cut_in_the_middle() {
        assert_eq!(
            folder_name("amd64", "A.Very*Long Name.That.Goes.On.And.On.For.Ever.And.Ever", "k", "1.0.0.0", "en-US"),
            "amd64_a.verylongname.that..n.for.ever.and.ever_k_1.0.0.0_en-us_deadbeef"
        );
    }
}
