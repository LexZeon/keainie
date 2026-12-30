//! 接手用的文档（B65）：llms.txt、docs/ai-loop.md 里的相对链接都要指向真实存在的文件，PR 模板和 AGENTS.md
//! 都指向同一个一键检查 scripts/check.sh，免得文档说的和仓库里有的对不上。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("读不到 {rel}：{e}"))
}

/// Markdown 里 `[文字](目标)` 的目标；跳过网址、页内锚点和邮件地址，去掉 `#锚点`
fn relative_links(text: &str) -> Vec<String> {
    text.split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .filter(|t| !t.is_empty() && !t.starts_with("http") && !t.starts_with('#') && !t.starts_with("mailto:"))
        .map(|t| t.split('#').next().unwrap_or(t).to_string())
        .collect()
}

fn assert_links_exist(rel: &str) {
    let text = read(rel);
    let base = root().join(rel).parent().expect("文件在某个目录里").to_path_buf();
    let links = relative_links(&text);
    assert!(!links.is_empty(), "{rel} 里没有一个相对链接");
    for link in links {
        assert!(base.join(&link).exists(), "{rel} 里的链接 {link} 指向的文件不存在");
    }
}

#[test]
fn llms_txt_follows_the_format_and_its_links_exist() {
    let text = read("llms.txt");
    assert!(text.starts_with("# Keainie"), "llms.txt 第一行要是 `# Keainie`");
    assert!(text.lines().any(|l| l.starts_with("> ")), "llms.txt 要有一行 `> ` 开头的一句话介绍");
    assert!(text.contains("\n## "), "llms.txt 要按 `## ` 分节列出文件");
    assert_links_exist("llms.txt");
}

#[test]
fn ai_loop_links_exist() {
    assert_links_exist("docs/ai-loop.md");
}

#[test]
fn one_check_command_everywhere() {
    let script = root().join("scripts/check.sh");
    let mode = std::fs::metadata(&script).unwrap_or_else(|e| panic!("没有 scripts/check.sh：{e}")).permissions();
    use std::os::unix::fs::PermissionsExt;
    assert!(mode.mode() & 0o111 != 0, "scripts/check.sh 要能直接运行（chmod +x）");
    for rel in [".github/pull_request_template.md", "AGENTS.md", "docs/ai-loop.md"] {
        assert!(read(rel).contains("scripts/check.sh"), "{rel} 要写提交前跑 scripts/check.sh");
    }
}

/// 文档里写的「默认 kN」和下载链接要跟着 pins::DEFAULT 走，换默认时漏改一处就失败（B72）
#[test]
fn docs_name_the_current_default_runtime() {
    let id = keainie_wine::pins::DEFAULT;
    let version = id.strip_prefix("keainie-wine-").unwrap_or_else(|| panic!("默认运行时不是自建的：{id}"));
    let (_, build) = version.rsplit_once('-').expect("版本号形如 cx26.3.0-k6");
    for rel in ["README.md", "AGENTS.md"] {
        let text = read(rel);
        let named: Vec<String> = text
            .split("默认 k")
            .skip(1)
            .map(|rest| format!("k{}", rest.chars().take_while(char::is_ascii_digit).collect::<String>()))
            .collect();
        assert!(!named.is_empty(), "{rel} 没写现在默认哪个 Keainie Wine");
        assert!(named.iter().all(|n| n == build), "{rel} 写的默认是 {named:?}，代码里是 {build}");
    }
    assert!(
        read("README.md").contains(&format!("releases/tag/wine-{version})")),
        "README.md 要链接到默认运行时 {version} 的发布页"
    );
}

fn first_cell(line: &str) -> Option<&str> {
    let (cell, _) = line.strip_prefix('|')?.split_once('|')?;
    Some(cell.trim())
}

/// 据 ADR 0007 和待办表头，做完移到表下。只数首列和完成项开头的编号，不数正文提到的别项。
/// 完成项有「B9b、B9c」合写，也有「B85：」和「B76（…）」。
fn backlog_rows(text: &str) -> BTreeMap<&str, Vec<usize>> {
    let mut rows = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let first = if let Some(cell) = first_cell(line) {
            cell
        } else if let Some(item) = line.strip_prefix("- ") {
            item.trim_start().split(|c: char| !c.is_ascii_alphanumeric() && c != '、').next().unwrap_or_default()
        } else {
            continue;
        };
        for id in first.split('、') {
            if matches!(id.as_bytes(), [b'B', b'0'..=b'9', ..]) {
                rows.entry(id).or_insert_with(Vec::new).push(i + 1);
            }
        }
    }
    rows
}

#[test]
fn backlog_numbers_distinguish_subtasks_and_references() {
    let rows =
        backlog_rows("| B9 | 见 B9b |\n- B9b、B9c 组件\n  - B9 旧记录\n- B9c：重复\n- B9（已做）\n|B9| 又一行 |");
    assert_eq!(rows, BTreeMap::from([("B9", vec![1, 5, 6]), ("B9b", vec![2]), ("B9c", vec![2, 4])]));
}

#[test]
fn each_backlog_number_has_one_entry() {
    assert_links_exist("BACKLOG.md");
    let text = read("BACKLOG.md");
    let mut rows = backlog_rows(&text);
    assert!(!rows.is_empty(), "BACKLOG.md 没找到编号");
    rows.retain(|_, lines| lines.len() > 1);
    assert!(rows.is_empty(), "BACKLOG.md 同一编号有多条记录，请核对各行再合并：{rows:?}");
}

fn assert_index_complete(dir: &str, listed: &[String]) -> std::io::Result<()> {
    assert_links_exist(&format!("{dir}/README.md"));
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(root().join(dir))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.ends_with(".md") && name != "README.md" && !listed.contains(&name) {
            missing.push(name);
        }
    }
    missing.sort();
    assert!(missing.is_empty(), "{dir}/README.md 没列出：{missing:?}");
    Ok(())
}

/// 试过的路（成的、没成的）都要能从索引找到，免得后来的人重走一遍（ADR 0117）
#[test]
fn every_research_note_is_in_the_index() -> std::io::Result<()> {
    assert_index_complete("docs/research", &relative_links(&read("docs/research/README.md")))
}

/// docs/adr/README.md 约定每个决定占一个递增编号。各线预留的号可以有空档。
#[test]
fn every_decision_has_one_matching_index_entry() -> std::io::Result<()> {
    let text = read("docs/adr/README.md");
    let mut listed = Vec::new();
    let mut previous = "";
    for (i, line) in text.lines().enumerate() {
        let Some(cell) = first_cell(line) else { continue };
        let Some(link) = cell.strip_prefix('[') else { continue };
        let (id, name) = link.split_once("](").unwrap_or_default();
        let name = name.strip_suffix(')').unwrap_or_default();
        assert!(
            id.len() == 4
                && id.bytes().all(|b| b.is_ascii_digit())
                && name.starts_with(&format!("{id}-"))
                && name.ends_with(".md"),
            "docs/adr/README.md 第 {} 行编号和文件名不符：{cell}",
            i + 1
        );
        assert!(id > previous, "docs/adr/README.md 第 {} 行编号重复或倒序：{previous}、{id}", i + 1);
        previous = id;
        listed.push(name.to_owned());
    }
    assert_index_complete("docs/adr", &listed)
}

#[test]
fn link_parser_skips_urls_and_anchors() {
    let links = relative_links("[a](README.md) [b](https://x.y) [c](#top) [d](docs/adr/README.md#x) [e](mailto:a@b)");
    assert_eq!(links, ["README.md", "docs/adr/README.md"]);
}
