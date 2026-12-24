// SPDX-License-Identifier: LGPL-2.1-or-later
//! 电源的几样（文档「CallNtPowerInformation」「POWER_INFORMATION_LEVEL」），怎么摆照文档里的各个结构，怎么答照真 Windows
//! （tools/nt-answers/q_misc3.h 的 NtPowerInformation/*）。数由宿主给。

use crate::Status;

/// 文档「POWER_INFORMATION_LEVEL」
pub const POLICY_AC: u32 = 0;
pub const POLICY_DC: u32 = 1;
pub const CAPABILITIES: u32 = 4;
pub const BATTERY: u32 = 5;
pub const POLICY_NOW: u32 = 8;
pub const ADMINISTRATOR: u32 = 9;
pub const PROCESSORS: u32 = 11;
pub const INFORMATION: u32 = 12;
pub const LAST_WAKE: u32 = 14;
pub const LAST_SLEEP: u32 = 15;
pub const EXECUTION: u32 = 16;
/// Vista 起没有了的几种处理器方案（`/processor_ac`、`/processor_dc`、`/processor_now`）
const GONE: [u32; 3] = [18, 19, 22];
/// 比最后一种还大的（`/level_far`、`/level_minus`）；最后一种是几文档没给数，留宽一点，中间的说没做
const PAST: u32 = 128;

/// 宿主知道的
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts {
    pub plugged: bool,
    /// 电池剩百分之几；没有电池 None
    pub percent: Option<u32>,
    pub charging: bool,
    pub minutes: Option<u32>,
    /// 有几个处理器、多少 MHz
    pub processors: u32,
    pub mhz: u32,
    /// 处理器闲着百分之几
    pub idle: u32,
    /// 上一次醒、睡的时候，从开机起的 100 纳秒数，没睡过 0
    pub wake: u64,
    pub sleep: u64,
    /// 现在不让睡的几位（[`crate::power`]）
    pub execution: u32,
}

/// 看种类对不对、给的地方对不对：`input` 是给了输入，`output` 是给了放答案的地方。能答的答 Ok，之后照 [`answer`]
pub fn check(level: u32, input: bool, output: bool) -> Result<(), Status> {
    if level >= PAST {
        return Err(Status::INVALID_PARAMETER);
    }
    // 给了输入是要改，要特权（`in=C0000061`）；处理器这一种不收输入（`/processors`）
    if input && level != PROCESSORS {
        return Err(Status::PRIVILEGE_NOT_HELD);
    }
    if GONE.contains(&level) {
        return Err(Status::NOT_IMPLEMENTED);
    }
    if input || !output {
        return Err(Status::INVALID_PARAMETER);
    }
    Ok(())
}

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// 答案的字节；没做的种类 NOT_IMPLEMENTED
pub fn answer(level: u32, facts: &Facts) -> Result<Vec<u8>, Status> {
    let battery = facts.percent.is_some();
    Ok(match level {
        POLICY_AC | POLICY_DC | POLICY_NOW => policy(),
        CAPABILITIES => {
            // SYSTEM_POWER_CAPABILITIES：能关机（S5）、醒得全（FullWake）；不说能睡（S1～S4），底座不替程序让 Mac 睡
            let mut out = vec![0; 76];
            out[7] = 1;
            out[9] = 1;
            // 在 6 个备用的字节后面：SystemBatteriesPresent
            out[30] = battery.into();
            out
        }
        BATTERY => {
            // SYSTEM_BATTERY_STATE。Mac 公开的接口只说百分之几，不说几毫瓦时：拿 100 当充满
            let mut out = vec![0; 32];
            out[0] = facts.plugged.into();
            out[1] = battery.into();
            out[2] = facts.charging.into();
            out[3] = (battery && !facts.plugged).into();
            if let Some(percent) = facts.percent {
                put(&mut out, 8, 100);
                put(&mut out, 12, percent);
                // 还能用几秒，不知道是全 1（文档「SYSTEM_POWER_STATUS」的 BatteryLifeTime）
                put(&mut out, 20, facts.minutes.map_or(u32::MAX, |minutes| minutes.saturating_mul(60)));
            }
            out
        }
        // ADMINISTRATOR_POWER_POLICY：最浅睡到 S1、最深到休眠，关屏幕、停硬盘的时间不限（`info_power_administrator`）
        ADMINISTRATOR => [2, 5, 0, u32::MAX, 0, u32::MAX].into_iter().flat_map(u32::to_le_bytes).collect(),
        // PROCESSOR_POWER_INFORMATION：第几个、最高、现在、限到多少 MHz，最深的、现在的空闲档
        PROCESSORS => (0..facts.processors)
            .flat_map(|i| [i, facts.mhz, facts.mhz, facts.mhz, 1, 1])
            .flat_map(u32::to_le_bytes)
            .collect(),
        // SYSTEM_POWER_INFORMATION：闲到多少才睡、现在闲多少、还差几秒睡、散热的样子
        INFORMATION => [0, facts.idle.min(100), 0, 0].into_iter().flat_map(u32::to_le_bytes).collect(),
        LAST_WAKE => facts.wake.to_le_bytes().to_vec(),
        LAST_SLEEP => facts.sleep.to_le_bytes().to_vec(),
        EXECUTION => facts.execution.to_le_bytes().to_vec(),
        _ => return Err(Status::NOT_IMPLEMENTED),
    })
}

/// SYSTEM_POWER_POLICY，232 个字节：照真 Windows 2025 上没电池的机器说的（`info_power_policy_ac`，插电、用电池、现在三份一样）：
/// 版本 1，按电源键关机，开盖就醒，最浅、最深都只到不睡，电量低那四档，不关屏幕、不停硬盘、不自动睡
fn policy() -> Vec<u8> {
    let mut out = vec![0; 232];
    for (at, value) in [
        (0, 1),
        (4, 6),
        (40, 1),
        (68, 1),
        (72, 1),
        (76, 1),
        (80, 1),
        (92, 1),
        (100, 5),
        (112, 1),
        (116, 1),
        (124, 10),
        (136, 1),
        (140, 1),
        (164, 1),
        (188, 1),
    ] {
        put(&mut out, at, value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_come_in_the_real_order() {
        assert_eq!(check(BATTERY, false, true), Ok(()));
        assert_eq!(check(BATTERY, false, false), Err(Status::INVALID_PARAMETER));
        assert_eq!(check(BATTERY, true, true), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(check(PROCESSORS, true, true), Err(Status::INVALID_PARAMETER));
        assert_eq!(check(18, true, true), Err(Status::PRIVILEGE_NOT_HELD));
        assert_eq!(check(18, false, false), Err(Status::NOT_IMPLEMENTED));
        assert_eq!([check(1000, false, true), check(u32::MAX, false, true)], [Err(Status::INVALID_PARAMETER); 2]);
    }

    /// 没电池的和真 Windows 一个字节不差；有电池的照文档
    #[test]
    fn batteries_and_sizes_follow_the_documents() {
        let desk = Facts { plugged: true, processors: 4, mhz: 2596, idle: 87, ..Facts::default() };
        assert_eq!(answer(BATTERY, &desk).unwrap(), [&[1u8][..], &[0; 31]].concat());
        let sizes =
            [(0, 232), (1, 232), (4, 76), (5, 32), (8, 232), (9, 24), (11, 96), (12, 16), (14, 8), (15, 8), (16, 4)];
        for (level, size) in sizes {
            assert_eq!(answer(level, &desk).unwrap().len(), size, "{level}");
        }
        let processors = answer(PROCESSORS, &desk).unwrap();
        assert_eq!(processors[24..32], [1, 0, 0, 0, 0x24, 0x0a, 0, 0]);
        assert_eq!(answer(CAPABILITIES, &desk).unwrap()[..12], [0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        let lap = Facts { percent: Some(63), minutes: Some(90), ..Facts::default() };
        let state = answer(BATTERY, &lap).unwrap();
        assert_eq!(state[..4], [0, 1, 0, 1]);
        assert_eq!((state[8], state[12], state[20..24].to_vec()), (100, 63, 5400u32.to_le_bytes().to_vec()));
        let idle = answer(BATTERY, &Facts { minutes: None, ..lap }).unwrap();
        assert_eq!(idle[20..24], [0xff; 4]);
        assert_eq!(answer(40, &lap), Err(Status::NOT_IMPLEMENTED));
    }
}
