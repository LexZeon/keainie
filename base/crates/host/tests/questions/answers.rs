// SPDX-License-Identifier: LGPL-2.1-or-later
//! 拿底座的回答和真 Windows 的标准答案（tools/nt-answers/windows）比。

use std::{fs, path::Path, path::PathBuf};

pub fn questions_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers")
}

/// `got` 要答全 `call` 这种调用的每一道题；几个 Windows 版本里和任何一个一样就算对（和 compare.awk 的规矩一样）。
pub fn check(call: &str, got: &[(String, String)]) {
    check_in("windows", call, got, &[]);
}

/// 同上，标准答案在 `folder` 里；`except` 里的几道不比。
pub fn check_in(folder: &str, call: &str, got: &[(String, String)], except: &[&str]) {
    let wrong = wrong(folder, call, got, |question| except.contains(&question));
    assert!(wrong.is_empty(), "{} 道没对上：\n{}", wrong.len(), wrong.join("\n"));
}

/// 几种调用一起比，没对上的一次都列出来。
pub fn check_calls(calls: &[&str], got: &[(String, String)], skip: impl Fn(&str) -> bool) {
    let wrong: Vec<String> = calls.iter().flat_map(|call| wrong("windows", call, got, &skip)).collect();
    assert!(wrong.is_empty(), "{} 道没对上：\n{}", wrong.len(), wrong.join("\n"));
}

fn wrong(folder: &str, call: &str, got: &[(String, String)], skip: impl Fn(&str) -> bool) -> Vec<String> {
    let standards: Vec<Vec<(String, String)>> = fs::read_dir(questions_dir().join(folder))
        .unwrap()
        .map(|file| {
            let text = fs::read_to_string(file.unwrap().path()).unwrap();
            let rows = text.lines().filter_map(|l| l.split_once('\t')).map(|(q, a)| (q.to_string(), a.to_string()));
            rows.filter(|(q, _)| q.starts_with(&format!("{call}/"))).collect()
        })
        .collect();
    assert!(standards.iter().filter(|s| !s.is_empty()).count() >= 2, "没有 {call} 的标准答案");
    let mut wrong = Vec::new();
    // 桌面版的那份只有和服务器版不一样的几道，所以照题最多的那份问
    let all = standards.iter().max_by_key(|s| s.len()).unwrap();
    for (question, _) in all.iter().filter(|(q, _)| !skip(q)) {
        let answer = |rows: &[(String, String)]| rows.iter().find(|(q, _)| q == question).map(|(_, a)| a.clone());
        let (mine, want) = (answer(got), standards.iter().filter_map(|s| answer(s)).collect::<Vec<_>>());
        if !mine.as_ref().is_some_and(|m| want.contains(m)) {
            wrong.push(format!("{question}：标准 {want:?}，底座 {mine:?}"));
        }
    }
    wrong
}
