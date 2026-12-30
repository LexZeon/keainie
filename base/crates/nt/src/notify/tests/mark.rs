// SPDX-License-Identifier: LGPL-2.1-or-later
//! Window/watch_rename、watch_move_tree、watch_case_names。开始盯以后查过原件，
//! Mac 迟到的记号编号可能比旧名、新名中的一个或两个都大。
use super::*;

const OLD: &str = "sub\\old.txt";
const NEW: &str = "sub\\new.txt";

fn watching(filter: u32) -> Watcher {
    let mut watcher = Watcher::new(filter, true, START, 4096);
    watcher.has([]);
    watcher.numbered_from(20);
    watcher
}

fn write() -> Happened {
    Happened { written: true, ..event(OLD, Some(now(7, 5, 900, 1001))) }
}

fn hear(watcher: &mut Watcher, held: Vec<(u64, Happened)>) {
    let batch = watcher.across_batches(held, 10);
    watcher.saw(&batch);
}

#[test]
fn rename_after_a_write() {
    for filter in [FILE_NAME, SIZE, FILE_NAME | SIZE] {
        for a in [8, 10, 11] {
            for b in [9, 10, 12] {
                for cuts in 0..4 {
                    let mut watcher = watching(filter);
                    let mut held = vec![(11, write())];
                    if cuts & 1 != 0 {
                        hear(&mut watcher, std::mem::take(&mut held));
                    }
                    held.push((a, Happened { around: true, created: true, ..left(OLD, 7) }));
                    if cuts & 2 != 0 {
                        hear(&mut watcher, std::mem::take(&mut held));
                    }
                    held.push((b, came(NEW, 7)));
                    hear(&mut watcher, held);
                    let mut want = Vec::new();
                    if filter & SIZE != 0 {
                        want.push("3:sub\\old.txt");
                    }
                    if filter & FILE_NAME != 0 {
                        want.extend(["4:sub\\old.txt", "5:sub\\new.txt"]);
                    }
                    assert_eq!(read(&mut watcher), want, "{filter} {a} {b} {cuts}");
                    assert!(!watcher.has_doubts());
                }
            }
        }
    }
}

/// Window/watch_nothing、watch_stale。另一名字、另一文件和改名前的消息都不能当这一对。
#[test]
fn a_number_alone_does_not_prove_a_rename() {
    let mut several = write();
    several.now.as_mut().unwrap().links = 2;
    let mut linked = came(NEW, 7);
    linked.now.as_mut().unwrap().links = 2;
    let mut stale = came(NEW, 7);
    stale.now.as_mut().unwrap().changed = START - 1;
    let mut replaced = came(NEW, 7);
    replaced.now.as_mut().unwrap().id = 8;
    let pair = |id| vec![left(OLD, id), came(NEW, id)];
    let old = vec![write()];
    let gone = left(OLD, 7);
    let here = came(NEW, 7);
    for (before, events) in [
        (vec![], pair(7)),
        (vec![wrote_to("sub\\other", 7)], pair(7)),
        (vec![wrote_to(OLD, 0)], pair(0)),
        (vec![wrote_to(OLD, 1 << 63 | 7)], pair(1 << 63 | 7)),
        (vec![folder(write())], pair(7)),
        (vec![several], pair(7)),
        (old.clone(), vec![gone.clone(), linked]),
        (old.clone(), vec![gone.clone(), stale]),
        (old.clone(), vec![gone.clone(), replaced]),
        (old.clone(), vec![gone.clone(), folder(here.clone())]),
        (old.clone(), vec![gone.clone(), came(NEW, 8)]),
        (old.clone(), vec![gone.clone(), here.clone(), came("sub\\third", 7)]),
        (old.clone(), vec![gone.clone(), left("sub\\other", 7), here.clone()]),
        (old.clone(), vec![Happened { file: None, ..gone.clone() }, here.clone()]),
        (old.clone(), vec![Happened { removed: true, ..gone.clone() }, here.clone()]),
        (old.clone(), vec![Happened { now: Some(now(8, 5, 900, 1001)), ..gone.clone() }, here.clone()]),
        (old, vec![event(OLD, Some(now(8, 5, 900, 1001))), gone, here]),
    ] {
        let mut watcher = watching(FILE_NAME);
        watcher.saw(&before);
        read(&mut watcher);
        let held = events.iter().cloned().map(|one| (9, one)).collect();
        let after = watcher.after_mark(held, 10);
        assert!(!after.iter().any(|one| one.renamed), "{events:?}");
    }
}

/// Window/watch_room_1、watch_between。整对只报一次。丢失或重扫以后也不能把旧事件再拼起来。
#[test]
fn late_pairs_and_short_reads() {
    for room in 0..=72 {
        for reverse in [false, true] {
            let mut watcher = watching(FILE_NAME);
            watcher.saw(&[write()]);
            let mut pair = vec![(9, left(OLD, 7)), (8, came(NEW, 7))];
            if reverse {
                pair.reverse();
            }
            hear(&mut watcher, pair.clone());
            // 头一条占 36 字节，末条只到名字末尾，34 字节（watchroom.c）。
            if room < 70 {
                assert_eq!(watcher.take(room), Some(Taken { status: Status::NOTIFY_ENUM_DIR, bytes: vec![] }));
            } else {
                assert_eq!(read_up_to(&mut watcher, room), ["4:sub\\old.txt", "5:sub\\new.txt"]);
            }
            hear(&mut watcher, pair);
            assert!(!watcher.is_ready());
            assert!(!watcher.has_doubts());
        }
    }
}

/// Window/watch_move_tree。旧的写入标志和这次的搬入合在一起，不能重报写入。
#[test]
fn previous_write_is_not_a_second_write_after_moving() {
    let mut watcher = watching(ALL);
    watcher.saw(&[write()]);
    let mut moved = came("elsewhere\\new.txt", 7);
    moved.written = true;
    moved.created = true;
    moved.now.as_mut().unwrap().written = 1001;
    hear(&mut watcher, vec![(9, left(OLD, 7)), (10, moved)]);
    assert_eq!(read(&mut watcher), ["3:sub\\old.txt", "2:sub\\old.txt", "1:elsewhere\\new.txt"]);
}

/// Window/watch_replace。目标的旧文件也见过，不能只报改名，后续同名删除仍能对上。
#[test]
fn replacing_a_seen_name_then_deleting_it() {
    let mut watcher = watching(FILE_NAME);
    watcher.saw(&[write(), event(NEW, Some(now(6, 5, 900, 1001)))]);
    hear(&mut watcher, vec![(9, left(OLD, 7)), (8, came(NEW, 7))]);
    assert_eq!(read(&mut watcher), ["2:sub\\new.txt", "4:sub\\old.txt", "5:sub\\new.txt"]);
    hear(&mut watcher, vec![(9, Happened { removed: true, file: Some(7), ..event(NEW, None) })]);
    assert_eq!(read(&mut watcher), ["2:sub\\new.txt"]);
}

/// WD/two_folders_renaming。两批分别送所有旧名和所有新名，新名倒序交。
#[test]
fn many_moves_across_the_mark() {
    let mut watcher = watching(FILE_NAME);
    watcher.most = 64000;
    watcher.numbered_from(1000);
    let mut first = Vec::new();
    let mut second = Vec::new();
    let mut want = Vec::new();
    for i in 1..=400 {
        let dir = if i % 2 == 0 { "a" } else { "b" };
        let from = format!("{dir}\\旧{i}");
        let to = format!("{dir}\\新{i}");
        watcher.saw(&[event(&from, Some(now(i, 5, 900, 1001)))]);
        first.push((9, Happened { around: true, ..left(&from, i) }));
        second.push((8, came(&to, i)));
        want.extend([format!("4:{from}"), format!("5:{to}")]);
    }
    hear(&mut watcher, first);
    assert!(!watcher.is_ready());
    assert!(watcher.has_doubts());
    second.reverse();
    hear(&mut watcher, second);
    assert_eq!(read_up_to(&mut watcher, 64000), want);
    assert!(!watcher.has_doubts());
}

/// Window/watch_delete_tree。只在原处、见过确实是旧件、听到同号删除时才补。
#[test]
fn opening_an_original_is_not_a_creation() {
    let old = now(7, 5, 800, 900);
    let name = || OLD.encode_utf16().collect::<Vec<_>>();
    let gone = |id| Happened { file: Some(id), removed: true, created: true, ..event(OLD, None) };
    for bad in [
        Now { links: 2, ..old },
        Now { changed: START, ..old },
        Now { changed: 0, ..old },
        Now { id: 0, ..old },
        Now { id: 21, ..old },
        Now { changed: START + 1, ..old },
    ] {
        let mut watcher = watching(FILE_NAME);
        watcher.opened(name(), bad);
        assert!(!watcher.known.contains_key(&name()));
    }
    let mut watcher = watching(ALL);
    watcher.opened(name(), old);
    watcher.opened(name(), Now { id: 8, ..old });
    assert_eq!(watcher.opened_count, 1);
    assert!(!watcher.is_ready());
    hear(&mut watcher, vec![(8, gone(8)), (9, gone(7)), (10, gone(7))]);
    assert_eq!(read(&mut watcher), ["2:sub\\old.txt"]);
    watcher.opened(name(), old);
    hear(&mut watcher, vec![(9, gone(7))]);
    assert!(!watcher.is_ready());
    watcher.made(name());
    watcher.opened(name(), old);
    hear(&mut watcher, vec![(11, gone(21))]);
    assert_eq!(read(&mut watcher), ["1:sub\\old.txt", "2:sub\\old.txt"]);
}

/// Window/watch_write_tree、watch_room_1。已看到的写入和新来的硬链接不由打开覆盖。
#[test]
fn opening_cannot_replace_stream_evidence() {
    let old = now(7, 5, 800, 900);
    let name = || OLD.encode_utf16().collect::<Vec<_>>();
    let mut watcher = watching(ALL);
    watcher.opened(name(), old);
    watcher.saw(&[wrote_to(OLD, 7)]);
    watcher.opened(name(), old);
    watcher.saw(&[wrote_to(OLD, 7)]);
    assert_eq!(read(&mut watcher), ["3:sub\\old.txt"]);
    hear(&mut watcher, vec![(8, left(OLD, 7)), (9, came(NEW, 7))]);
    assert_eq!(watcher.take(1).map(|taken| taken.status), Some(Status::NOTIFY_ENUM_DIR));
    assert!(!watcher.is_ready());
    let mut watcher = watching(FILE_NAME);
    assert!(!watcher.linked(name(), 7));
    watcher.opened(name(), old);
    hear(&mut watcher, vec![(9, Happened { created: true, ..event(OLD, Some(old)) })]);
    assert_eq!(read(&mut watcher), ["1:sub\\old.txt"]);
}

/// ReadDirectoryChangesW 的筛选和递归范围。缺盘号依据、过了起始期和已满都不扩名单。
#[test]
fn opening_only_fills_missing_subfolder_names() {
    let old = now(7, 5, 800, 900);
    let name = || OLD.encode_utf16().collect::<Vec<_>>();
    let mut single = Watcher::new(FILE_NAME, false, START, 4096);
    single.numbered_from(20);
    let mut late = watching(FILE_NAME);
    late.settle();
    let mut full = watching(FILE_NAME);
    full.opened_count = MOST_RECHECKED;
    for mut watcher in [single, late, full, watching(SIZE), Watcher::new(FILE_NAME, true, START, 4096)] {
        watcher.opened(name(), old);
        assert!(watcher.known.is_empty());
    }
    let mut watcher = watching(FILE_NAME);
    watcher.opened("top".encode_utf16().collect(), old);
    assert!(watcher.known.is_empty());
}

/// Window/watch_rename、watch_move_tree。计入按记号过滤、配对、入队，不计造名单、造消息和读结果。
#[test]
#[ignore = "手动计时"]
fn destination_cost() {
    for entries in [128, 4096] {
        for split in [false, true] {
            let mut times = [0; 9];
            for time in &mut times {
                let mut watcher = watching(FILE_NAME);
                watcher.numbered_from(5000);
                watcher.most = 64000;
                let mut first = Vec::new();
                let mut second = Vec::new();
                for id in 1..=entries {
                    let old = format!("sub\\old{id}");
                    watcher.opened(old.encode_utf16().collect(), now(id, 5, 800, 900));
                    if id <= 128 {
                        first.push((9, came(&format!("sub\\new{id}"), id)));
                        second.push((8, Happened { around: true, ..left(&old, id) }));
                    }
                }
                watcher.has((1025..=entries).map(|id| file(&format!("top{id}"), id)));
                if !split {
                    first.append(&mut second);
                }
                let start = std::time::Instant::now();
                hear(&mut watcher, first);
                if split {
                    hear(&mut watcher, second);
                }
                *time = start.elapsed().as_nanos() / 128;
                std::hint::black_box(watcher);
            }
            times.sort_unstable();
            eprintln!("名单 {entries}，分批 {split}，每对中位 {} 纳秒", times[4]);
        }
    }
}

/// Window/watch_rename、watch_case_names、watch_move_tree、watch_copy_tree。
/// 单独来的新名可能还带着创建、写过的旧标志。中间别的文件仍照常交给程序。
#[test]
fn destination_waits_only_for_its_original() {
    for (dest, want) in [
        (NEW, vec!["4:sub\\old.txt", "5:sub\\new.txt"]),
        ("sub\\OLD.txt", vec!["2:sub\\old.txt", "4:sub\\old.txt", "5:sub\\OLD.txt"]),
        ("new", vec!["2:sub\\old.txt", "1:new"]),
        ("else\\new", vec!["2:sub\\old.txt", "1:else\\new"]),
    ] {
        for a in [8, 10, 12] {
            for b in [9, 10, 11] {
                let mut watcher = watching(ALL);
                watcher.saw(&[write()]);
                assert_eq!(read(&mut watcher), ["3:sub\\old.txt"]);
                let mut arrival = Happened { created: true, written: true, ..came(dest, 7) };
                arrival.now.as_mut().unwrap().written = 1001;
                hear(&mut watcher, vec![(a, arrival)]);
                assert!(watcher.has_doubts() && !watcher.is_ready());
                watcher.tidy(|_| None);
                hear(
                    &mut watcher,
                    vec![(13, Happened { created: true, ..event("other", Some(now(21, 0, 1004, 1004))) })],
                );
                assert_eq!(read(&mut watcher), ["1:other"]);
                hear(&mut watcher, vec![(b, Happened { around: true, ..left(OLD, 7) })]);
                assert_eq!(read(&mut watcher), want, "{dest} {a} {b}");
                assert!(!watcher.has_doubts());
            }
        }
    }
}

/// Window/watch_move_in、watch_room_1。没有旧名就照原编号单独处理，漏报或缓冲满了交重扫。
#[test]
fn destination_expires_or_is_discarded() {
    for id in [9, 11] {
        let mut watcher = watching(FILE_NAME);
        watcher.saw(&[write()]);
        hear(&mut watcher, vec![(id, came("incoming", 7))]);
        watcher.tidy(|_| None);
        assert!(!watcher.is_ready() && watcher.has_doubts());
        watcher.tidy(|_| None);
        assert_eq!(read(&mut watcher), ["1:incoming"]);
        assert!(!watcher.has_doubts());
        for lose in [false, true] {
            let mut watcher = watching(FILE_NAME);
            watcher.saw(&[write()]);
            hear(&mut watcher, vec![(id, came(NEW, 7))]);
            if lose {
                watcher.lose();
            } else {
                hear(&mut watcher, vec![(9, left(OLD, 7))]);
            }
            assert_eq!(watcher.take(1).map(|taken| taken.status), Some(Status::NOTIFY_ENUM_DIR));
            watcher.tidy(|_| None);
            watcher.tidy(|_| None);
            assert!(!watcher.is_ready() && !watcher.has_doubts());
        }
    }
}

/// Window/watch_stale、watch_nothing。单名和时间都要对上，不能把另一个硬链接当成旧名。
#[test]
fn no_wait_without_a_unique_original() {
    let mut linked = came(NEW, 7);
    linked.now.as_mut().unwrap().links = 2;
    let mut stale = came(NEW, 7);
    stale.now.as_mut().unwrap().changed = START;
    for (seen, new) in [
        (vec![], came(NEW, 7)),
        (vec![write()], linked),
        (vec![write()], stale),
        (vec![write()], came(NEW, 8)),
        (vec![write()], folder(came(NEW, 7))),
        (vec![write(), event("other", Some(now(7, 5, 800, 900)))], came(NEW, 7)),
        (vec![write()], came(OLD, 7)),
    ] {
        let mut watcher = watching(FILE_NAME);
        watcher.saw(&seen);
        hear(&mut watcher, vec![(9, new)]);
        assert!(watcher.arrivals.is_empty());
    }
    for mut watcher in [watching(SIZE), watching(FILE_NAME)] {
        if watcher.names(false) {
            watcher.settle();
        }
        watcher.saw(&[write()]);
        hear(&mut watcher, vec![(9, came(NEW, 7))]);
        assert!(watcher.arrivals.is_empty());
    }
}

/// Window/watch_replace。换入另一份文件，原来的新名必须先结算，不能再配成一对。
#[test]
fn destination_taken_before_departure() {
    let mut watcher = watching(FILE_NAME);
    watcher.saw(&[write()]);
    hear(&mut watcher, vec![(11, came(NEW, 7))]);
    hear(&mut watcher, vec![(12, Happened { created: true, ..event(NEW, Some(now(25, 3, 1005, 1005))) })]);
    assert_eq!(read(&mut watcher), ["1:sub\\new.txt", "2:sub\\new.txt", "1:sub\\new.txt"]);
    assert!(!watcher.has_doubts());
    hear(&mut watcher, vec![(11, left(OLD, 7))]);
    assert_eq!(read(&mut watcher), ["2:sub\\old.txt"]);
}

/// WD/two_folders_renaming。两批倒着到，旧名再逆序，不让同一批的新名互相冒领。
#[test]
fn destinations_keep_their_own_numbers() {
    let mut watcher = watching(FILE_NAME);
    watcher.most = 64000;
    watcher.numbered_from(1000);
    let mut first = Vec::new();
    let mut second = Vec::new();
    let mut want = Vec::new();
    for id in 1..=400 {
        let old = format!("sub\\旧{id}");
        let new = format!("sub\\新{id}");
        watcher.opened(old.encode_utf16().collect(), now(id, 5, 800, 900));
        first.push((9, came(&new, id)));
        second.push((8, left(&old, id)));
        want.extend([format!("4:{old}"), format!("5:{new}")]);
    }
    hear(&mut watcher, first);
    assert!(!watcher.is_ready());
    second.reverse();
    hear(&mut watcher, second);
    assert_eq!(read_up_to(&mut watcher, 64000), want);
    assert!(!watcher.has_doubts());
}

/// Window/watch_create_full、watch_move_tree。搬来时真的写了内容，不能吞掉修改。
#[test]
fn move_with_a_new_write() {
    for id in [9, 11] {
        let mut watcher = watching(FILE_NAME | SIZE);
        watcher.saw(&[write()]);
        assert_eq!(read(&mut watcher), ["3:sub\\old.txt"]);
        let mut arrival = Happened { written: true, ..came("new", 7) };
        arrival.now.as_mut().unwrap().size += 1;
        hear(&mut watcher, vec![(id, arrival)]);
        hear(&mut watcher, vec![(id, left(OLD, 7))]);
        assert_eq!(read(&mut watcher), ["2:sub\\old.txt", "1:new", "3:new"]);
    }
}

/// Window/watch_between。等待有上限，满了仍能处理其余消息。丢失后不再交上轮的名字。
#[test]
fn bounded_destinations() {
    let mut watcher = watching(FILE_NAME);
    watcher.numbered_from(8000);
    let mut first = Vec::new();
    for id in 1..=MOST_RECHECKED as u64 + 1 {
        watcher.saw(&[event(&format!("sub\\old{id}"), Some(now(id, 5, 800, 900)))]);
        first.push((11, came(&format!("new{id}"), id)));
    }
    hear(&mut watcher, first);
    assert_eq!(watcher.arrivals.len(), MOST_RECHECKED);
    assert_eq!(read(&mut watcher), [format!("1:new{}", MOST_RECHECKED + 1)]);
    watcher.lose();
    assert!(watcher.arrivals.is_empty());
}

/// Window/watch_write_tree、watch_delete_tree、watch_stale。重复列目录，不能吞掉还没到的写入，
/// 也不能把已经说过的删除再报一遍。原来在表里的名字不能被列目录时看到的替换。
#[test]
fn listing_preserves_news() {
    let mut w = watching(ALL);
    let old = now(7, 5, 800, 900);
    let name: Vec<_> = OLD.encode_utf16().collect();
    w.saw_listed_file(&name, old);
    w.saw_listed_file(&name, Now { id: 8, ..old });
    w.saw_listed_file(&name, Now { size: 6, changed: 1003, ..old });
    assert_eq!(w.scanned_count, 1);
    assert!(!w.is_ready());
    hear(&mut w, vec![(8, wrote_to(OLD, 7))]);
    assert_eq!(read(&mut w), ["3:sub\\old.txt"]);
    w.saw_listed_file(&name, old);
    hear(&mut w, vec![(11, wrote_to(OLD, 7))]);
    assert!(!w.is_ready());
    let gone = Happened { file: Some(7), removed: true, created: true, ..event(OLD, None) };
    hear(&mut w, vec![(9, gone.clone())]);
    assert_eq!(read(&mut w), ["2:sub\\old.txt"]);
    w.saw_listed_file(&name, old);
    hear(&mut w, vec![(10, gone)]);
    assert!(!w.is_ready());
    assert_eq!(w.scanned_count, 1);
}

/// Window/watch_delete_tree、watch_room_1。只补起始期确实见过的原件，漏事件交重扫。
#[test]
fn listing_needs_an_unchanged_original() {
    let old = now(7, 5, 800, 900);
    let name: Vec<_> = OLD.encode_utf16().collect();
    let mut late = watching(FILE_NAME);
    late.settle();
    let mut single = Watcher::new(FILE_NAME, false, START, 4096);
    single.numbered_from(20);
    let mut made = watching(FILE_NAME);
    made.made(name.clone());
    let mut full = watching(FILE_NAME);
    full.has((0..MOST_HALVES - MOST_RECHECKED).map(|i| file(&i.to_string(), i as u64)));
    for mut w in [single, late, made, full, watching(SIZE), Watcher::new(FILE_NAME, true, START, 4096)] {
        w.saw_listed_file(&name, old);
        assert_eq!(w.scanned_count, 0);
    }
    let mut w = watching(FILE_NAME);
    w.saw_listed_file(&[97], old);
    for bad in [
        Now { links: 2, ..old },
        Now { id: 0, ..old },
        Now { id: 21, ..old },
        Now { changed: 0, ..old },
        Now { changed: START, ..old },
        Now { changed: START + 1, ..old },
    ] {
        w.saw_listed_file(&name, bad);
    }
    assert!(w.known.is_empty());
    w.saw_listed_file(&name, old);
    hear(&mut w, vec![(9, Happened { file: Some(7), removed: true, ..event(OLD, None) })]);
    assert_eq!(w.take(1).map(|t| t.status), Some(Status::NOTIFY_ENUM_DIR));
}

/// Window/watch_rename。列满一批后再用 DELETE 打开，仍能等分批的新旧两头。
#[test]
fn listing_leaves_room_for_opens() {
    let mut w = watching(FILE_NAME);
    w.numbered_from(5000);
    for i in 0..=MOST_RECHECKED {
        w.saw_listed_file(&format!("sub\\item{i}").encode_utf16().collect::<Vec<_>>(), now(30 + i as u64, 5, 800, 900));
    }
    assert_eq!(w.known.len(), MOST_RECHECKED);
    assert!(!w.can_learn_from_listing());
    w.opened(OLD.encode_utf16().collect(), now(7, 5, 800, 900));
    assert_eq!(w.opened_count, 1);
    hear(&mut w, vec![(9, came(NEW, 7))]);
    assert!(!w.is_ready());
    hear(&mut w, vec![(8, left(OLD, 7))]);
    assert_eq!(read(&mut w), ["4:sub\\old.txt", "5:sub\\new.txt"]);
}

/// Window/watch_stale、watch_write_tree、watch_delete_tree。按名查不能抢走新建、替换或写入通知。
#[test]
fn lookup_does_not_replace_pending_news() {
    let mut w = watching(ALL);
    let name: Vec<_> = OLD.encode_utf16().collect();
    let old = now(7, 5, 800, 900);
    for bad in
        [Now { links: 2, ..old }, Now { changed: START, ..old }, Now { changed: 0, ..old }, Now { id: 21, ..old }]
    {
        w.saw_lookup(name.clone(), bad);
    }
    assert!(w.known.is_empty());
    w.saw_lookup(name.clone(), old);
    assert!(!w.needs_lookup(7, 900));
    w.saw_lookup(name.clone(), Now { id: 8, ..old });
    assert!(w.needs_lookup(8, 900));
    w.saw_lookup(NEW.encode_utf16().collect(), old);
    assert_eq!(w.known.len(), 1);
    hear(&mut w, vec![(8, wrote_to(OLD, 7))]);
    assert_eq!(read(&mut w), ["3:sub\\old.txt"]);
    hear(&mut w, vec![(9, Happened { file: Some(7), removed: true, ..event(OLD, None) })]);
    assert_eq!(read(&mut w), ["2:sub\\old.txt"]);
    w.saw_lookup(name.clone(), Now { id: 8, ..old });
    assert!(w.known.is_empty());
    let mut made = watching(FILE_NAME);
    made.made(name.clone());
    made.saw_lookup(name, old);
    assert!(made.known.is_empty());
    w.settle();
    assert!(w.looked_up.is_empty());
    assert!(!w.needs_lookup(8, 900));
}

/// Window/watch_rename、watch_room_1。查属性记满一批后，留位置给列目录、带 DELETE 打开。
#[test]
fn lookup_leaves_room_for_listing_and_opens() {
    let mut w = watching(FILE_NAME);
    w.numbered_from(5000);
    for i in 0..=MOST_RECHECKED {
        w.saw_lookup(format!("sub\\item{i}").encode_utf16().collect(), now(30 + i as u64, 5, 800, 900));
    }
    assert_eq!(w.known.len(), MOST_RECHECKED);
    assert!(!w.needs_lookup(7, 900));
    let doc: Vec<_> = "sub\\doc".encode_utf16().collect();
    w.saw_listed_file(&doc, now(8, 5, 800, 900));
    w.opened(OLD.encode_utf16().collect(), now(7, 5, 800, 900));
    assert_eq!((w.opened_count, w.scanned_count), (1, 1));
    hear(&mut w, vec![(9, came(NEW, 7))]);
    assert!(!w.is_ready());
    hear(&mut w, vec![(8, left(OLD, 7))]);
    assert_eq!(read(&mut w), ["4:sub\\old.txt", "5:sub\\new.txt"]);
    let mut full = watching(FILE_NAME);
    full.has((0..MOST_HALVES - 2 * MOST_RECHECKED).map(|i| file(&i.to_string(), i as u64)));
    for mut w in [full, watching(SIZE), Watcher::new(FILE_NAME, true, START, 4096)] {
        w.saw_lookup(doc.clone(), now(8, 5, 800, 900));
        assert!(w.looked_up.is_empty());
    }
}
