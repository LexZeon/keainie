// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 的 Window/watch_rename、watch_case_names、watch_between 和 WD/renamed_then_gone。
//! 每一步改名都已经从名单看到了。改变的是原流怎么分批、哪些中间名到那时已经合在一起。
use super::*;

fn follow(names: &[&str]) -> Watcher {
    let mut watcher = names_at_start(FILE_NAME, vec![file(names[0], 7)]);
    for pair in names.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        watcher.check_names(vec![file(b, 7)]);
        let mut want = Vec::new();
        if a.eq_ignore_ascii_case(b) {
            want.push(format!("2:{a}"));
        }
        want.extend([format!("4:{a}"), format!("5:{b}")]);
        assert_eq!(read(&mut watcher), want);
    }
    watcher
}

#[test]
fn late_chain_with_every_cut() {
    let names = ["a", "A", "二", "三", "四", "五"];
    let away = |name| Happened { around: true, created: true, ..left(name, 7) };
    // 中间四个名字可有可无，保留下来的每一对中间都可断开。
    for keep in 0..16 {
        let mut stream = vec![away("a")];
        for (i, name) in names[1..5].iter().enumerate() {
            if keep & (1 << i) != 0 {
                stream.push(away(name));
            }
        }
        stream.push(came("五", 7));
        for cuts in 0..1 << (stream.len() - 1) {
            let mut watcher = follow(&names);
            let mut start = 0;
            for end in 1..=stream.len() {
                if end == stream.len() || cuts & (1 << (end - 1)) != 0 {
                    watcher.saw(&stream[start..end]);
                    assert!(!watcher.is_ready(), "中间名 {keep} 分批 {cuts} 到 {end}");
                    start = end;
                }
            }
            assert!(!watcher.waiting_for_rename() && !watcher.has_doubts());
            assert_eq!(watcher.differs(vec![file("五", 7)]), []);
            watcher.saw(&[left("五", 7), came("a", 7)]);
            assert_eq!(read(&mut watcher), ["4:五", "5:a"]);
        }
    }
}

#[test]
fn a_later_stream_change_is_not_a_repeat() {
    let mut watcher = follow(&["a", "b", "c"]);
    watcher.saw(&[left("a", 7), left("b", 7), left("c", 7), came("d", 7)]);
    assert_eq!(read(&mut watcher), ["4:c", "5:d"]);
    assert_eq!(watcher.differs(vec![file("d", 7)]), []);

    let mut watcher = follow(&["a", "b", "c"]);
    watcher.saw(&[left("a", 7), left("b", 7), Happened { removed: true, ..left("c", 7) }]);
    assert_eq!(read(&mut watcher), ["2:c"]);
    assert!(watcher.known.is_empty());
}

#[test]
fn the_list_waits_for_ambiguous_changes() {
    let mut watcher = follow(&["a", "b", "c"]);
    for names in [
        vec![file("a", 7)],
        vec![file("b", 7)],
        vec![file("d", 8)],
        vec![file("c", 7), file("d", 7)],
        vec![file("c", 7), file("x", 8)],
        vec![],
    ] {
        watcher.check_names(names);
        assert!(!watcher.is_ready());
    }
    // 同名不同号的另一件文件不能抵销之前已报的改名。
    watcher.saw(&[Happened { created: true, ..event("a", Some(now(8, 0, 1001, 1001))) }]);
    assert_eq!(read(&mut watcher), ["1:a"]);
    watcher.saw(&[left("a", 8), came("b", 8)]);
    assert_eq!(read(&mut watcher), ["4:a", "5:b"]);
    watcher.saw(&[left("a", 7), came("c", 7)]);
    assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
    assert_eq!(watcher.differs(vec![file("b", 8), file("c", 7)]), []);
}

#[test]
fn bounded_chain_resumes_after_confirmation() {
    let names: Vec<_> = (0..=MOST_GONE).map(|i| i.to_string()).collect();
    let mut watcher = follow(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let last = &names[MOST_GONE];
    assert!(!watcher.can_check_names());
    watcher.check_names(vec![file("more", 7)]);
    assert!(!watcher.is_ready());
    watcher.saw(&[left("0", 7), came(last, 7)]);
    assert!(watcher.can_check_names());
    watcher.check_names(vec![file("more", 7)]);
    assert_eq!(read(&mut watcher), [format!("4:{last}"), "5:more".into()]);

    // Window/watch_room_1。第二次改名只有旧名放得下，程序应重扫，不单交出旧名。
    watcher.most = 20;
    watcher.check_names(vec![file("end", 7)]);
    assert!(!watcher.waiting_for_rename());
    assert_eq!(watcher.take(4096), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: Vec::new() }));
}

/// Window/watch_rename。原流把 a 到 d 合成一对时，程序看到的旧名已经是 c。
#[test]
fn the_stream_skipped_the_last_checked_name() {
    let mut watcher = follow(&["a", "b", "c"]);
    watcher.saw(&[left("a", 7), came("d", 7)]);
    assert_eq!(read(&mut watcher), ["4:c", "5:d"]);
    assert_eq!(watcher.differs(vec![file("d", 7)]), []);
    assert!(!watcher.waiting_for_rename());

    // 多个硬链接时，新名未必是 c 改来的，不能据号把 c 删掉。
    let mut watcher = follow(&["a", "b", "c"]);
    let mut other = came("d", 7);
    other.now = Some(Now { links: 2, ..now(7, 0, 900, 1002) });
    watcher.saw(&[left("a", 7), other]);
    assert_eq!(watcher.differs(vec![file("c", 7), file("d", 7)]), []);
}

/// WD/renamed_then_gone。原流只剩新名字上一次删除，接着新增仍可从名单补报。
#[test]
fn the_last_name_has_gone() {
    let mut watcher = follow(&["a", "b", "c"]);
    watcher.saw(&[Happened { removed: true, file: Some(7), ..event("c", None) }]);
    assert_eq!(read(&mut watcher), ["2:c"]);
    assert!(!watcher.waiting_for_rename());
    watcher.check_names(vec![file("next", 8)]);
    assert_eq!(read(&mut watcher), ["1:next"]);
}

/// Window/watch_rename。折回中间名时名单不抢报。原流只剩头尾，唯一的现名已回到 b。
#[test]
fn a_return_to_the_middle_is_a_new_rename() {
    let mut watcher = follow(&["a", "b", "c"]);
    watcher.check_names(vec![file("b", 7)]);
    assert!(!watcher.is_ready());
    watcher.saw(&[left("a", 7), came("b", 7)]);
    assert_eq!(read(&mut watcher), ["4:c", "5:b"]);
    assert_eq!(watcher.differs(vec![file("b", 7)]), []);
    watcher.saw(&[left("c", 7), came("b", 7)]);
    assert!(!watcher.is_ready());
}

/// Window/watch_folder_files_only、watch_case_names。只听文件名时还得更新目录名单。
#[test]
fn folder_chain_obeys_the_filter() {
    let dir = |name| (file(name, 7).0, 7, true);
    for filter in [FILE_NAME, DIR_NAME, FILE_NAME | DIR_NAME] {
        let mut watcher = names_at_start(filter, vec![dir("a")]);
        watcher.check_names(vec![dir("A")]);
        watcher.check_names(vec![dir("b")]);
        let expected = if filter == FILE_NAME { vec![] } else { vec!["2:a", "4:a", "5:A", "4:A", "5:b"] };
        assert_eq!(read(&mut watcher), expected);
        watcher.saw(&[folder(left("a", 7)), folder(left("A", 7)), folder(came("b", 7))]);
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
        assert_eq!(watcher.differs(vec![dir("b")]), []);
    }
}
