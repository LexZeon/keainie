// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 Window/watch_replace、watch_between、WD/save_over。按名字筛选，没有写入那条。
use super::*;

fn saved() -> Saved {
    Saved::new(file("稿.tmp", 12).0, file("doc", 7).0, 12, 7)
}

fn before(filter: u32, temp: bool) -> Watcher {
    let mut list = vec![file("doc", 7), file("other", 8)];
    if temp {
        list.push(file("稿.tmp", 12));
    }
    names_at_start(filter, list)
}

fn after() -> Vec<Listed> {
    vec![file("other", 8), file("doc", 12)]
}

#[test]
fn delayed_save_in_parts() {
    let temp = Happened { created: true, written: true, around: true, ..left("稿.tmp", 12) };
    let old = Happened { file: Some(7), removed: true, ..came("doc", 12) };
    let new = came("doc", 12);
    for known in [true, false] {
        for order in [[0, 1, 2], [1, 0, 2], [0, 2, 1]] {
            for cuts in 0..4 {
                let stream = order.map(|i| [&temp, &old, &new][i].clone());
                let mut watcher = before(FILE_NAME, known);
                watcher.check_saves(&[saved()], &after());
                let mut want = vec!["2:doc", "4:稿.tmp", "5:doc"];
                if !known {
                    want.insert(0, "1:稿.tmp");
                }
                assert_eq!(read(&mut watcher), want);
                let mut start = 0;
                for end in 1..=3 {
                    if end == 3 || cuts & (1 << (end - 1)) != 0 {
                        watcher.saw(&stream[start..end]);
                        assert_eq!(read(&mut watcher), Vec::<String>::new(), "{order:?} {cuts} {end}");
                        start = end;
                    }
                }
                assert!(!watcher.has_doubts() && !watcher.waiting_for_rename());
                assert!(watcher.differs(after()).is_empty());
                watcher.saw(&[left("doc", 12), came("finished", 12)]);
                assert_eq!(read(&mut watcher), ["4:doc", "5:finished"]);
            }
        }
    }
}

/// Window/watch_replace、watch_room_1、watch_between。写不下整次覆盖就交重扫，
/// 头一条也不留。迟到的消息不该在下一次取通知时把剩下两条交出来。
#[test]
fn save_records_or_a_rescan() {
    for room in 0..=64 {
        let mut watcher = before(FILE_NAME | DIR_NAME, true);
        watcher.most = room;
        watcher.check_saves(&[saved()], &after());
        let actual = watcher.take(4096);
        if room < 64 {
            assert_eq!(actual, Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }), "{room}");
        } else {
            let answer = actual.expect("整次覆盖放得下");
            assert_eq!(answer.status, Status::SUCCESS);
            assert_eq!(answer.bytes.len(), 62);
            assert_eq!(unpack(&answer.bytes), ["2:doc", "4:稿.tmp", "5:doc"]);
        }
        watcher.saw(&[Happened { created: true, ..left("稿.tmp", 12) }, came("doc", 12)]);
        assert_eq!(watcher.take(4096), None);
        assert!(watcher.differs(after()).is_empty());
    }
}

/// Window/watch_between、watch_write_names_only。不能用新名单编造两件事的次序，
/// 更不能因有一份过期的凭据，把另一个文件的名字吞掉。
#[test]
fn a_save_needs_both_versions_and_the_rest_of_the_list() {
    for filter in [DIR_NAME, LAST_WRITE, FILE_NAME | SIZE, 0] {
        let mut watcher = before(filter, true);
        watcher.check_saves(&[saved()], &after());
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
        assert_eq!(watcher.known.get(&saved().to).map(|k| k.id), Some(7));
    }
    for hint in [
        Saved { file: 9, ..saved() },
        Saved { replaced: 8, ..saved() },
        Saved { from: file("x", 12).0, ..saved() },
        Saved { to: file("other", 7).0, ..saved() },
        Saved { from: file("sub\\稿.tmp", 12).0, ..saved() },
        saved(),
    ] {
        let mut watcher = before(FILE_NAME, true);
        for names in [
            vec![file("doc", 12)],
            vec![file("doc", 12), file("other", 9)],
            vec![file("doc", 12), file("other", 12)],
            vec![file("doc", 12), file("other", 8), file("稿.tmp", 13)],
            vec![file("doc", 12), file("doc", 12)],
            vec![file("doc", 12), file("稿.tmp", 12)],
            vec![file("doc", 9), file("other", 8)],
            vec![(file("doc", 12).0, 12, true), file("other", 8)],
        ] {
            watcher.check_saves(std::slice::from_ref(&hint), &names);
            assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
        }
        let exact = hint.file == 12 && hint.replaced == 7 && hint.from == saved().from && hint.to == saved().to;
        watcher.check_saves(&[hint], &after());
        assert_eq!(watcher.is_ready(), exact);
        watcher.saw(&[left("稿.tmp", 12), came("doc", 12)]);
        assert_eq!(read(&mut watcher), ["2:doc", "4:稿.tmp", "5:doc"]);
        watcher.check_saves(&[saved()], &after());
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
    }
}

/// WD/save_over、Window/watch_between。第二份临时稿占了原名，迟来的第一对不应当把它搬走。
#[test]
fn a_second_draft_reuses_the_name() {
    let mut watcher = before(FILE_NAME, false);
    watcher.check_saves(&[saved()], &after());
    assert_eq!(read(&mut watcher), ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"]);
    let new = Happened { created: true, ..wrote_to("稿.tmp", 13) };
    watcher.saw(std::slice::from_ref(&new));
    assert_eq!(read(&mut watcher), ["1:稿.tmp"]);
    watcher.saw(&[Happened { now: new.now, ..left("稿.tmp", 12) }, came("doc", 12)]);
    assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
    let next = Saved { replaced: 12, file: 13, ..saved() };
    let list = vec![file("doc", 13), file("other", 8)];
    watcher.check_saves(&[next], &list);
    assert_eq!(read(&mut watcher), ["2:doc", "4:稿.tmp", "5:doc"]);
    watcher.saw(&[left("稿.tmp", 13), came("doc", 13)]);
    assert!(!watcher.is_ready() && watcher.differs(list).is_empty());
}

/// WD/save_over。连续存盘沿用临时名，上一轮走的是另一个文件，不能挡住这一次创建。
#[test]
fn each_save_has_a_different_draft() {
    let mut watcher = before(FILE_NAME, false);
    let mut replaced = 7;
    for id in 12..112 {
        let list = vec![file("doc", id), file("other", 8)];
        watcher.check_saves(&[Saved { file: id, replaced, ..saved() }], &list);
        assert_eq!(read(&mut watcher), ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"]);
        watcher.saw(&[Happened { created: true, ..left("稿.tmp", id) }, came("doc", id)]);
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
        assert!(watcher.differs(list).is_empty());
        replaced = id;
    }
}

/// WD/save_over。只化解这一份稿的建成消息。另一个文件也说不准时仍等原流。
#[test]
fn a_save_only_resolves_its_own_creation() {
    let mut watcher = before(FILE_NAME, false);
    let made = |name, id| Happened { created: true, file: Some(id), ..event(name, None) };
    watcher.saw(&[made("稿.tmp", 12), made("x", 13)]);
    assert_eq!(read(&mut watcher), ["1:稿.tmp", "1:x"]);
    watcher.check_saves(&[saved()], &after());
    assert!(watcher.has_doubts() && !watcher.is_ready());
    watcher.saw(&[Happened { file: Some(13), removed: true, ..event("x", None) }]);
    assert_eq!(read(&mut watcher), ["2:x"]);
    watcher.check_saves(&[saved()], &after());
    assert_eq!(read(&mut watcher), ["2:doc", "4:稿.tmp", "5:doc"]);
    assert!(!watcher.has_doubts());
}

/// WD/save_over、Window/watch_between。第二稿覆盖时第一稿的消息一条都没到。
#[test]
fn delayed_first_draft_after_a_second_save() {
    let mut watcher = before(FILE_NAME, false);
    let mut replaced = 7;
    for id in 12..15 {
        let list = vec![file("doc", id), file("other", 8)];
        watcher.check_saves(&[Saved { file: id, replaced, ..saved() }], &list);
        assert_eq!(read(&mut watcher), ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"], "稿 {id}");
        replaced = id;
    }
}

fn three() -> Vec<Saved> {
    let mut run = vec![saved()];
    for id in [13, 14] {
        run.push(Saved { file: id, replaced: id - 1, ..saved() });
    }
    run
}

fn final_names() -> Vec<Listed> {
    vec![file("doc", 14), file("other", 8)]
}

/// WD/save_over、Window/watch_between。中间稿已经被盖掉，Mac 可能只说其中一头。
/// 最后一稿的两头还能对上。每一种切法都再试一次只剩末稿、旧稿后到和名字上另有新稿。
#[test]
fn earlier_drafts_in_any_batch() {
    let temp = |id| Happened { created: true, around: id == 14, ..left("稿.tmp", id) };
    let old = |id| Happened { file: Some(id), removed: true, ..came("doc", 14) };
    let first = [temp(12), old(7), Happened { removed: false, ..old(12) }, temp(13), old(12), old(13)];
    let last = [temp(14), came("doc", 14)];
    let mut runs = 0;
    for mask in 0..64 {
        let older: Vec<_> =
            first.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, e)| e.clone()).collect();
        for before_last in [true, false] {
            let events = if before_last { [&older[..], &last].concat() } else { [&last[..], &older].concat() };
            for cuts in 0..1 << (events.len() - 1) {
                let mut watcher = before(FILE_NAME, false);
                watcher.check_saves(&three(), &final_names());
                assert_eq!(read(&mut watcher), ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"].repeat(3));
                let mut start = 0;
                for end in 1..=events.len() {
                    if end == events.len() || cuts & (1 << (end - 1)) != 0 {
                        watcher.saw(&events[start..end]);
                        assert!(!watcher.is_ready(), "留 {mask} 切 {cuts} 到 {end}");
                        start = end;
                    }
                }
                assert!(!watcher.has_doubts() && !watcher.waiting_for_rename());
                assert!(watcher.differs(final_names()).is_empty());
                watcher.saw(&[Happened { created: true, ..wrote_to("稿.tmp", 15) }]);
                assert_eq!(read(&mut watcher), ["1:稿.tmp"]);
                watcher.saw(&[temp(13), old(13), left("稿.tmp", 15), came("doc", 15)]);
                assert_eq!(read(&mut watcher), ["2:doc", "4:稿.tmp", "5:doc"]);
                runs += 1;
            }
        }
    }
    eprintln!("连续存盘分批 {runs} 组");
    assert_eq!(runs, 2916);
}

/// Window/watch_replace、watch_between。借正名当临时名、换错旧号或一稿多名，不能据末稿猜中间步骤。
#[test]
fn only_unbroken_saves_on_the_same_document() {
    let mut run = vec![saved()];
    let next = Saved { file: 13, replaced: 12, ..saved() };
    for wrong in [
        Saved { replaced: 9, ..next.clone() },
        Saved { file: 7, ..next.clone() },
        Saved { file: 12, ..next.clone() },
        Saved { to: file("other", 8).0, ..next.clone() },
        Saved { from: saved().to, ..next.clone() },
    ] {
        assert!(!wrong.follows(&run));
    }
    assert!(next.follows(&run));
    run.push(next.clone());
    let mut watcher = before(FILE_NAME, true);
    for names in [after(), final_names(), vec![file("doc", 13), file("other", 9)]] {
        watcher.check_saves(&run, &names);
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
    }
    let mut links = names_at_start(FILE_NAME, vec![file("doc", 7), file("extra", 13)]);
    links.check_saves(&three(), &[file("doc", 14), file("extra", 13)]);
    assert!(!links.is_ready());
    let stale = [saved(), Saved { file: 9, ..next }];
    watcher.check_saves(&stale, &[file("doc", 9), file("other", 8)]);
    assert!(!watcher.is_ready());
    watcher.check_saves(&three(), &final_names());
    let mut want = vec!["2:doc", "4:稿.tmp", "5:doc"];
    want.extend(["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"].repeat(2));
    assert_eq!(read(&mut watcher), want);
}

/// Window/watch_room_1。整串装不下时只交重扫，末稿仍在名单里，原流不能重新送出半截。
#[test]
fn repeated_save_room_and_limit() {
    let mut run = vec![saved()];
    for i in 1..=MOST_GONE as u64 {
        let next = Saved { file: 12 + i, replaced: 11 + i, ..saved() };
        assert_eq!(next.follows(&run), i < MOST_GONE as u64);
        if next.follows(&run) {
            run.push(next);
        }
    }
    let last = 11 + MOST_GONE as u64;
    let mut watcher = before(FILE_NAME, false);
    watcher.most = 8192;
    watcher.check_saves(&run, &[file("doc", last), file("other", 8)]);
    assert_eq!(read_up_to(&mut watcher, 8192), ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"].repeat(MOST_GONE));
    let next = Saved { file: last + 1, replaced: last, ..saved() };
    assert!(!watcher.can_check_saves(std::slice::from_ref(&next)));
    for id in 12..last {
        watcher.saw(&[left("稿.tmp", id), Happened { file: Some(id), ..came("doc", last) }]);
    }
    watcher.saw(&[left("稿.tmp", last), came("doc", last)]);
    assert!(!watcher.is_ready() && watcher.can_check_saves(std::slice::from_ref(&next)));
    watcher.check_saves(&[next], &[file("doc", last + 1), file("other", 8)]);
    assert_eq!(read(&mut watcher), ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"]);
    for room in [0, 64, 88, 132, 263] {
        let mut watcher = before(FILE_NAME, false);
        watcher.most = room;
        watcher.check_saves(&three(), &final_names());
        assert_eq!(watcher.take(4096), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
        assert!(watcher.differs(final_names()).is_empty());
        for id in 12..=14 {
            watcher.saw(&[
                Happened { created: true, ..left("稿.tmp", id) },
                Happened { file: Some(id), ..came("doc", 14) },
            ]);
            assert!(!watcher.is_ready());
        }
        watcher.most = 4096;
        watcher.saw(&[left("doc", 14), came("done", 14)]);
        assert_eq!(read(&mut watcher), ["4:doc", "5:done"]);
    }
}

/// Window/watch_rename、WD/save_over。末稿另外改名，同一批有旧消息和新文件，仍须按次序交付。
#[test]
fn the_latest_draft_can_move_again() {
    let mut watcher = before(FILE_NAME, false);
    watcher.check_saves(&three(), &final_names());
    assert_eq!(read(&mut watcher).len(), 12);
    watcher.saw(&[
        left("稿.tmp", 12),
        left("稿.tmp", 14),
        Happened { created: true, ..wrote_to("added", 15) },
        came("final", 14),
        left("doc", 12),
        left("doc", 13),
    ]);
    assert_eq!(read(&mut watcher), ["4:doc", "5:final", "1:added"]);
    assert!(!watcher.has_doubts() && !watcher.waiting_for_rename());
    assert!(watcher.differs(vec![file("final", 14), file("added", 15), file("other", 8)]).is_empty());
}

fn other() -> Saved {
    Saved::new(file("x.tmp", 13).0, file("other", 8).0, 13, 8)
}

/// WD/save_over、Window/watch_between。两件各有三条原流消息。按每件内部的三种次序，
/// 遍历两件交错的二十种顺序和所有分批位置，核对迟报、两件都确认后再次使用临时名。
#[test]
fn two_documents_in_any_batch() {
    let messages = |from, to, id, replaced| {
        [
            Happened { created: true, around: true, ..left(from, id) },
            Happened { file: Some(replaced), removed: true, ..came(to, id) },
            came(to, id),
        ]
    };
    let both = [messages("稿.tmp", "doc", 12, 7), messages("x.tmp", "other", 13, 8)];
    let orders = [[0, 1, 2], [1, 0, 2], [0, 2, 1]];
    let names = [file("other", 13), file("doc", 12)];
    let mut runs = 0;
    for a in orders {
        for b in orders {
            for mix in (0u32..64).filter(|x| x.count_ones() == 3) {
                let mut pos = [0, 0];
                let mut events = Vec::new();
                for i in 0..6 {
                    let k = ((mix >> i) & 1) as usize;
                    events.push(both[k][[a, b][k][pos[k]]].clone());
                    pos[k] += 1;
                }
                for cuts in 0..32 {
                    let mut watcher = before(FILE_NAME, false);
                    watcher.check_saves(&[saved(), other()], &names);
                    assert_eq!(
                        read(&mut watcher),
                        ["1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc", "1:x.tmp", "2:other", "4:x.tmp", "5:other"]
                    );
                    let mut start = 0;
                    for end in 1..=events.len() {
                        if end == events.len() || cuts & (1 << (end - 1)) != 0 {
                            watcher.saw(&events[start..end]);
                            assert!(!watcher.is_ready(), "{a:?} {b:?} {mix} {cuts} {end}");
                            start = end;
                        }
                    }
                    assert!(!watcher.has_doubts() && !watcher.waiting_for_rename() && watcher.halves.is_empty());
                    assert!(watcher.differs(names.to_vec()).is_empty());
                    watcher.saw(&[Happened { created: true, ..wrote_to("x.tmp", 14) }]);
                    assert_eq!(read(&mut watcher), ["1:x.tmp"]);
                    runs += 1;
                }
            }
        }
    }
    eprintln!("多文件分批 {runs} 组");
    assert_eq!(runs, 5760);
}

/// Window/watch_replace、watch_between。名单不全、交叉用名或同号多名，不能只报第一份。
#[test]
fn all_documents_or_none() {
    let names = [file("other", 13), file("doc", 12)];
    let mut watcher = before(FILE_NAME, true);
    for wrong in [
        Saved { replaced: 7, ..other() },
        Saved { replaced: 12, ..other() },
        Saved { file: 12, ..other() },
        Saved { file: 7, ..other() },
        Saved { from: saved().from, ..other() },
        Saved { from: saved().to, ..other() },
        Saved { to: saved().from, ..other() },
    ] {
        watcher.check_saves(&[saved(), wrong], &names);
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
    }
    for wrong in [file("other", 8), file("other", 14), file("x.tmp", 13), (other().to, 13, true), file("doc", 12)] {
        watcher.check_saves(&[saved(), other()], &[file("doc", 12), wrong]);
        assert!(!watcher.is_ready() && !watcher.waiting_for_rename());
    }
    let mut with_link = before(FILE_NAME, false);
    with_link.has([file("alias", 8)]);
    with_link.check_saves(&[saved(), other()], &[names[0].clone(), names[1].clone(), file("alias", 8)]);
    assert!(!with_link.is_ready());
    watcher.check_saves(&[saved(), other()], &names);
    assert_eq!(read(&mut watcher), ["2:doc", "4:稿.tmp", "5:doc", "1:x.tmp", "2:other", "4:x.tmp", "5:other"]);
    watcher.saw(&[left("稿.tmp", 12), came("doc", 12)]);
    assert!(watcher.waiting_for_rename() && !watcher.is_ready());
    watcher.saw(&[left("x.tmp", 13), came("finished", 13)]);
    assert_eq!(read(&mut watcher), ["4:other", "5:finished"]);
    assert!(!watcher.waiting_for_rename());
}

/// Window/watch_room_1、WD/save_over。分批取到重扫后，不再报中间稿或半套改名。
#[test]
fn interleaved_saves_overflow() {
    let saves = [saved(), other(), Saved { file: 14, replaced: 12, ..saved() }];
    let names = [file("doc", 14), file("other", 13)];
    for room in [0, 88, 160, 200, 256] {
        let mut watcher = before(FILE_NAME, false);
        watcher.most = room;
        watcher.check_saves(&saves, &names);
        assert_eq!(watcher.take(4096), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
        assert!(!watcher.waiting_for_rename() && watcher.differs(names.to_vec()).is_empty());
        for (from, to, id, last) in [("稿.tmp", "doc", 12, 14), ("x.tmp", "other", 13, 13), ("稿.tmp", "doc", 14, 14)]
        {
            watcher.saw(&[Happened { created: true, ..left(from, id) }, Happened { file: Some(id), ..came(to, last) }]);
            assert!(!watcher.is_ready());
        }
    }
}

/// Window/watch_between、watch_room_1。上限由所有正名共用。确认任意一件后，
/// 可以再接一稿，其他件仍须能各自确认。
#[test]
fn limit_is_shared_by_all_documents() {
    let mut watcher = Watcher::new(FILE_NAME, false, START, 16384);
    watcher.numbered_from(100);
    let mut saves = Vec::new();
    let mut names = Vec::new();
    for i in 1..=MOST_GONE as u64 + 1 {
        let from = format!("tmp{i}");
        let to = format!("doc{i}");
        watcher.has([file(&to, i)]);
        let save = Saved::new(file(&from, i + 100).0, file(&to, i).0, i + 100, i);
        if i > MOST_GONE as u64 {
            assert!(!watcher.can_queue_save(&saves, &save, true));
            names.push(file(&to, i));
            break;
        }
        assert!(watcher.can_queue_save(&saves, &save, true));
        saves.push(save);
        names.push(file(&to, i + 100));
    }
    watcher.check_saves(&saves, &names);
    assert_eq!(read_up_to(&mut watcher, 16384).len(), MOST_GONE * 4);
    let next = Saved::new(file("tmp1", 201).0, file("doc1", 101).0, 201, 101);
    assert!(!watcher.can_check_saves(std::slice::from_ref(&next)));
    watcher.saw(&[left("tmp9", 109), came("doc9", 109)]);
    names[0] = file("doc1", 201);
    watcher.check_saves(&[next], &names);
    assert_eq!(read(&mut watcher), ["1:tmp1", "2:doc1", "4:tmp1", "5:doc1"]);
    for i in (1..=MOST_GONE as u64).rev().filter(|i| *i != 9) {
        let id = if i == 1 { 201 } else { i + 100 };
        watcher.saw(&[left(&format!("tmp{i}"), id), came(&format!("doc{i}"), id)]);
        assert!(!watcher.is_ready());
    }
    assert!(!watcher.waiting_for_rename() && watcher.differs(names).is_empty());
}

/// WD/save_over、Window/watch_between。换临时名、再换回去，覆盖次序由三次改名给出。
/// 补报分四种批次。三稿的旧消息正序、倒序送回，末稿保留两头的先后。
#[test]
fn rotate_drafts_in_any_batch() {
    let mut runs = 0;
    for last in ["终.tmp", "稿.tmp"] {
        let drafts = ["稿.tmp", "乙.tmp", last];
        let saves = rotating(drafts);
        let mut events = Vec::new();
        for (name, id, old) in [("稿.tmp", 12, 7), ("乙.tmp", 13, 12), (last, 14, 13)] {
            events.extend([
                Happened { created: true, around: id == 14, ..left(name, id) },
                Happened { file: Some(old), removed: true, ..came("doc", 14) },
                Happened { file: Some(id), ..came("doc", 14) },
            ]);
        }
        for order in [[0, 1, 2, 3, 4, 5, 6, 7, 8], [6, 8, 7, 5, 4, 3, 2, 1, 0]] {
            let stream = order.map(|i| events[i].clone());
            for checks in 0..4 {
                for cuts in 0..256 {
                    let mut w = before(FILE_NAME, false);
                    let mut start = 0;
                    for end in 1..=3 {
                        if end == 3 || checks & (1 << (end - 1)) != 0 {
                            w.check_saves(&saves[start..end], &[file("doc", 11 + end as u64), file("other", 8)]);
                            let want: Vec<_> = drafts[start..end]
                                .iter()
                                .flat_map(|name| {
                                    [format!("1:{name}"), "2:doc".into(), format!("4:{name}"), "5:doc".into()]
                                })
                                .collect();
                            assert_eq!(read(&mut w), want, "{checks} {start} {end}");
                            start = end;
                        }
                    }
                    start = 0;
                    for end in 1..=stream.len() {
                        if end == stream.len() || cuts & (1 << (end - 1)) != 0 {
                            w.saw(&stream[start..end]);
                            assert_eq!(read(&mut w), Vec::<String>::new(), "{order:?} {checks} {cuts} {end}");
                            start = end;
                        }
                    }
                    assert!(!w.has_doubts() && !w.waiting_for_rename() && w.halves.is_empty());
                    assert!(w.differs(final_names()).is_empty());
                    w.saw(&[Happened { created: true, ..wrote_to("乙.tmp", 15) }]);
                    assert_eq!(read(&mut w), ["1:乙.tmp"]);
                    runs += 1;
                }
            }
        }
    }
    eprintln!("轮换分批 {runs} 组");
    assert_eq!(runs, 4096);
}

fn rotating(names: [&str; 3]) -> [Saved; 3] {
    let mut saves = [saved(), Saved { file: 13, replaced: 12, ..saved() }, Saved { file: 14, replaced: 13, ..saved() }];
    for (save, name) in saves.iter_mut().zip(names) {
        save.from = name.encode_utf16().collect();
    }
    saves
}

/// Window/watch_between。名单已经有的临时名不补新增。没见过的第二稿要有新建时间依据。
#[test]
fn rotate_known_and_unseen() {
    let saves = rotating(["稿.tmp", "乙.tmp", "稿.tmp"]);
    let mut w = before(FILE_NAME, false);
    assert!(!w.can_queue_save(&saves[..1], &saves[1], false));
    assert!(w.can_queue_save(&saves[..1], &saves[1], true));
    assert!(!w.can_queue_save(&saves[..2], &saves[2], false));
    w.has([file("乙.tmp", 13), file("稿.tmp", 12)]);
    assert!(w.can_queue_save(&saves[..1], &saves[1], false));
    assert!(!w.can_queue_save(&saves[..2], &saves[2], false));
    w.check_saves(&saves, &final_names());
    assert_eq!(
        read(&mut w),
        ["2:doc", "4:稿.tmp", "5:doc", "2:doc", "4:乙.tmp", "5:doc", "1:稿.tmp", "2:doc", "4:稿.tmp", "5:doc"]
    );
}

/// Window/watch_between。前一批里另一件的临时名还没确认，第二稿也不能借用。
/// 旧号换名字再来，仍有迟到的消息认这个号，不把它当成新建的稿。
#[test]
fn rotate_avoids_other_pending_names_and_old_numbers() {
    let mut w = before(FILE_NAME, false);
    w.check_saves(&[other()], &[file("other", 13), file("doc", 7)]);
    assert_eq!(read(&mut w).len(), 4);
    for from in ["x.tmp", "other"] {
        let next = Saved { from: file(from, 14).0, file: 14, replaced: 12, ..saved() };
        w.check_saves(&[saved(), next], &[file("other", 13), file("doc", 14)]);
        assert!(!w.is_ready());
    }
    w.saw(&[left("x.tmp", 13), came("other", 13)]);
    assert!(!w.waiting_for_rename() && !w.is_ready());

    let mut w = before(FILE_NAME, false);
    w.check_saves(&rotating(["稿.tmp", "乙.tmp", "终.tmp"]), &final_names());
    assert_eq!(read(&mut w).len(), 12);
    for id in [12, 13] {
        let reused = Saved { from: file("新.tmp", id).0, file: id, replaced: 14, ..saved() };
        w.check_saves(&[reused], &[file("doc", id), file("other", 8)]);
        assert!(!w.is_ready(), "旧号 {id}");
    }
    w.saw(&[left("终.tmp", 14), came("doc", 14)]);
    assert!(!w.waiting_for_rename() && !w.is_ready());
    w.saw(&[Happened { created: true, ..wrote_to("乙.tmp", 13) }]);
    assert_eq!(read(&mut w), ["1:乙.tmp"]);
}

/// Window/watch_room_1。轮换临时名时每个中间稿都要按它自己的两头去重。
#[test]
fn rotate_overflow_and_recovery() {
    let drafts = ["稿.tmp", "乙.tmp", "终.tmp"];
    let saves = rotating(drafts);
    for room in [0, 88, 132, 216, 263] {
        let mut w = before(FILE_NAME, false);
        w.most = room;
        w.check_saves(&saves, &final_names());
        assert_eq!(w.take(4096), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
        for (name, id) in drafts.into_iter().zip(12..=14) {
            w.saw(&[Happened { created: true, ..left(name, id) }, Happened { file: Some(id), ..came("doc", 14) }]);
            assert!(!w.is_ready());
        }
        assert!(w.differs(final_names()).is_empty());
        w.most = 4096;
        w.saw(&[left("doc", 14), came("final", 14)]);
        assert_eq!(read(&mut w), ["4:doc", "5:final"]);
    }
}

/// Window/watch_between、watch_replace、WD/save_over。三稿依次覆盖，遍历每稿在自己
/// 改名前建成的全部次序。先到的新增已经在名单里，九条迟到消息在任意两条之间断开。
#[test]
fn prepared_drafts_in_creation_order() {
    let names = ["甲.tmp", "乙.tmp", "丙.tmp"];
    let saves = rotating(names);
    let mut stream = Vec::new();
    for (save, name) in saves.iter().zip(names) {
        stream.extend([
            Happened { created: true, around: save.file == 14, ..left(name, save.file) },
            Happened { removed: true, file: Some(save.replaced), ..came("doc", 14) },
            Happened { file: Some(save.file), ..came("doc", 14) },
        ]);
    }
    let mut runs = 0;
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        for second in 0..=1 {
            for third in second..=2 {
                let steps = [0, second, third];
                if order.iter().zip(steps).any(|(&i, step)| i < step) {
                    continue;
                }
                let mut drafts = Drafts::default();
                for (i, step) in order.into_iter().zip(steps) {
                    drafts.record(saves[i].from.clone(), saves[i].file, step);
                }
                for seen in 0..=steps.iter().take_while(|&&step| step == 0).count() {
                    let mut want = Vec::new();
                    for (i, name) in names.iter().enumerate() {
                        for (j, step) in order.into_iter().zip(steps).skip(seen) {
                            if step == i {
                                want.push(format!("1:{}", names[j]));
                            }
                        }
                        want.extend(["2:doc".into(), format!("4:{name}"), "5:doc".into()]);
                    }
                    for cuts in 0..256 {
                        let mut w = before(FILE_NAME, false);
                        w.has(order[..seen].iter().map(|&i| file(names[i], saves[i].file)));
                        w.check_prepared(&saves, &final_names(), &drafts);
                        assert_eq!(read(&mut w), want, "{order:?} {steps:?} {seen}");
                        let mut start = 0;
                        for end in 1..=stream.len() {
                            if end == stream.len() || cuts & (1 << (end - 1)) != 0 {
                                w.saw(&stream[start..end]);
                                assert!(!w.is_ready(), "{order:?} {steps:?} {seen} {cuts}");
                                start = end;
                            }
                        }
                        assert!(!w.waiting_for_rename() && !w.has_doubts() && w.differs(final_names()).is_empty());
                        runs += 1;
                    }
                }
            }
        }
    }
    eprintln!("预建顺序和分批 {runs} 组");
}

/// WD/save_over、watch_between。改走前不能再建同名稿；少一份新建记录时不能猜它的次序。
#[test]
fn prepared_drafts_need_the_whole_order() {
    let saves = rotating(["甲.tmp", "乙.tmp", "甲.tmp"]);
    let mut w = before(FILE_NAME, false);
    for (first, last) in [(None, 1), (Some(0), 0), (Some(1), 1), (Some(0), 3)] {
        let mut drafts = Drafts::default();
        drafts.record(saves[1].from.clone(), 13, 0);
        if let Some(step) = first {
            drafts.record(saves[0].from.clone(), 12, step);
        }
        drafts.record(saves[2].from.clone(), 14, last);
        w.check_prepared(&saves, &final_names(), &drafts);
        assert!(!w.is_ready() && !w.waiting_for_rename());
    }
    let mut drafts = Drafts::default();
    for (i, after) in [(1, 0), (0, 0), (2, 1)] {
        drafts.record(saves[i].from.clone(), saves[i].file, after);
    }
    w.check_prepared(&saves, &final_names(), &drafts);
    assert_eq!(
        read(&mut w),
        [
            "1:乙.tmp",
            "1:甲.tmp",
            "2:doc",
            "4:甲.tmp",
            "5:doc",
            "1:甲.tmp",
            "2:doc",
            "4:乙.tmp",
            "5:doc",
            "2:doc",
            "4:甲.tmp",
            "5:doc"
        ]
    );
}

/// Window/watch_room_1。新增与覆盖写不全要重扫，已核实的末稿仍然生效。
#[test]
fn prepared_overflow() {
    let saves = [saved(), other()];
    let mut drafts = Drafts::default();
    for save in saves.iter().rev() {
        drafts.record(save.from.clone(), save.file, 0);
    }
    let names = vec![file("doc", 12), file("other", 13)];
    for room in 0..176 {
        let mut w = before(FILE_NAME, false);
        w.most = room;
        w.check_prepared(&saves, &names, &drafts);
        assert_eq!(w.take(4096), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }), "{room}");
        assert!(w.differs(names.clone()).is_empty());
        w.saw(&[left("稿.tmp", 12), came("doc", 12), left("x.tmp", 13), came("other", 13)]);
        assert!(!w.is_ready());
    }
}
