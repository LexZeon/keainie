// SPDX-License-Identifier: LGPL-2.1-or-later
//! 测试用的「Windows」：没有文件、没有程序的内存，只有句柄、名字、描述符这些不碰 Mac 的。进程是哪种由用的人给

use crate::{Host, Status};
use std::marker::PhantomData;

pub(crate) struct Bare<P>(PhantomData<P>);
impl<P: crate::process::Process + Send + Sync + 'static> Host for Bare<P> {
    type File = NoFile;
    type Process = P;
    type Pages = NoPages;
}
pub(crate) enum NoFile {}
impl crate::file::Storage for NoFile {
    fn write_here(&self, _: u64, _: u32) -> Result<(), Status> {
        match *self {}
    }
    fn write_at(&self, _: u64, _: u32, _: u64) -> Result<(), Status> {
        match *self {}
    }
    fn append(&self, _: u64, _: u32) -> Result<(), Status> {
        match *self {}
    }
    fn set_position(&self, _: u64) {
        match *self {}
    }
    fn position(&self) -> u64 {
        match *self {}
    }
    fn read_here(&self, _: u64, _: u32) -> Result<u32, Status> {
        match *self {}
    }
    fn read_at(&self, _: u64, _: u32, _: u64) -> Result<u32, Status> {
        match *self {}
    }
}
pub(crate) enum NoProcess {}
impl crate::process::Process for NoProcess {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}
pub(crate) struct Block;
impl crate::section::Source for Block {
    type File = NoFile;
    type Identity = ();
    fn memory(_: u64) -> Option<Block> {
        Some(Block)
    }
    fn file(file: &NoFile) -> Result<Block, Status> {
        match *file {}
    }
    fn size(&self) -> Result<u64, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    fn grow(&self, _: u64) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    fn identity(&self) -> Result<(), Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    fn read(&self, _: u64, _: &mut [u8]) -> Result<usize, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    fn edit<R>(&self, _: u64, _: impl FnOnce(&mut [u8]) -> R) -> Result<R, Status> {
        Err(Status::NOT_IMPLEMENTED)
    }
    fn shared(_: u64, _: u64, _: bool) -> Option<Block> {
        Some(Block)
    }
}
pub(crate) enum NoPages {}
impl crate::space::Pages for NoPages {
    type Source = Block;
    fn page_size(&self) -> u64 {
        match *self {}
    }
    fn own(&self) -> std::ops::Range<u64> {
        match *self {}
    }
    fn reserve(&self, _: Option<u64>, _: u64) -> Option<u64> {
        match *self {}
    }
    fn taken(&self, _: &std::ops::Range<u64>) -> Option<std::ops::Range<u64>> {
        match *self {}
    }
    fn release(&self, _: u64, _: u64) {
        match *self {}
    }
    fn clear(&self, _: u64, _: u64) {
        match *self {}
    }
    fn allow(&self, _: u64, _: u64, _: crate::space::Access) -> bool {
        match *self {}
    }
    fn zero(&self, _: u64, _: u64) {
        match *self {}
    }
    fn map(&self, _: Option<u64>, _: u64, _: &Block, _: u64) -> Option<u64> {
        match *self {}
    }
    fn map_over(&self, _: u64, _: u64, _: &Block, _: u64) -> Option<u64> {
        match *self {}
    }
    fn unshare(&self, _: u64, _: u64, _: crate::space::Access) -> bool {
        match *self {}
    }
    fn flush(&self, _: u64, _: u64, _: &Block) {
        match *self {}
    }
    fn touch(&self, _: u64) {
        match *self {}
    }
}
