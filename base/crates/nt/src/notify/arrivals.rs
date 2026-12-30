// SPDX-License-Identifier: LGPL-2.1-or-later
//! Server 2025 Window/watch_rename、watch_move_tree、watch_case_names。两头同批时
//! renames_in 认得倒序。新名先单独来时，不能让起始记号先把它改成「写了」或「来了」。
use super::*;

#[derive(Debug)]
pub(super) struct Arrival {
    old: Vec<u16>,
    new: Happened,
    number: u64,
    before_mark: bool,
    waited: bool,
}

impl Watcher {
    /// 没等到旧名，照当初单独听见新名时的规矩报。不能把新名当成走了的那一头。
    fn alone(&mut self, arrivals: Vec<Arrival>) {
        let batch: Vec<_> = arrivals
            .into_iter()
            .filter_map(|a| if a.before_mark { self.after_all(&a.new) } else { Some(a.new) })
            .collect();
        if !batch.is_empty() {
            self.saw(&batch);
        }
    }

    pub(super) fn tidy_arrivals(&mut self) {
        let late = self.arrivals.extract_if(.., |a| std::mem::replace(&mut a.waited, true)).collect::<Vec<_>>();
        self.alone(late);
    }

    /// Window/watch_stale、watch_between。只在递归监看的起始期找落单的新名。
    /// 同号只有一项旧记录、两次都只有一个名字、时间没倒退才等。没见过原件就不拖延普通的搬入。
    pub fn across_batches(&mut self, mut held: Vec<(u64, Happened)>, cut: u64) -> Vec<Happened> {
        // 文件号表和名字表也要有界。超出一次改名配对的容量就放行，不再多攒一批。
        if held.len() > MOST_HALVES {
            let waiting = std::mem::take(&mut self.arrivals);
            self.alone(waiting);
            return self.after_mark(held, cut);
        }
        let eligible = |one: &Happened| {
            one.renamed
                && !one.removed
                && !one.folder
                && !one.passing()
                && one.now.is_some_and(|now| {
                    now.links == 1
                        && now.id != 0
                        && one.file == Some(now.id)
                        && self.first.is_some_and(|first| now.id <= first)
                        && now.changed >= self.since
                })
        };
        let seek = self.subtree
            && self.names(false)
            && !self.settled
            && !self.lost
            && !self.known.is_empty()
            && self.known.len() <= MOST_HALVES
            && held.iter().any(|(_, one)| eligible(one));
        if !seek && self.arrivals.is_empty() {
            return self.after_mark(held, cut);
        }

        // 名字或号在这一批里反复出现，或上层目录也在搬，先照原规则处理，别串到另一次改名上。
        let events = self.halves.iter().chain(held.iter().map(|(_, one)| one));
        let mut files = HashMap::with_capacity(held.len());
        let mut moving_tree = false;
        for one in events.clone() {
            if let Some(file) = one.file {
                files.entry(file).and_modify(|only| *only = None).or_insert(Some(one));
            }
            moving_tree |= one.folder && (one.renamed || one.removed);
        }
        let seek = seek && !moving_tree && files.values().flatten().any(|one| eligible(one));
        if !seek && self.arrivals.is_empty() {
            return self.after_mark(held, cut);
        }
        let mut names = HashMap::with_capacity(held.len());
        for one in events {
            names.entry(&one.name[..]).and_modify(|only| *only = false).or_insert(true);
        }
        let mut ready = Vec::new();
        let mut single = Vec::new();
        // 先按新名到达的顺序配旧名。没碰到两头的另一个文件可以先交，不延长等待。
        let pending = std::mem::take(&mut self.arrivals);
        for arrival in pending {
            let old = &arrival.old;
            let new = &arrival.new;
            let next = new.file.and_then(|file| files.get(&file));
            let prior = self.known.get(old).filter(|was| Some(was.id) == new.file).and_then(|was| was.looked);
            let same = prior.is_some()
                && !moving_tree
                && !names.contains_key(&new.name[..])
                && !self.made.contains_key(&new.name);
            if same && next.is_none() && !names.contains_key(&old[..]) {
                self.arrivals.push(arrival);
            } else if same
                && names.get(&old[..]) == Some(&true)
                && matches!(next, Some(Some(one)) if one.name == *old && one.leaves() && !one.folder && one.now.is_none())
            {
                // Window/watch_copy_tree。两条编号都比记号大时不经过 marked_moves，
                // 也要剔除旧的写入标志，保留这次真正改过的内容。
                let mut new = arrival.new;
                if let Some((a, b)) = prior.zip(new.now) {
                    new.written &= (a.size, a.written) != (b.size, b.written);
                    new.created = false;
                }
                ready.push((arrival.number, new));
            } else {
                single.push(arrival);
            }
        }

        // 一批最多扫一次已有的名单。不走磁盘，不给大目录另建常驻的反向表。
        let mut originals = HashMap::new();
        if seek && single.is_empty() {
            for (old, was) in &self.known {
                // 同号第二次出现，第一项也不能用。
                let Some(only) = files.get_mut(&was.id) else { continue };
                let Some(new) = only.take() else {
                    originals.remove(&was.id);
                    continue;
                };
                if !eligible(new) {
                    continue;
                }
                if !was.folder
                    && !folder_of(old).is_empty()
                    && !names.contains_key(&old[..])
                    && !self.doubts.contains_key(old)
                    && names.get(&new.name[..]) == Some(&true)
                    && !self.made.contains_key(&new.name)
                    && !self.doubts.contains_key(&new.name)
                    && was.looked.zip(new.now).is_some_and(|(a, b)| a.links == 1 && a.changed <= b.changed)
                {
                    originals.insert(was.id, old);
                }
            }
        }
        if !originals.is_empty() {
            held.retain_mut(|(number, one)| {
                if self.arrivals.len() >= MOST_RECHECKED {
                    return true;
                }
                if let Some(old) = one.file.and_then(|id| originals.get(&id)) {
                    self.arrivals.push(Arrival {
                        old: (*old).clone(),
                        new: std::mem::take(one),
                        number: *number,
                        before_mark: *number <= cut,
                        waited: false,
                    });
                    false
                } else {
                    true
                }
            });
        }
        self.alone(single);
        if ready.is_empty() {
            return self.after_mark(held, cut);
        }
        ready.append(&mut held);
        self.after_mark(ready, cut)
    }
}
