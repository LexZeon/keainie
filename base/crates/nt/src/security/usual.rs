// SPDX-License-Identifier: LGPL-2.1-or-later
//! 没人动过的文件、登记项，描述符是什么样（tools/nt-answers/q_secobj.h 的 `NtQuerySecurityObject/file`、`/nul`、`/key`、`/machine_key`）。

use super::*;
use crate::file::{File, Kind, Storage, Stream};

/// OBJECT_INHERIT_ACE、CONTAINER_INHERIT_ACE（文档「ACE_HEADER」）：文件夹里新建的、登记项下面的照它
const FILES: u8 = 1;
const FOLDERS: u8 = 2;

fn list(entries: &[(u8, u32, &Sid)]) -> Acl {
    Acl::new(entries.iter().map(|&(flags, mask, sid)| Ace { flags, ..Ace::new(ALLOWED, mask, sid) }).collect())
}

/// 文件：照 Mac 上真能做什么说，能写的这个用户什么都行，不能写的只能读、执行。NUL 照真的（文件一样是四条）；
/// 管道、控制台是令牌默认的那三条
pub(super) fn file<S: Storage>(file: &File<S>, class: Class) -> Descriptor {
    const EVERYTHING: u32 = 0x1F_01FF;
    const READ_EXECUTE: u32 = 0x12_00A9;
    let me = crate::token::identity();
    let (world, system, admins) = (Sid::new(1, &[0]), Sid::new(5, &[18]), Sid::new(5, &[32, 544]));
    let default = Descriptor::new(Given::default(), class);
    match file.kind() {
        Kind::Stream(Stream::Null) => {
            let limited = Sid::new(5, &[12]);
            let dacl = list(&[
                (0, 0x12_01BF, &world),
                (0, EVERYTHING, &system),
                (0, EVERYTHING, &admins),
                (0, READ_EXECUTE, &limited),
            ]);
            Descriptor { owner: admins, group: system, dacl: Some(dacl), ..default }
        }
        Kind::Stream(_) => default,
        Kind::Disk { .. } | Kind::Folder => {
            let flags = if file.is_folder() { FILES | FOLDERS } else { 0 };
            let mine = if file.storage().is_writable() { EVERYTHING } else { READ_EXECUTE };
            let dacl = list(&[(flags, EVERYTHING, &system), (flags, EVERYTHING, &admins), (flags, mine, &me.user)]);
            // 没有标签，要标签时标志还是带着「继承来的」（`/file_label` 是 8800）
            Descriptor { dacl: Some(dacl), label_inherited: true, ..default }
        }
    }
}

/// 登记项：这个用户的那一半（`\REGISTRY\USER`，9004）和整台机器的那一半（9404；少了商店程序用的那两条）
pub(super) fn key(path: &[u16]) -> Descriptor {
    const ALL: u32 = 0xF_003F;
    const READ: u32 = 0x2_0019;
    let me = crate::token::identity();
    let (system, admins, users) = (Sid::new(5, &[18]), Sid::new(5, &[32, 544]), Sid::new(5, &[32, 545]));
    let (limited, creator) = (Sid::new(5, &[12]), Sid::new(3, &[0]));
    let (both, keys) = (FILES | FOLDERS, FOLDERS);
    let mine = String::from_utf16_lossy(path).to_ascii_uppercase().starts_with("\\REGISTRY\\USER");
    let (owner, dacl, inherited) = if mine {
        let dacl = [(both, ALL, &me.user), (both, ALL, &system), (both, ALL, &admins), (both, READ, &limited)];
        (system.clone(), list(&dacl), 0)
    } else {
        let dacl = [(keys, READ, &users), (keys, ALL, &admins), (keys, ALL, &system), (keys, ALL, &creator)];
        (admins.clone(), list(&dacl), SE_DACL_AUTO_INHERITED)
    };
    Descriptor {
        owner,
        group: system.clone(),
        dacl: Some(dacl),
        dacl_control: SE_DACL_PROTECTED | inherited,
        label: None,
        label_inherited: false,
        by_default: false,
    }
}
