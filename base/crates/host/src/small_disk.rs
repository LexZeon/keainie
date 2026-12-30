// SPDX-License-Identifier: LGPL-2.1-or-later
//! 测试用的小盘：临时文件夹里建一个小 APFS 映像挂上，写满、腾空都只碰它，用完卸掉删掉（hdiutil(1)）。
//! 建映像要几秒，用到它的题都标 ignore，手动跑。
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) struct SmallDisk {
    folder: PathBuf,
}

impl SmallDisk {
    pub(crate) fn new(name: &str) -> SmallDisk {
        let name = format!("keainie-small-{name}-{}-{}", std::process::id(), crate::test_number());
        let disk = SmallDisk { folder: crate::temp_dir().join(name) };
        std::fs::create_dir_all(disk.root()).unwrap();
        let (image, root) = (disk.folder.join("image.dmg"), disk.root());
        run(&["create", "-quiet", "-size", "24m", "-fs", "APFS", "-volname", "KN", image.to_str().unwrap()]);
        run(&["attach", "-quiet", "-nobrowse", "-mountpoint", root.to_str().unwrap(), image.to_str().unwrap()]);
        disk
    }

    pub(crate) fn root(&self) -> PathBuf {
        self.folder.join("mnt")
    }

    /// 写到一个字节也要不到
    pub(crate) fn fill(&self) {
        let mut file = File::options().append(true).create(true).open(self.filler()).unwrap();
        for size in [1 << 20, 1 << 16, 4096, 1] {
            let block = vec![0x5a; size];
            // sync 以后才算真占上：APFS 先答应、落盘时才分地方
            while file.write_all(&block).and_then(|()| file.sync_all()).is_ok() {}
        }
        let more = std::fs::write(self.root().join("more"), [0; 4096]);
        assert_eq!(more.map_err(|e| e.kind()), Err(io::ErrorKind::StorageFull), "还没写满");
        let _ = std::fs::remove_file(self.root().join("more"));
    }

    pub(crate) fn empty(&self) {
        // 满了的盘上截短、改名都答没有地方，删得掉
        std::fs::remove_file(self.filler()).unwrap();
        File::open(self.root()).and_then(|root| root.sync_all()).unwrap();
    }

    fn filler(&self) -> PathBuf {
        self.root().join("filler")
    }
}

fn run(arguments: &[&str]) {
    let done = Command::new("/usr/bin/hdiutil").args(arguments).status().unwrap();
    assert!(done.success(), "hdiutil {arguments:?}");
}

impl Drop for SmallDisk {
    fn drop(&mut self) {
        let root: &Path = &self.root();
        let done = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(root).status();
        // 没卸掉就别删：文件夹里还是那个盘
        if done.is_ok_and(|done| done.success()) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}
