/* SPDX-License-Identifier: MIT
 *
 * 测试用（B92，docs/research/kosmickrisp.md）：让 Wine（CrossOver 的 win32u、winemac）直接用 Mesa 的 KosmicKrisp。
 * - win32u 用 dlopen 打开 Vulkan 库，再用 dlsym 找 vkGetInstanceProcAddr、vkGetDeviceProcAddr（MoltenVK 直接导出这两个）；
 *   Mesa 的驱动只导出 ICD 入口（vk_icd*），这里补上这两个。
 * - winemac 用 dlsym 看库里有没有 vkCreateMetalSurfaceEXT，决定把 VK_KHR_win32_surface 映射成 VK_EXT_metal_surface，
 *   还是 MoltenVK 专有的 VK_MVK_macos_surface；KosmicKrisp 只有前者，这里也导出一个，转给驱动自己的实现。
 * 正式用的话应该改 Wine，不靠这一层（见 ADR 0111）。
 */
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

typedef void (*PFN_vkVoidFunction)(void);
typedef void *VkInstance;
typedef void *VkDevice;
typedef PFN_vkVoidFunction (*PFN_get_device_proc_addr)(VkDevice, const char *);
typedef int32_t (*PFN_create_metal_surface)(VkInstance, const void *, const void *, void *);

extern PFN_vkVoidFunction vk_icdGetInstanceProcAddr(VkInstance, const char *);
extern int32_t vk_icdNegotiateLoaderICDInterfaceVersion(uint32_t *);

static PFN_get_device_proc_addr real_get_device_proc_addr;
static pthread_once_t once = PTHREAD_ONCE_INIT;

static void negotiate(void)
{
    uint32_t version = 7;
    vk_icdNegotiateLoaderICDInterfaceVersion(&version);
}

__attribute__((visibility("default"))) PFN_vkVoidFunction vkGetDeviceProcAddr(VkDevice device, const char *name)
{
    return real_get_device_proc_addr ? real_get_device_proc_addr(device, name) : NULL;
}

__attribute__((visibility("default"))) PFN_vkVoidFunction vkGetInstanceProcAddr(VkInstance instance, const char *name)
{
    pthread_once(&once, negotiate);
    if (instance && !real_get_device_proc_addr)
        real_get_device_proc_addr =
            (PFN_get_device_proc_addr)vk_icdGetInstanceProcAddr(instance, "vkGetDeviceProcAddr");
    if (!strcmp(name, "vkGetInstanceProcAddr"))
        return (PFN_vkVoidFunction)vkGetInstanceProcAddr;
    if (!strcmp(name, "vkGetDeviceProcAddr"))
        return (PFN_vkVoidFunction)vkGetDeviceProcAddr;
    return vk_icdGetInstanceProcAddr(instance, name);
}

__attribute__((visibility("default"))) int32_t vkCreateMetalSurfaceEXT(VkInstance instance, const void *info,
                                                                       const void *allocator, void *surface)
{
    PFN_create_metal_surface real =
        (PFN_create_metal_surface)vk_icdGetInstanceProcAddr(instance, "vkCreateMetalSurfaceEXT");
    return real ? real(instance, info, allocator, surface) : -7; /* VK_ERROR_EXTENSION_NOT_PRESENT */
}
