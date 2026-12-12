//! 兼容性表（docs/compat.md，B91）的格式检查：每一行写清楚在哪台机器、哪个运行时、哪个图形后端、哪天测的，
//! 走到哪一步只能用表上定义的几个词；首页从它摘要，不再说「还没有拿真实游戏测过」。

const COMPAT: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/compat.md"));
const README: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"));

const STAGES: [&str; 7] = ["装得上", "启动器", "首帧", "主菜单", "登录", "能持续用", "只是探针"];
const COLUMNS: usize = 10;

/// 「实测记录」那张表的数据行（跳过表头和分隔行），拆成格子
fn rows() -> Vec<Vec<String>> {
    let section =
        COMPAT.split("\n## ").find(|s| s.starts_with("实测记录")).expect("docs/compat.md 里没有「实测记录」一节");
    section
        .lines()
        .filter(|l| l.starts_with('|') && !l.starts_with("|---") && !l.starts_with("| 程序 "))
        .map(|l| l.trim().trim_matches('|').split(" | ").map(|c| c.trim().to_string()).collect())
        .collect()
}

#[test]
fn every_row_says_where_when_and_how_far() {
    let rows = rows();
    assert!(rows.len() >= 10, "表里只有 {} 行", rows.len());
    for row in &rows {
        assert_eq!(row.len(), COLUMNS, "列数不对：{row:?}");
        let [program, kind, chip, os, runtime, graphics, date, stage, missing, record] =
            <[String; COLUMNS]>::try_from(row.clone()).unwrap();
        for (name, cell) in [
            ("程序", &program),
            ("类型", &kind),
            ("芯片", &chip),
            ("系统", &os),
            ("运行时", &runtime),
            ("图形", &graphics),
            ("没过的地方", &missing),
            ("记录", &record),
        ] {
            assert!(!cell.is_empty(), "{program} 的「{name}」是空的");
        }
        let d: Vec<&str> = date.split('-').collect();
        assert!(
            d.len() == 3
                && d[0].len() == 4
                && d[1].len() == 2
                && d[2].len() == 2
                && d.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())),
            "{program} 的日期不是 YYYY-MM-DD：{date}"
        );
        let first = stage.split(['（', '：']).next().unwrap();
        assert!(STAGES.contains(&first), "{program} 的「走到哪一步」要以 {STAGES:?} 之一开头：{stage}");
        assert!(record.contains("]("), "{program} 的记录要链接到实测文档：{record}");
    }
}

#[test]
fn readme_summarizes_from_the_table() {
    assert!(README.contains("docs/compat.md"), "首页要链接兼容性表");
    assert!(!README.contains("还没有拿真实游戏测过"), "首页还写着没测过真实游戏，和兼容性表对不上");
}
