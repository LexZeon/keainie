// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0244、0245：用同一张表的两份打开，查资源耗尽时另一边看到什么。
use super::tests::{table, ONE_AT_A_TIME};
use super::*;
use base_nt::share::Opening;

impl Shared {
    /// 每个起点只挑一个文件号，走真正的登记，不用开一万多个文件。
    pub(crate) fn fill_records(&self) -> Vec<(u64, u64)> {
        let mut ids = Vec::new();
        for n in 0..200_000 {
            let id = (u64::MAX, n);
            if self.kind(entry_of(id)).load(Ordering::Acquire) == 0 {
                assert!(self.record_add(id, Kind::Section));
                ids.push(id);
            }
            if ids.len() == ENTRIES {
                break;
            }
        }
        assert_eq!(ids.len(), ENTRIES);
        ids
    }
}

/// ADR 0244：进程没了，槽的 OFD 锁也没了。别人同样持有的那一项还得认。
#[test]
fn reclaim_without_waiting_for_slot_reuse() -> io::Result<()> {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    let (path, a) = table("reclaim-records");
    let b = Shared::open(&path)?;
    let c = Shared::open(&path)?;
    assert_eq!((a.slot(), b.slot(), c.slot()), (Some(0), Some(1), Some(2)));
    let ids = a.fill_records();
    assert!(b.record_add(ids[0], Kind::Section));
    let extra = (7, 32);
    assert!(!c.record_add(extra, Kind::Section));
    drop(a);
    assert!(c.record_add(extra, Kind::Section));
    assert!(c.others_have(ids[0], Kind::Section));
    assert!(b.others_have(extra, Kind::Section));
    assert!(ids[1..].iter().all(|&id| c.find(id, Kind::Section).0.is_none()));
    std::fs::remove_dir_all(b.folder.clone())
}

/// 真机 share_read_then_overwrite：读者不许写就不能盖。少一个位置，不能只登记在读、漏掉不许写。
#[test]
fn no_partial_reader() -> io::Result<()> {
    let (path, a) = table("partial-reader");
    let b = Shared::open(&path)?;
    let id = (5, 23);
    let reader = Opening::new(1, 1).unwrap();
    let writer = Opening::new(2, 7).unwrap();
    assert_eq!(b.slot(), Some(0));
    let ids = a.fill_records();
    for &free in &ids[..2] {
        a.record_remove(free, Kind::Section);
    }
    let accepted = b.share_take(id, reader, reader.flags());
    let visible = [Kind::UsesRead, Kind::DeniesWrite, Kind::DeniesDelete].map(|k| a.others_have(id, k));
    assert_eq!((accepted, visible), (Err(Status::INSUFFICIENT_RESOURCES), [false; 3]));
    a.record_remove(ids[2], Kind::Section);
    b.share_take(id, reader, reader.flags()).unwrap();
    assert_eq!(a.share_take(id, writer, writer.flags()), Err(Status::SHARING_VIOLATION));
    b.share_drop(id, reader.flags());
    a.share_take(id, writer, writer.flags()).unwrap();
    std::fs::remove_dir_all(a.folder.clone())
}

/// ADR 0245：本来就在读，新添写、删的打开失败，不能丢掉原先的读，也不能撤掉另一边的写。
#[test]
fn rollback_keeps_existing_bits() -> io::Result<()> {
    let (path, a) = table("existing-records");
    let b = Shared::open(&path)?;
    let id = (1, 273);
    let read = Opening::new(1, 7).unwrap();
    let write = Opening::new(2, 7).unwrap();
    let both = Opening::new(0x10003, 7).unwrap();
    let more = base_nt::share::Flags(both.flags().0 & !read.flags().0);
    assert_eq!(b.slot(), Some(0));
    let ids = a.fill_records();
    a.record_remove(ids[0], Kind::Section);
    a.record_remove(ids[1], Kind::Section);
    b.share_take(id, read, read.flags()).unwrap();
    a.share_take(id, write, write.flags()).unwrap();
    assert_eq!(b.share_take(id, both, more), Err(Status::INSUFFICIENT_RESOURCES));
    assert!(a.others_have(id, Kind::UsesRead));
    assert!(!a.others_have(id, Kind::UsesWrite));
    assert!(b.others_have(id, Kind::UsesWrite));
    a.record_remove(ids[2], Kind::Section);
    b.share_take(id, both, more).unwrap();
    assert!(a.others_have(id, Kind::UsesDelete));
    b.share_drop(id, more);
    assert!(a.others_have(id, Kind::UsesRead));
    assert!(b.others_have(id, Kind::UsesWrite));
    std::fs::remove_dir_all(a.folder.clone())
}
