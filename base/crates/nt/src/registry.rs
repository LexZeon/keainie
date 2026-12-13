// SPDX-License-Identifier: LGPL-2.1-or-later
//! 注册表（ADR 0198）：键和值。第一步只放在内存里，进程结束就没了；存盘、读 Wine 前缀里的 `.reg` 以后再做。
//! 一开始有 `\Registry\Machine\Software`、`\Registry\Machine\System`、`\Registry\User\<这个用户的 SID>\Software`：
//! Wine 的 kernelbase 打开 `HKEY_CURRENT_USER` 是用 `RtlOpenCurrentUser` 新建（已有就打开）`\Registry\User\<SID>`，
//! 再相对它打开 `Software`。
//!
//! 依据：文档「ZwOpenKeyEx」「ZwCreateKey」「ZwSetValueKey」「ZwQueryValueKey」「ZwDeleteKey」
//! 「KEY_VALUE_PARTIAL_INFORMATION」「KEY_VALUE_BASIC_INFORMATION」「KEY_VALUE_FULL_INFORMATION」
//! 「Registry Key Security and Access Rights」，和 tools/nt-answers/probe.c 的 `q_registry`（题名 NtOpenKey/、NtCreateKey/、
//! NtSetValueKey/、NtQueryValueKey/）、`q_open_key_ex`（NtOpenKeyEx/）两组题，题目名写在规则旁边。

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::handles::{Handle, Handles, Opened};
use crate::names::key as fold;
use crate::{Host, Object, Status};

/// 文档「Registry Key Security and Access Rights」
pub const KEY_QUERY_VALUE: u32 = 0x1;
pub const KEY_SET_VALUE: u32 = 0x2;
const KEY_CREATE_SUB_KEY: u32 = 0x4;
const KEY_ENUMERATE_SUB_KEYS: u32 = 0x8;
const KEY_NOTIFY: u32 = 0x10;
pub const DELETE: u32 = 0x1_0000;
const READ_CONTROL: u32 = 0x2_0000;
pub const KEY_READ: u32 = READ_CONTROL | KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS | KEY_NOTIFY;
const KEY_WRITE: u32 = READ_CONTROL | KEY_SET_VALUE | KEY_CREATE_SUB_KEY;
pub const KEY_ALL_ACCESS: u32 = 0xF_003F;
const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
/// 要 64 位、32 位哪一边的两位（文档「Accessing an Alternate Registry View」）：只管 Wow6432Node 怎么走，不是句柄的权限
const KEY_WOW64_VIEWS: u32 = 0x300;

/// 文档「ZwCreateKey」的 CreateOptions、「ZwOpenKeyEx」的 OpenOptions
pub const REG_OPTION_VOLATILE: u32 = 1;
pub const REG_OPTION_CREATE_LINK: u32 = 2;
pub const REG_OPTION_BACKUP_RESTORE: u32 = 4;
pub const REG_OPTION_OPEN_LINK: u32 = 8;
/// OBJECT_ATTRIBUTES 的标志：打开链接本身，不跟过去
pub const OBJ_OPENLINK: u32 = 0x100;
/// 文档「ZwCreateKey」的 Disposition
pub const REG_CREATED_NEW_KEY: u32 = 1;
pub const REG_OPENED_EXISTING_KEY: u32 = 2;

/// 文档「KEY_VALUE_INFORMATION_CLASS」
pub const KEY_VALUE_BASIC_INFORMATION: u32 = 0;
pub const KEY_VALUE_FULL_INFORMATION: u32 = 1;
pub const KEY_VALUE_PARTIAL_INFORMATION: u32 = 2;

const BACKSLASH: u16 = b'\\' as u16;

/// 程序要的权限换成键的权限：通用的照文档换，MAXIMUM_ALLOWED 给全部（还没有访问控制，和令牌一样，ADR 0195），
/// 要哪一边视图的两位去掉。
pub fn specific_access(access: u32) -> u32 {
    let mut specific = access & 0x00ff_ffff & !KEY_WOW64_VIEWS;
    for (generic, rights) in [
        (0x8000_0000, KEY_READ),
        (0x4000_0000, KEY_WRITE),
        (0x2000_0000, KEY_READ),
        (0x1000_0000, KEY_ALL_ACCESS),
        (MAXIMUM_ALLOWED, KEY_ALL_ACCESS),
    ] {
        if access & generic != 0 {
            specific |= rights;
        }
    }
    specific
}

/// 一把键。名字建好就不变，放在锁外面：找子键时只锁父键，不会两把锁一起拿。
#[derive(Debug)]
pub struct Key {
    name: Vec<u16>,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    parent: Weak<Key>,
    children: Vec<Arc<Key>>,
    values: Vec<Value>,
    /// 还没存盘，现在都一样；记着，存盘时只存不是易失的（文档「ZwCreateKey」的 REG_OPTION_VOLATILE）
    #[allow(dead_code)]
    volatile: bool,
    link: bool,
    deleted: bool,
}

#[derive(Debug)]
struct Value {
    name: Vec<u16>,
    kind: u32,
    data: Vec<u8>,
}

/// 读一个值的答案：整个摆好的字节，和最少要多长（放不下这么多是 C0000023，放得下这些但放不下全部是 80000005）。
#[derive(Debug, PartialEq, Eq)]
pub struct ValueAnswer {
    pub bytes: Vec<u8>,
    pub fixed: usize,
}

// 持锁时只查表、改表（和 names.rs 一样），上一个持锁的线程崩了，表也是完整的
fn lock(key: &Key) -> MutexGuard<'_, State> {
    key.state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn same_name(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && fold(a) == fold(b)
}

impl Key {
    fn new(name: &[u16], parent: Weak<Key>, volatile: bool, link: bool) -> Arc<Key> {
        let state = State { parent, children: Vec::new(), values: Vec::new(), volatile, link, deleted: false };
        Arc::new(Key { name: name.to_vec(), state: Mutex::new(state) })
    }

    /// 叫这个名字的子键（不分大小写，NtOpenKey/other_case）。这把键删了：C000017C（没问过，照写值的）。
    fn child(&self, name: &[u16]) -> Result<Option<Arc<Key>>, Status> {
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        Ok(me.children.iter().find(|c| same_name(&c.name, name)).cloned())
    }

    /// 是链接、又没说打开链接本身：要跟过去。指向别处的链接还没做（链接的目标是一个值，以后再做），跟不过去，答找不到：
    /// 没写目标的链接照样打开是 C0000034（NtOpenKeyEx/link_without_target），只给选项 REG_OPTION_OPEN_LINK、不给
    /// OBJ_OPENLINK 也是（/link_itself）；给了 OBJ_OPENLINK 就打开链接本身，选项给不给都行（/link_itself_with_attribute、
    /// /link_attribute_only）。
    fn check_link(&self, attributes: u32) -> Result<(), Status> {
        if lock(self).link && attributes & OBJ_OPENLINK == 0 {
            return Err(Status::OBJECT_NAME_NOT_FOUND);
        }
        Ok(())
    }

    /// `NtSetValueKey`：有这个名字的值（不分大小写）就换掉，没有就加上。键删了：C000017C（NtSetValueKey/deleted_key）。
    /// 数据可以是空的（NtSetValueKey/empty）。
    pub fn set_value(&self, name: &[u16], kind: u32, data: &[u8]) -> Result<(), Status> {
        let mut me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let value = Value { name: name.to_vec(), kind, data: data.to_vec() };
        match me.values.iter_mut().find(|v| same_name(&v.name, name)) {
            Some(old) => *old = value,
            None => me.values.push(value),
        }
        Ok(())
    }

    /// `NtQueryValueKey`：先看查什么（不认识的 C000000D，NtQueryValueKey/bad_class），再找值（没有 C0000034，/missing）。
    /// 三种摆法（文档的三个结构，开头都是序号 0 和类型）：
    /// - 0：名字多长、名字（/basic）；
    /// - 1：数据在哪、数据多长、名字多长、名字，数据放在后面对齐到 8、空隙写 0（/full、/full_name_of_3）；
    /// - 2：数据多长、数据（/partial、/empty）。
    pub fn query_value(&self, name: &[u16], class: u32) -> Result<ValueAnswer, Status> {
        if class > KEY_VALUE_PARTIAL_INFORMATION {
            return Err(Status::INVALID_PARAMETER);
        }
        let me = lock(self);
        if me.deleted {
            return Err(Status::KEY_DELETED);
        }
        let value = me.values.iter().find(|v| same_name(&v.name, name)).ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        let name: Vec<u8> = value.name.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let mut bytes = Vec::new();
        let mut put = |n: usize| bytes.extend_from_slice(&(n as u32).to_le_bytes());
        put(0);
        put(value.kind as usize);
        let fixed = match class {
            KEY_VALUE_BASIC_INFORMATION => {
                put(name.len());
                bytes.extend_from_slice(&name);
                12
            }
            KEY_VALUE_FULL_INFORMATION => {
                let offset = (20 + name.len()).next_multiple_of(8);
                put(offset);
                put(value.data.len());
                put(name.len());
                bytes.extend_from_slice(&name);
                bytes.resize(offset, 0);
                bytes.extend_from_slice(&value.data);
                20
            }
            _ => {
                put(value.data.len());
                bytes.extend_from_slice(&value.data);
                12
            }
        };
        Ok(ValueAnswer { bytes, fixed })
    }

    /// `NtDeleteKey`：删了以后句柄还在，但写值、读值、在它下面找都是 C000017C（NtSetValueKey/deleted_key）。
    /// 删过的再删、有子键的不能删（C0000121）：没问过，照文档「RegDeleteKey」说的有子键删不了。
    pub fn delete(self: &Arc<Self>) -> Result<(), Status> {
        let parent = {
            let mut me = lock(self);
            if me.deleted {
                return Err(Status::KEY_DELETED);
            }
            if !me.children.is_empty() {
                return Err(Status::CANNOT_DELETE);
            }
            me.deleted = true;
            me.parent.upgrade()
        };
        if let Some(parent) = parent {
            lock(&parent).children.retain(|c| !Arc::ptr_eq(c, self));
        }
        Ok(())
    }
}

/// 整个注册表：根是 `\Registry`。
#[derive(Debug)]
pub struct Registry {
    root: Arc<Key>,
}

impl Registry {
    /// 一开始的几把键。`user` 是这个用户的 SID 写成的字（`S-1-5-21-…`）。
    pub fn new(user: &str) -> Registry {
        let registry = Registry { root: Key::new(&wide("REGISTRY"), Weak::new(), false, false) };
        for path in [
            "\\Registry\\Machine\\Software",
            "\\Registry\\Machine\\System",
            &format!("\\Registry\\User\\{user}\\Software"),
        ] {
            let mut key = Arc::clone(&registry.root);
            for part in path.split('\\').skip(2) {
                key = registry.create(Some(&key), &wide(part), 0, 0).expect("一开始的键").0;
            }
        }
        registry
    }

    /// 名字拆成一段段，从哪把键找起：
    /// - 给了根键：名字不能以 `\` 开头，C000003B（NtOpenKey/leading_slash_with_root）；空的名字就是根键本身
    ///   （NtOpenKeyEx/empty_name_with_root）；
    /// - 没给：名字要从根写起，不然 C000003B（NtOpenKey/relative_without_root、NtOpenKeyEx/relative_without_root），
    ///   第一段是 `Registry`（NtOpenKeyEx/machine）。`\Registry` 下面没有的 C0000034（/registry_missing）；
    ///   不在 `\Registry` 下面的是别的对象，没问过，也答 C0000034。
    ///
    /// 结尾多一个 `\` 没关系（NtOpenKeyEx/trailing_slash）；中间有空的一段（`a\\b`）没问过，答 C0000033。
    fn parse<'a>(&self, start: Option<&Arc<Key>>, name: &'a [u16]) -> Result<(Arc<Key>, Vec<&'a [u16]>), Status> {
        let (key, rest) = match start {
            Some(_) if name.first() == Some(&BACKSLASH) => return Err(Status::OBJECT_PATH_SYNTAX_BAD),
            Some(key) => (Arc::clone(key), name),
            None => {
                let Some(rest) = name.strip_prefix(&[BACKSLASH]) else { return Err(Status::OBJECT_PATH_SYNTAX_BAD) };
                let (first, rest) = match rest.iter().position(|&unit| unit == BACKSLASH) {
                    Some(at) => (&rest[..at], &rest[at + 1..]),
                    None => (rest, &[][..]),
                };
                if !same_name(first, &self.root.name) {
                    return Err(Status::OBJECT_NAME_NOT_FOUND);
                }
                (Arc::clone(&self.root), rest)
            }
        };
        let mut parts: Vec<&[u16]> =
            if rest.is_empty() { Vec::new() } else { rest.split(|&unit| unit == BACKSLASH).collect() };
        if parts.last().is_some_and(|part| part.is_empty()) {
            parts.pop();
        }
        if parts.iter().any(|part| part.is_empty()) {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        Ok((key, parts))
    }

    /// `NtOpenKey`、`NtOpenKeyEx` 打开一把键。一段段往下找，哪一段没有都是 C0000034（NtOpenKey/missing、
    /// NtOpenKeyEx/missing_parent）。
    pub fn open(&self, start: Option<&Arc<Key>>, name: &[u16], attributes: u32) -> Result<Arc<Key>, Status> {
        let (mut key, parts) = self.parse(start, name)?;
        for part in parts {
            key = key.child(part)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        }
        key.check_link(attributes)?;
        Ok(key)
    }

    /// `NtCreateKey`：最后一段没有就建，有就打开（NtCreateKey/new 答 1、/existing 答 2）；前面哪一段没有都是 C0000034，
    /// 不会一路建下去（/missing_parent）。选项里的易失、链接两位记在新键上（/make_link）。
    /// 易失的键下面建不易失的（C0000181）还没做：没问过。
    pub fn create(
        &self,
        start: Option<&Arc<Key>>,
        name: &[u16],
        attributes: u32,
        options: u32,
    ) -> Result<(Arc<Key>, u32), Status> {
        let (mut key, mut parts) = self.parse(start, name)?;
        let Some(last) = parts.pop() else {
            key.check_link(attributes)?;
            return Ok((key, REG_OPENED_EXISTING_KEY));
        };
        for part in parts {
            key = key.child(part)?.ok_or(Status::OBJECT_NAME_NOT_FOUND)?;
        }
        let (found, disposition) = {
            let mut parent = lock(&key);
            if parent.deleted {
                return Err(Status::KEY_DELETED);
            }
            match parent.children.iter().find(|c| same_name(&c.name, last)) {
                Some(found) => (Arc::clone(found), REG_OPENED_EXISTING_KEY),
                None => {
                    let volatile = options & REG_OPTION_VOLATILE != 0;
                    let link = options & REG_OPTION_CREATE_LINK != 0;
                    let child = Key::new(last, Arc::downgrade(&key), volatile, link);
                    parent.children.push(Arc::clone(&child));
                    return Ok((child, REG_CREATED_NEW_KEY));
                }
            }
        };
        found.check_link(attributes)?;
        Ok((found, disposition))
    }
}

/// `NtOpenKeyEx` 的选项只认打开链接本身、备份恢复两位，别的 C00000F2：易失（NtOpenKeyEx/volatile_option）、
/// 不认识的位（/bad_options）；打开链接本身给在不是链接的键上照样打开（/open_link_on_plain_key）。
pub fn check_open_options(options: u32) -> Result<(), Status> {
    if options & !(REG_OPTION_OPEN_LINK | REG_OPTION_BACKUP_RESTORE) != 0 {
        return Err(Status::INVALID_PARAMETER_4);
    }
    Ok(())
}

/// 句柄指着的键，要有 `need` 这些权限（不够 C0000022，文档「Registry Key Security and Access Rights」，没问过）；
/// 不是键 C0000024。
pub fn key_of<H: Host>(handles: &Handles<Object<H>>, handle: Handle, need: u32) -> Result<Arc<Key>, Status> {
    match handles.get(handle)? {
        Opened { object: Object::Key(_), access } if access & need != need => Err(Status::ACCESS_DENIED),
        Opened { object: Object::Key(key), .. } => Ok(key),
        _ => Err(Status::OBJECT_TYPE_MISMATCH),
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "S-1-5-21-0-0-0-1000";

    fn open(r: &Registry, start: Option<&Arc<Key>>, name: &str) -> Result<Arc<Key>, Status> {
        r.open(start, &wide(name), 0)
    }

    /// probe.c 的 `q_registry` 一步步照做，答案是 tools/nt-answers/windows/*.tsv 里的
    #[test]
    fn keys_and_values_answer_like_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\Registry\\User\\{USER}\\Software")).unwrap();
        let at = Some(&software);
        assert_eq!(open(&r, at, "KeainieAnswers").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // NtOpenKey/missing
        let (k, disposition) = r.create(at, &wide("KeainieAnswers"), 0, REG_OPTION_VOLATILE).unwrap();
        assert_eq!(disposition, REG_CREATED_NEW_KEY); // NtCreateKey/new
        let (again, disposition) = r.create(at, &wide("KeainieAnswers"), 0, REG_OPTION_VOLATILE).unwrap();
        assert_eq!(disposition, REG_OPENED_EXISTING_KEY); // NtCreateKey/existing
        assert!(Arc::ptr_eq(&k, &again));
        assert!(Arc::ptr_eq(&open(&r, at, "keainieANSWERS").unwrap(), &k)); // NtOpenKey/other_case
        let missing_parent = r.create(at, &wide("KeainieAnswers\\x\\y"), 0, REG_OPTION_VOLATILE);
        assert_eq!(missing_parent.unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // NtCreateKey/missing_parent
        assert_eq!(open(&r, at, "\\KeainieAnswers").unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD); // /leading_slash_with_root
        assert_eq!(open(&r, None, "KeainieAnswers").unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD); // /relative_without_root

        let v = wide("v");
        assert_eq!(k.query_value(&v, 2).unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // NtQueryValueKey/missing
        k.set_value(&v, 4, &0x1234_5678u32.to_le_bytes()).unwrap(); // NtSetValueKey/dword
        let partial = k.query_value(&v, 2).unwrap(); // /partial：need=10 type=4 len=4 data=12345678
        assert_eq!(partial.bytes, [0, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]);
        assert_eq!(partial.fixed, 12); // /header_only 给 12 个字节是 80000005，/too_small 给 4 个是 C0000023
        assert_eq!(k.query_value(&v, 99).unwrap_err(), Status::INVALID_PARAMETER); // /bad_class
        k.set_value(&v, 1, &[]).unwrap(); // NtSetValueKey/empty
        assert_eq!(k.query_value(&v, 2).unwrap().bytes, [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]); // /empty：need=c type=1 len=0
        k.delete().unwrap();
        assert_eq!(k.set_value(&v, 4, &[0; 4]).unwrap_err(), Status::KEY_DELETED); // NtSetValueKey/deleted_key
        assert_eq!(open(&r, at, "KeainieAnswers").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND);
    }

    #[test]
    fn value_layouts_follow_the_documents() {
        let r = Registry::new(USER);
        let (k, _) = r.create(None, &wide("\\Registry\\Machine\\Software\\K"), 0, REG_OPTION_VOLATILE).unwrap();
        k.set_value(&wide("v"), 4, &0x1234_5678u32.to_le_bytes()).unwrap();
        let basic = k.query_value(&wide("V"), 0).unwrap();
        assert_eq!(basic.bytes, [0, 0, 0, 0, 4, 0, 0, 0, 2, 0, 0, 0, b'v', 0]);
        let full = k.query_value(&wide("v"), 1).unwrap();
        assert_eq!(&full.bytes[..22], [0, 0, 0, 0, 4, 0, 0, 0, 24, 0, 0, 0, 4, 0, 0, 0, 2, 0, 0, 0, b'v', 0]);
        assert_eq!(&full.bytes[24..], 0x1234_5678u32.to_le_bytes());
        assert_eq!(full.fixed, 20);
        // 数据对齐到 8：名字 3 个字时在 32，对齐到 4 会在 28（NtQueryValueKey/full_name_of_3：need=24 data_offset=20）
        k.set_value(&wide("abc"), 4, &[0; 4]).unwrap();
        let three = k.query_value(&wide("abc"), 1).unwrap();
        assert_eq!((three.bytes.len(), &three.bytes[8..12]), (0x24, &32u32.to_le_bytes()[..]));
    }

    /// probe.c 的 `q_open_key_ex`
    #[test]
    fn open_key_ex_answers_like_windows() {
        let r = Registry::new(USER);
        let software = open(&r, None, &format!("\\REGISTRY\\user\\{USER}\\Software")).unwrap();
        let at = Some(&software);
        assert_eq!(open(&r, at, "KeainieAnswers").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /missing
        let (k, _) = r.create(at, &wide("KeainieAnswers"), 0, REG_OPTION_VOLATILE).unwrap();
        assert!(open(&r, at, "KeainieAnswers").is_ok()); // /ok
        assert_eq!(check_open_options(REG_OPTION_OPEN_LINK), Ok(())); // /open_link_on_plain_key
        assert!(r.open(at, &wide("KeainieAnswers"), 0).is_ok());
        assert_eq!(check_open_options(REG_OPTION_VOLATILE), Err(Status::INVALID_PARAMETER_4)); // /volatile_option
        assert_eq!(check_open_options(0x1000), Err(Status::INVALID_PARAMETER_4)); // /bad_options
        assert_eq!(open(&r, at, "KeainieAnswers\\x\\y").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /missing_parent
        assert!(Arc::ptr_eq(&open(&r, at, "KeainieAnswers\\").unwrap(), &k)); // /trailing_slash
        assert!(Arc::ptr_eq(&open(&r, Some(&k), "").unwrap(), &k)); // /empty_name_with_root
        let (link, _) = r.create(Some(&k), &wide("link"), 0, REG_OPTION_VOLATILE | REG_OPTION_CREATE_LINK).unwrap(); // /make_link
        assert_eq!(open(&r, Some(&k), "link").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /link_without_target、/link_itself
        let itself = r.open(Some(&k), &wide("link"), OBJ_OPENLINK).unwrap(); // /link_itself_with_attribute、/link_attribute_only
        assert!(Arc::ptr_eq(&itself, &link));
        assert_eq!(k.delete().unwrap_err(), Status::CANNOT_DELETE);
        link.delete().unwrap();
        k.delete().unwrap();
        assert!(open(&r, None, "\\Registry\\Machine").is_ok()); // /machine
        assert_eq!(open(&r, None, "\\Registry\\KeainieMissing").unwrap_err(), Status::OBJECT_NAME_NOT_FOUND); // /registry_missing
        assert_eq!(open(&r, None, "Registry\\Machine").unwrap_err(), Status::OBJECT_PATH_SYNTAX_BAD);
        // /relative_without_root
    }

    #[test]
    fn access_follows_the_documents() {
        assert_eq!(specific_access(KEY_READ), 0x2_0019);
        assert_eq!(specific_access(0x8000_0000), KEY_READ);
        assert_eq!(specific_access(0x4000_0000), 0x2_0006);
        assert_eq!(specific_access(MAXIMUM_ALLOWED), KEY_ALL_ACCESS);
        // 要 32 位视图的那一位不算权限
        assert_eq!(specific_access(KEY_ALL_ACCESS | 0x200), KEY_ALL_ACCESS);
    }
}
