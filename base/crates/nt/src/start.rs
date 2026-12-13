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
const IMAGE_PATH: usize = 0x60;
const COMMAND_LINE: usize = 0x70;
const ENVIRONMENT: usize = 0x80;
const ENVIRONMENT_SIZE: usize = 0x3f0;
/// 固定部分有多大。真 Windows 各版本在后面陆续加过东西；这里和借来的 ntdll.dll 一样大
/// （Wine 公开源码 include/winternl.h 的 RTL_USER_PROCESS_PARAMETERS64）。
const FIXED: usize = 0x410;
/// FLAGS 的最低位：里面的指针已经是真地址（start/flags）
const NORMALIZED: u32 = 1;
/// 当前文件夹留着 260 个字的地方，改的时候不用重新申请（start/current_directory）
const DIRECTORY_ROOM: usize = 260 * 2;

const PEB_IMAGE_BASE: usize = 0x10;
const PEB_PARAMETERS: usize = 0x20;
/// 会话号（文档「PEB structure」有 SessionId；位置照 Wine 的 include/winternl.h，64 位，ADR 0185）。
/// kernelbase 照它找会话的 BaseNamedObjects，ProcessIdToSessionId 问自己时也读它
const PEB_SESSION: usize = 0x2c0;
/// API 集合表放在哪（ADR 0165）。PEB 里这一项的位置照 Wine 的 ntdll.dll（Wine 的 include/winternl.h，64 位）
pub const PEB_API_SET_MAP: usize = 0x68;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// 长度只有 16 位。命令行连结尾的 0 最多 32767 个字（文档「CreateProcessW」）
    TooLong,
    /// 里面有 0：放进去会被当成结尾，后面的就丢了
    ZeroInside,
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
}

impl Start<'_> {
    /// 摆成程序看到的样子，里面的指针按放在 `base` 来写。多大和 `base` 无关。
    pub fn lay_out(&self, base: u64) -> Result<Vec<u8>, Error> {
        let mut block = vec![0; FIXED];
        for (at, handle) in [(STANDARD_INPUT, self.input), (STANDARD_OUTPUT, self.output), (STANDARD_ERROR, self.error)]
        {
            put(&mut block, at, &handle.to_le_bytes());
        }
        for (at, text, room) in [
            (CURRENT_DIRECTORY, self.directory, DIRECTORY_ROOM),
            (IMAGE_PATH, self.image, 0),
            (COMMAND_LINE, self.command_line, 0),
        ] {
            let text = wide(text)?;
            // UNICODE_STRING：长度、能放多少（都是字节数，长度不算结尾的 0），再隔 4 个字节是地址
            let length = u16::try_from(text.len() - 2).map_err(|_| Error::TooLong)?;
            let whole = u16::try_from(text.len().max(room)).map_err(|_| Error::TooLong)?;
            let start = block.len();
            put(&mut block, at, &length.to_le_bytes());
            put(&mut block, at + 2, &whole.to_le_bytes());
            put(&mut block, at + 8, &(base + start as u64).to_le_bytes());
            block.extend(&text);
            block.resize(start + usize::from(whole).next_multiple_of(8), 0);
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
        put(&mut block, ENVIRONMENT, &(base + start as u64).to_le_bytes());
        put(&mut block, ENVIRONMENT_SIZE, &size.to_le_bytes());

        block.resize(block.len().next_multiple_of(8), 0);
        let whole = u32::try_from(block.len()).map_err(|_| Error::TooLong)?;
        put(&mut block, ALLOCATED, &whole.to_le_bytes());
        put(&mut block, USED, &whole.to_le_bytes());
        put(&mut block, FLAGS, &NORMALIZED.to_le_bytes());
        Ok(block)
    }
}

/// 在进程数据块里写上主程序放在哪、启动参数放在哪、会话号。
pub fn fill_peb(peb: &mut [u8], image_base: u64, parameters: u64) {
    put(peb, PEB_IMAGE_BASE, &image_base.to_le_bytes());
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
    let forbidden = |c: char| c < ' ' || r#"<>:"\|?*"#.contains(c);
    (path.starts_with('/') && !path.contains(forbidden)).then(|| format!("Z:{}", path.replace('/', r"\")))
}

/// 把一个个参数拼成一行命令行，程序那边拆开以后和原来一样。
///
/// 规则见文档「Parsing C command-line arguments」「CommandLineToArgvW」：有空白或者是空的要加引号；
/// 反斜杠只有后面紧跟引号时才要写成两个。第一个（程序自己的名字）拆的时候不认反斜杠，所以只加引号；
/// 它里面不能有引号，Windows 的文件名本来也不许。
pub fn command_line(program: &str, arguments: &[String]) -> String {
    let mut line = match program {
        "" => "\"\"".to_string(),
        p if p.contains([' ', '\t']) => format!("\"{p}\""),
        p => p.to_string(),
    };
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
    fn mac_paths_become_windows_paths() {
        assert_eq!(windows_path("/").as_deref(), Some(r"Z:\"));
        assert_eq!(windows_path("/Users/某人/a b.exe").as_deref(), Some(r"Z:\Users\某人\a b.exe"));
        for bad in ["relative", "", r"/a\b", "/a:b", "/a\"b", "/a\nb", "/a?"] {
            assert_eq!(windows_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn what_does_not_fit_is_refused() {
        let start =
            Start { image: "", directory: "", command_line: "", environment: &[], input: 0, output: 0, error: 0 };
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
}
