// SPDX-License-Identifier: LGPL-2.1-or-later
//! tools/nt-answers/two-files/watched.c 在 Windows Server 2025 上的答卷。
//! 只造 Mac 报给底座的事，动作、名字、先后都从底座给程序的 FILE_NOTIFY_INFORMATION 读回。
use super::*;

const ANSWERS: &str = include_str!("../../../../../../tools/nt-answers/two-files/watched.windows-2025.txt");
const ROOM: usize = 64000;

fn check(question: &str, actual: &str, cuts: usize) {
    let key = format!("WD/{question}\t");
    let answers = ANSWERS.lines().filter_map(|line| line.strip_prefix(&key));
    // 答卷的 5x 表示五轮都一样。这里对照每一种分批的单次结果，不合并重复通知。
    let expected: Vec<_> =
        answers.map(|s| s.strip_prefix("5x ").or_else(|| s.strip_prefix("1x ")).unwrap_or(s)).collect();
    assert_eq!([actual], expected.as_slice(), "{question} 断点 {cuts:b}");
}

fn removed(name: &str, id: u64) -> Happened {
    Happened { removed: true, file: Some(id), ..event(name, None) }
}

/// Window/watch_write、watch_write_names_only、watch_write_size_only。重报同一笔不算下一次写。
#[test]
fn repeated_writes_keep_the_latest_observation() {
    for filter in [ALL, LAST_WRITE, SIZE, FILE_NAME] {
        let mut watcher = Watcher::new(filter, false, START, ROOM);
        watcher.has([file("a.txt", 7)]);
        for change in 1..=8 {
            let current = now(7, change, 900, START + i128::from(change));
            let write = Happened { written: true, ..event("a.txt", Some(current)) };
            watcher.saw(std::slice::from_ref(&write));
            if filter == FILE_NAME {
                assert!(!watcher.is_ready());
            } else {
                assert_eq!(read(&mut watcher), ["3:a.txt"]);
            }
            watcher.saw(&[write]);
            assert!(!watcher.is_ready());
            assert!(!watcher.has_doubts());
        }
    }
}

fn full_subtree() -> Watcher {
    let mut watcher = Watcher::new(ALL, true, START, ROOM);
    for id in 1..=MOST_KNOWN {
        watcher.remember(&event(&format!("sub\\f{id}"), None).name, known(id as u64, false, None));
    }
    watcher
}

/// Window/watch_write。名单到内部上限时，原名改写仍要记得别的文件。再加一个新名才从头记。
#[test]
fn rewriting_an_existing_name_does_not_reset_a_full_list() {
    let mut watcher = full_subtree();
    watcher.has([]);
    watcher.saw(&[wrote_to("sub\\f1", 1)]);
    assert_eq!(read(&mut watcher), ["3:sub\\f1"]);
    assert_eq!(watcher.known.len(), MOST_KNOWN);
    assert!(watcher.listed);
    watcher.saw(&[wrote_to("new", MOST_KNOWN as u64 + 1)]);
    assert_eq!(watcher.known.len(), 1);
    assert!(!watcher.listed);
}

/// 目录换位置时 differs 会给没列过的一层补名单。和子目录记录合在一起超过上限，
/// 再听到原件也要照 remember 的规矩从头记，不能一直留着超额名单。
#[test]
fn relisting_over_the_limit_resets_on_the_next_write() {
    let mut watcher = full_subtree();
    let id = MOST_KNOWN as u64 + 1;
    assert!(watcher.differs(vec![file("a.txt", id)]).is_empty());
    assert_eq!(watcher.known.len(), MOST_KNOWN + 1);
    watcher.saw(&[wrote_to("a.txt", id)]);
    assert_eq!(read(&mut watcher), ["3:a.txt"]);
    assert_eq!(watcher.known.len(), 1);
    assert!(!watcher.listed);
}

/// Window/watch_write_tree。记号是 10，早到的旧消息和重报都不能吃掉这一份的删除。
#[test]
fn subfolder_delete_by_name_and_number() {
    let name = "sub\\old.txt";
    let written = Happened { written: true, ..event(name, Some(now(7, 5, 900, 1001))) };
    for filter in [FILE_NAME, SIZE, FILE_NAME | SIZE] {
        for write in [9, 11] {
            for delete in [8, 10, 12] {
                for split in [false, true] {
                    let mut watcher = Watcher::new(filter, true, START, ROOM);
                    watcher.has([]);
                    watcher.numbered_from(20);
                    let mut held = vec![(write, written.clone())];
                    if split {
                        watcher.saw(&watcher.after_mark(std::mem::take(&mut held), 10));
                    }
                    held.extend([(6, removed(name, 6)), (delete, removed(name, 7)), (delete, removed(name, 7))]);
                    watcher.saw(&watcher.after_mark(held, 10));
                    let want = match filter {
                        FILE_NAME => &["2:sub\\old.txt"][..],
                        SIZE => &["3:sub\\old.txt"],
                        _ => &["3:sub\\old.txt", "2:sub\\old.txt"],
                    };
                    assert_eq!(read(&mut watcher), want, "{filter} {write} {delete} {split}");
                    assert!(!watcher.has_doubts());
                }
            }
        }
    }
}

/// Window/watch_delete_tree。只看到过老名字，没看到过的硬链接、同名另一份和临时号不能作证。
#[test]
fn unseen_deletions_stay_before_the_mark() {
    let mut watcher = Watcher::new(ALL, true, START, ROOM);
    let name = "sub\\old.txt";
    let temporary = 1 << 63 | 8;
    watcher.saw(&[wrote_to(name, 7), wrote_to("sub\\empty", temporary), wrote_to("sub\\zero", 0)]);
    read(&mut watcher);
    for one in [
        removed("sub\\alias", 7),
        removed("other\\old.txt", 7),
        removed(name, 9),
        removed("sub\\empty", temporary),
        removed("sub\\zero", 0),
        Happened { folder: true, ..removed(name, 7) },
        Happened { file: None, ..removed(name, 7) },
        Happened { now: Some(now(8, 5, 900, 1002)), ..removed(name, 7) },
        left(name, 7),
    ] {
        assert!(watcher.after_mark(vec![(9, one)], 10).is_empty());
    }
    // Window/watch_room_1。放不下就报重扫，下一次再听到这一件也不重复交。
    let gone = || vec![(9, removed(name, 7))];
    watcher.saw(&watcher.after_mark(gone(), 10));
    assert_eq!(watcher.take(1), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: Vec::new() }));
    assert!(watcher.after_mark(gone(), 10).is_empty());
}

/// Window/watch_delete_tree 的 young。等记号时看到的旧文件没改过，删除上还带着以前的「建过」。
#[test]
fn waiting_for_the_mark_does_not_create_an_old_file() {
    let mut watcher = Watcher::new(ALL, true, START, ROOM);
    watcher.settle();
    let name = "sub\\young.txt";
    let old = event(name, Some(now(7, 5, 900, 999)));
    let gone = Happened { created: true, ..removed(name, 7) };
    watcher.saw(&watcher.after_mark(vec![(7, old), (8, gone)], 10));
    assert_eq!(read(&mut watcher), ["2:sub\\young.txt"]);
}

/// Window/watch_delete_tree 的 made。给底座刚建的名字和新文件号留着新增，旧号不能套用。
#[test]
fn a_new_subfolder_file_keeps_both_actions() {
    for id in [7, 21] {
        let mut watcher = Watcher::new(FILE_NAME, true, START, ROOM);
        watcher.numbered_from(20);
        let name = "sub\\young.txt";
        let mut old = event(name, Some(now(id, 5, 900, 999)));
        if id == 7 {
            watcher.made(old.name.clone());
        } else {
            old.created = true;
        }
        let gone = Happened { created: true, ..removed(name, id) };
        watcher.saw(&watcher.after_mark(vec![(7, old), (8, gone)], 10));
        assert_eq!(read(&mut watcher), ["1:sub\\young.txt", "2:sub\\young.txt"]);
    }
}

/// 短串试遍所有断点组合。每批都让程序来取，不能靠最后一批抵消前面多报的，也不能把改名拆给两次读。
fn replay(question: &str, events: &[Happened]) {
    let deep = question.starts_with("deep_");
    let filter = if question.starts_with("contents_") { LAST_WRITE } else { ALL };
    for cuts in 0..1 << (events.len() - 1) {
        let mut watcher = Watcher::new(filter, deep, START, ROOM);
        match question {
            "renamed_then_gone" => watcher.has([file("r", 9)]),
            "a_name_like_a_temporary_gone" => watcher.has([file(".keainie-notes.tmp", 10)]),
            _ => watcher.has([file("doc", 7)]),
        }
        watcher.numbered_from(10);
        let mut start = 0;
        let mut lines = Vec::new();
        for end in 0..events.len() {
            if end + 1 != events.len() && cuts & (1 << end) == 0 {
                continue;
            }
            watcher.saw(&events[start..=end]);
            start = end + 1;
            let batch = read_up_to(&mut watcher, ROOM);
            assert!(!batch.last().is_some_and(|s| s.starts_with("4:")), "{question} 断点 {cuts:b}");
            lines.extend(batch);
        }
        check(question, &lines.join(" "), cuts);
        assert!(!watcher.has_doubts(), "{question} 断点 {cuts:b} 还在等下文");
    }
}

#[test]
fn saving_in_batches() {
    for (prefix, question) in [("", "save_over"), ("sub\\", "deep_save_over")] {
        let (tmp, doc) = (format!("{prefix}doc.tmp"), format!("{prefix}doc"));
        let created = Happened { created: true, ..wrote_to(&tmp, 11) };
        let away = Happened { around: true, ..left(&tmp, 11) };
        let here = Happened { renamed: true, ..wrote_to(&doc, 11) };
        let old = Happened { now: here.now, ..left(&doc, 7) };
        let save = [created.clone(), away.clone(), old, here.clone()];
        replay(question, &save);
        if prefix.is_empty() {
            replay("contents_save_over", &save);
            let delete = [removed(&doc, 7), created, away, here];
            replay("save_delete_then_rename", &delete);
            replay("contents_save_delete_then_rename", &delete);
        }
    }
    let back = Happened { created: true, ..wrote_to("doc", 11) };
    let rewrite = [Happened { now: back.now, ..removed("doc", 7) }, back];
    for question in ["delete_then_write_back", "contents_delete_then_write_back", "contents_DeleteFile_then_write_back"]
    {
        replay(question, &rewrite);
    }
}

#[test]
fn a_repeated_old_name_keeps_the_write() {
    // 参照 a_rename_told_in_two_batches_is_still_one：下一批又说一遍旧名，第二遍只有改名标志。
    // 写临时稿和改名合在第一件里；只听内容的也要听到那一笔。
    let away = Happened { around: true, ..left("doc.tmp", 11) };
    let first = Happened { created: true, written: true, ..away.clone() };
    let here = Happened { renamed: true, ..wrote_to("doc", 11) };
    for question in ["contents_save_over", "save_over"] {
        replay(question, &[first.clone(), away.clone(), here.clone()]);
        // 先见到空稿，随后旧名连报三遍，只有头一次说写过。
        let empty = Happened { created: true, ..event("doc.tmp", Some(now(11, 0, 1001, 1001))) };
        replay(question, &[empty, first.clone(), away.clone(), away.clone(), here.clone()]);
        // 同一笔已经在建临时稿时说过，旧名上再带着写过的标志也不重报。
        let made = Happened { created: true, ..wrote_to("doc.tmp", 11) };
        replay(question, &[made, first.clone(), away.clone(), here.clone()]);
    }
}

#[test]
fn short_lived_names() {
    let temp = Happened { created: true, ..removed("t", 11) };
    replay("temp_delete_on_close", std::slice::from_ref(&temp));
    let written = Happened { written: true, ..temp };
    for question in ["made_then_gone_by_handle", "made_then_DeleteFile"] {
        replay(question, std::slice::from_ref(&written));
    }
    replay("made_then_moved_out", &[Happened { renamed: true, removed: false, ..written }]);
    for question in ["folder_made_then_gone_by_handle", "folder_made_then_RemoveDirectory"] {
        replay(question, &[Happened { folder: true, created: true, ..removed("d", 11) }]);
    }
    replay("a_name_like_a_temporary", &[Happened { created: true, ..wrote_to(".keainie-notes.tmp", 11) }]);
    replay("a_name_like_a_temporary_gone", &[removed(".keainie-notes.tmp", 10)]);
}

#[test]
fn renames_and_moves() {
    replay("case_only", &[Happened { around: true, ..left("doc", 7) }, came("DOC", 7)]);
    // 先听到 r 走时，在监看范围里仍能查到它；听到 s 时已删。两头同时听到且已删见上层的 the_two_ends_of_a_rename_are_matched_by_file。
    replay(
        "renamed_then_gone",
        &[Happened { around: true, ..left("r", 9) }, Happened { removed: true, ..left("s", 9) }],
    );
    replay("deep_gone_then_moved_in", &[removed("sub\\b", 8), came("sub\\c", 9)]);
    replay("deep_moved_out_then_moved_in", &[left("sub\\b", 8), came("sub\\c", 9)]);
}

/// watched.c 的 two_folders_renaming。两夹同名，旧名交错，新名倒序到，按文件号配，不能串夹。
#[test]
fn two_folders_renaming() {
    let mut old = Vec::new();
    let mut new = Vec::new();
    let mut expected = Vec::new();
    for i in 0..200 {
        for (folder, id) in [("sub", 2 * i + 1), ("sub2", 2 * i + 2)] {
            let (from, to) = (format!("{folder}\\r{i}"), format!("{folder}\\s{i}"));
            old.push(Happened { around: true, ..left(&from, id) });
            new.push(came(&to, id));
            expected.extend([format!("4:{from}"), format!("5:{to}")]);
        }
    }
    new.reverse();
    let cut = old.len();
    old.extend(new);
    // 整批、只等一头、等全部新名。第二批不能漏掉第一批末尾还没配上的那一个。
    for split in [0, 1, cut] {
        let mut watcher = Watcher::new(ALL, true, START, ROOM);
        watcher.has([]);
        watcher.saw(&old[..split]);
        assert!(!watcher.is_ready());
        assert_eq!(watcher.has_doubts(), split != 0);
        watcher.saw(&old[split..]);
        let lines = read_up_to(&mut watcher, ROOM);
        assert_eq!(lines, expected);
        let count = |action| lines.iter().filter(|s| s.starts_with(action)).count();
        let (old, new) = (count("4:"), count("5:"));
        check("two_folders_renaming", &format!("old={old} new={new} other={}", lines.len() - old - new), split);
        assert!(!watcher.has_doubts());
    }
}
