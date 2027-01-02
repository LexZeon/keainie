// SPDX-License-Identifier: LGPL-2.1-or-later
//! 设备 `\\.\Nsi` 上的 NtDeviceIoControlFile：借来的 iphlpapi（经 nsi.dll）问网卡、地址、路由、连接的都到这里。
//! 参数怎么摆、答什么在 [`base_nt::adapters`]，Mac 那一头在 [`crate::adapters`]。

use super::*;
use crate::adapters::{machine, sockets, Changes};
use crate::files::MacFile;
use base_nt::adapters::{self, Asked, Enumerate, GetField, GetRow, Row, Table};

impl<H: Host<File = MacFile>, P: ThisProcess> Calls<H, P> {
    pub(super) fn adapter_control(
        &self,
        file: &base_nt::file::File<MacFile>,
        changes: &Arc<Changes>,
        a: &Arguments,
    ) -> Status {
        self.adapter_code(file, changes, a).unwrap_or_else(|status| status)
    }

    fn adapter_code(
        &self,
        file: &base_nt::file::File<MacFile>,
        changes: &Arc<Changes>,
        a: &Arguments,
    ) -> Result<Status, Status> {
        // 两个长度是 ULONG，高 32 位不算数
        let (code, output, room) = (a.get(5) as u32, a.get(8), a.get(9) as u32 as usize);
        let input = self.input((a.get(6), a.get(7) as u32))?;
        let known = |asked: Asked| {
            asked.map_err(|number| {
                self.not_done("NtDeviceIoControlFile", number, Some("网卡那个设备的这张表"));
                Status::NOT_SUPPORTED
            })
        };
        let (status, bytes) = match code {
            adapters::ENUMERATE => {
                let asked = Enumerate::read(&input)?;
                let table = known(asked.table)?;
                asked.answer(table, &table_rows(table), room)?
            }
            adapters::GET_ROW => {
                let asked = GetRow::read(&input)?;
                let table = known(asked.table)?;
                (Status::SUCCESS, asked.answer(table, &table_rows(table))?)
            }
            adapters::GET_FIELD => {
                let asked = GetField::read(&input)?;
                let table = known(asked.table)?;
                (Status::SUCCESS, asked.answer(table, &table_rows(table), room)?)
            }
            adapters::NOTIFY => {
                let table = known(adapters::notify(&input)?)?;
                if matches!(table, Table::Connections(_) | Table::Endpoints) {
                    self.not_done("NtDeviceIoControlFile", code, Some("套接字的表变了告诉一声"));
                    return Err(Status::NOT_SUPPORTED);
                }
                return changes.wait(table, self.request(file, a)?);
            }
            base_nt::echo::ECHO => {
                let echo = base_nt::echo::Echo::read(&input)?;
                return crate::echo::send(&changes.echoes, echo, self.request(file, a)?, (output, room));
            }
            _ => {
                self.not_done("NtDeviceIoControlFile", code, Some("网卡那个设备的控制码"));
                return Err(Status::NOT_SUPPORTED);
            }
        };
        if bytes.len() > room {
            return Err(Status::BUFFER_TOO_SMALL);
        }
        let mut request = self.request(file, a)?;
        request.signal = None;
        if !self.memory.write(output, &bytes) {
            return Err(Status::ACCESS_VIOLATION);
        }
        Ok(request.finish(status, bytes.len() as u64))
    }
}

impl<H: Host<File = MacFile>, P: ThisProcess> Calls<H, P> {
    /// 设备 `\\.\KeainieParked` 上的三个控制码（[`crate::parked`]）
    pub(super) fn parked_control(
        &self,
        file: &base_nt::file::File<MacFile>,
        parked: &Arc<crate::parked::Parked>,
        a: &Arguments,
    ) -> Status {
        self.parked_code(file, parked, a).unwrap_or_else(|status| status)
    }

    fn parked_code(
        &self,
        file: &base_nt::file::File<MacFile>,
        parked: &Arc<crate::parked::Parked>,
        a: &Arguments,
    ) -> Result<Status, Status> {
        use crate::parked::{put, Asked, ANSWER, FINISH, PARK};
        let input = self.input((a.get(6), a.get(7) as u32))?;
        let asked = Asked::read(&input)?;
        let place = (a.get(8), a.get(9) as u32 as usize);
        match a.get(5) as u32 {
            PARK => Ok(parked.park(asked.number, self.request(file, a)?, place)),
            ANSWER => {
                let request = self.request(file, a)?;
                let status = if put(&self.memory, place, asked.data) { asked.status } else { Status::ACCESS_VIOLATION };
                Ok(request.finish(status, asked.information))
            }
            // 做完别人的那一下自己不算一次请求：不碰事件、不来包
            FINISH => Ok(parked.finish(&self.memory, &asked)),
            _ => Err(Status::INVALID_DEVICE_REQUEST),
        }
    }
}

/// 一张表现在的行。套接字的表：这个环境里所有进程的（文档「GetExtendedTcpTable」）
fn table_rows(table: Table) -> Vec<Row> {
    match table {
        Table::Connections(only) => adapters::connection_rows(&sockets(&crate::peer::everyone()).0, only),
        Table::Endpoints => adapters::endpoint_rows(&sockets(&crate::peer::everyone()).1),
        _ => adapters::rows(&machine(), table),
    }
}
