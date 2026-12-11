# 可选虚拟机：QEMU + HVF 在 M2 Max 上的实测（2026-12-11）

给 M7（可选虚拟机运行时）留的记录。

## 环境

M2 Max（8 性能核 + 4 效率核），32 GB，macOS 27.2.1，QEMU 11.1.4（Homebrew）。

## 直接探测 Hypervisor.framework

用一个小程序（带 `com.apple.security.hypervisor` 授权）调用：

| 接口 | 结果 |
|---|---|
| `hv_vm_config_get_el2_supported` | `false`：M2 没有嵌套虚拟化 |
| `hv_vm_config_get_max_ipa_size` | 40 位 |
| `hv_gic_get_distributor_size` / `redistributor_size` | 64 KiB / 128 KiB：硬件 vGIC 可用 |

SDK 头文件标注：`hv_gic_*` 和 EL2 相关接口都是 `API_AVAILABLE(macos(15.0))`。

## QEMU 11.1.4 的行为

| 参数 | 结果 |
|---|---|
| `-accel hvf -M virt`（默认） | `hvf-arm-gicv3`（硬件 vGIC）+ `arm-gicv2m` 做 MSI |
| `-accel hvf,kernel-irqchip=off` | 软件模拟的 `arm-gicv3`，带 `arm-gicv3-its` |
| `-M virt,its=on`（硬件 vGIC 下） | 报错：`ITS not supported on HVF when using the hardware vGIC.` |
| `-M virt,virtualization=on` | 报错：`Nested virtualization not supported on this system.` |

硬件 vGIC、12 vCPU、8 GB 下，EDK2（`edk2-aarch64-code.fd`）能正常启动到 UEFI Shell。

## 待验证

- Windows 11 ARM64 在只有 GICv2m、没有 ITS 时能否使用 MSI；不行就退回 `kernel-irqchip=off`。
- vGIC 开/关、8/12 个 vCPU 的对照跑分。效率核上的 vCPU 可能拖慢整体，用数字决定默认值。
- 没有嵌套虚拟化：Windows 里的 WSL2、Hyper-V、VBS、HVCI 都不可用；安装后应显式关闭 VBS 和 HVCI，避免白白损失性能。
- virtio-win 当前 stable 和 latest 都是 0.1.302（2026-08-27，ISO 877 MB）。
