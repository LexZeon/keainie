// SPDX-License-Identifier: MIT
// Vulkan 1.1、VK_KHR_win32_surface、VK_KHR_swapchain，三角形画到交换链，读回中间和角上。
// 用 Khronos Vulkan-Headers，或加 -idirafter cx-things/wine/include 用本次材料里的 vk.xml 声明。
//   x86_64-w64-mingw32-gcc -O1 -static tools/nt-answers/vktri.c -luser32 -o vktri.exe
// 32 位换 i686。加 device 只问设备、提交空批次和映射。加 hold 给台子留四秒。加 init 量建实例、枚举和销毁。
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#define VK_NO_PROTOTYPES
#define VK_USE_PLATFORM_WIN32_KHR
#if __has_include(<vulkan/vulkan.h>)
#include <vulkan/vulkan.h>
#else
#include <wine/vulkan.h>
#endif

#define CHECK(call) do { VkResult r_ = (call); \
    if (r_ != VK_SUCCESS && r_ != VK_SUBOPTIMAL_KHR) { printf("%s = %d\n", #call, r_); return 1; } } while (0)
#define NEED(test) do { if (!(test)) { printf("failed: %s\n", #test); return 1; } } while (0)
#define INSTANCE(func) PFN_vk##func func = (PFN_vk##func)get(instance, "vk" #func); NEED(func)
#define DEVICE(func) PFN_vk##func func = (PFN_vk##func)GetDeviceProcAddr(device, "vk" #func); NEED(func)

// 照 SPIR-V 1.0「Instructions」写的两个小程序。每条第一个数是字数和操作码。
// 顶点用 VertexIndex 选三点 (-.75,-.75)、(.75,-.75)、(0,.75)，片元写纯绿。
#define OP(n,code) (((n) << 16) | (code))
#define MODULE(limit) 0x07230203, 0x00010000, 0, limit, 0, OP(2,17),1, OP(3,14),0,1
#define MAIN 0x6e69616d, 0
#define TYPES OP(2,19),1, OP(3,33),2,1, OP(3,22),3,32, OP(4,23),4,3,4, \
    OP(4,32),5,3,4, OP(4,59),5,6,3, OP(4,43),3,7,0, OP(4,43),3,8,0x3f800000
#define BEGIN OP(5,54),1,9,0,2, OP(2,248),10
#define END(id) OP(3,62),6,id, OP(1,253), OP(1,56)
static const uint32_t vertex[] = {
    MODULE(26), OP(7,15),0,9,MAIN,6,13,
    OP(4,71),6,11,0, OP(4,71),13,11,42, // BuiltIn Position、VertexIndex
    TYPES, OP(4,21),11,32,1, OP(4,32),12,1,11, OP(4,59),12,13,1,
    OP(4,43),11,14,0, OP(4,43),11,15,2, OP(4,43),3,16,0xbf400000, OP(4,43),3,17,0x3f400000,
    OP(2,20),18, BEGIN, OP(4,61),11,19,13,
    OP(5,170),18,20,19,14, OP(5,170),18,21,19,15, // i==0、i==2
    OP(6,169),3,22,20,16,17, OP(6,169),3,23,21,7,22, OP(6,169),3,24,21,17,16,
    OP(7,80),4,25,23,24,7,8, END(25)
};
static const uint32_t fragment[] = {
    MODULE(12), OP(6,15),4,9,MAIN,6, OP(3,16),9,7, OP(4,71),6,30,0, // OriginUpperLeft，Location 0
    TYPES, OP(7,44),4,11,7,8,7,8, BEGIN, END(11)
};

static int has(const VkExtensionProperties *ext, unsigned count, const char *name) {
    for (unsigned i = 0; i < count; i++) if (!strcmp(ext[i].extensionName, name)) return 1;
    return 0;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    int only_device = argc > 1 && !strcmp(argv[1], "device");
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    NEED(dll);
    PFN_vkGetInstanceProcAddr get = (void *)GetProcAddress(dll, "vkGetInstanceProcAddr");
    NEED(get);
    VkInstance instance = VK_NULL_HANDLE;
    INSTANCE(EnumerateInstanceExtensionProperties);
    INSTANCE(CreateInstance);
    VkExtensionProperties ext[512];
    uint32_t count = 512;
    CHECK(EnumerateInstanceExtensionProperties(NULL, &count, ext));
    const char *enabled[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    printf("instance extensions=%u win32=%d metal=%d\n", count, has(ext,count,enabled[1]), has(ext,count,"VK_EXT_metal_surface"));
    VkApplicationInfo app = {.sType=VK_STRUCTURE_TYPE_APPLICATION_INFO, .pApplicationName="vktri", .apiVersion=VK_API_VERSION_1_1};
    VkInstanceCreateInfo ci = {.sType=VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo=&app,
        .enabledExtensionCount=only_device ? 0 : 2, .ppEnabledExtensionNames=enabled};
    CHECK(CreateInstance(&ci, NULL, &instance));
    puts("instance ok");
    INSTANCE(DestroyInstance);
    INSTANCE(EnumeratePhysicalDevices);
    if (argc > 1 && !strcmp(argv[1], "init")) {
        LARGE_INTEGER begin, end, hz;
        CHECK(EnumeratePhysicalDevices(instance, &count, NULL));
        DestroyInstance(instance, NULL);
        QueryPerformanceFrequency(&hz);
        QueryPerformanceCounter(&begin);
        for (int i = 0; i < 100; i++) {
            CHECK(CreateInstance(&ci, NULL, &instance));
            CHECK(EnumeratePhysicalDevices(instance, &count, NULL));
            DestroyInstance(instance, NULL);
        }
        QueryPerformanceCounter(&end);
        printf("devices=%u init_us=%.2f\n", count, (end.QuadPart-begin.QuadPart)*1e4/hz.QuadPart);
        return 0;
    }
    INSTANCE(GetPhysicalDeviceProperties);
    INSTANCE(GetPhysicalDeviceQueueFamilyProperties);
    INSTANCE(GetPhysicalDeviceMemoryProperties);
    INSTANCE(EnumerateDeviceExtensionProperties);
    INSTANCE(CreateDevice);
    INSTANCE(GetDeviceProcAddr);
    VkPhysicalDevice devices[16];
    count = 16;
    CHECK(EnumeratePhysicalDevices(instance, &count, devices));
    printf("devices=%u\n", count);
    if (!count) { DestroyInstance(instance, NULL); return 1; }
    VkPhysicalDevice gpu = devices[0];
    VkPhysicalDeviceProperties props;
    GetPhysicalDeviceProperties(gpu, &props);
    count = 512;
    CHECK(EnumerateDeviceExtensionProperties(gpu, NULL, &count, ext));
    printf("gpu=%s extensions=%u win32 memory=%d semaphore=%d fence=%d\n", props.deviceName, count,
           has(ext,count,"VK_KHR_external_memory_win32"), has(ext,count,"VK_KHR_external_semaphore_win32"),
           has(ext,count,"VK_KHR_external_fence_win32"));
    VkQueueFamilyProperties families[32];
    count = 32;
    GetPhysicalDeviceQueueFamilyProperties(gpu, &count, families);
    uint32_t family = 0;
    while (family < count && !(families[family].queueFlags & VK_QUEUE_GRAPHICS_BIT)) family++;
    NEED(family < count);
    float priority = 1;
    VkDeviceQueueCreateInfo queue_info = {.sType=VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        .queueFamilyIndex=family,.queueCount=1,.pQueuePriorities=&priority};
    const char *swap = "VK_KHR_swapchain";
    VkDeviceCreateInfo di = {.sType=VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount=1,
        .pQueueCreateInfos=&queue_info, .enabledExtensionCount=!only_device, .ppEnabledExtensionNames=&swap};
    VkDevice device;
    CHECK(CreateDevice(gpu, &di, NULL, &device));
    DEVICE(DestroyDevice);
    DEVICE(GetDeviceQueue);
    DEVICE(QueueSubmit);
    DEVICE(QueueWaitIdle);
    VkQueue queue = VK_NULL_HANDLE;
    GetDeviceQueue(device, family, 0, &queue);
    NEED(queue);
    CHECK(QueueSubmit(queue, 0, NULL, VK_NULL_HANDLE));
    CHECK(QueueWaitIdle(queue));
    puts("device queue ok");

    DEVICE(CreateBuffer);
    DEVICE(GetBufferMemoryRequirements);
    DEVICE(AllocateMemory);
    DEVICE(BindBufferMemory);
    DEVICE(MapMemory);
    DEVICE(UnmapMemory);
    DEVICE(FreeMemory);
    DEVICE(DestroyBuffer);
    VkBuffer buffer;
    VkBufferCreateInfo bi = {.sType=VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size=8, .usage=VK_BUFFER_USAGE_TRANSFER_DST_BIT};
    CHECK(CreateBuffer(device, &bi, NULL, &buffer));
    VkMemoryRequirements req;
    GetBufferMemoryRequirements(device, buffer, &req);
    VkPhysicalDeviceMemoryProperties mem;
    GetPhysicalDeviceMemoryProperties(gpu, &mem);
    uint32_t type = 0, flags = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
    while (type < mem.memoryTypeCount && (!(req.memoryTypeBits & (1u<<type)) ||
           (mem.memoryTypes[type].propertyFlags & flags) != flags)) type++;
    NEED(type < mem.memoryTypeCount);
    VkMemoryAllocateInfo ai = {.sType=VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, .allocationSize=req.size, .memoryTypeIndex=type};
    VkDeviceMemory memory;
    CHECK(AllocateMemory(device, &ai, NULL, &memory));
    CHECK(BindBufferMemory(device, buffer, memory, 0));
    void *data = NULL;
    CHECK(MapMemory(device, memory, 0, VK_WHOLE_SIZE, 0, &data));
    NEED(data);
    memset(data, 0, 8);
    printf("map ok low=%d\n", ((uint64_t)(uintptr_t)data >> 32) == 0);
    int ok = 1;
    if (only_device) goto done;

    HINSTANCE module = GetModuleHandleA(NULL);
    /* ADR 0331：加 mixed 只切建窗线程，核对交换链给的像素数。 */
    int mixed = argc > 2 && !strcmp(argv[2], "mixed");
    if (mixed) NEED(SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    HWND hwnd = CreateWindowA("STATIC", "vktri", WS_POPUP|WS_VISIBLE, 64,64,128,128,NULL,NULL,module,NULL);
    NEED(hwnd);
    INSTANCE(CreateWin32SurfaceKHR);
    INSTANCE(GetPhysicalDeviceSurfaceSupportKHR);
    INSTANCE(GetPhysicalDeviceSurfaceFormatsKHR);
    INSTANCE(GetPhysicalDeviceSurfaceCapabilitiesKHR);
    INSTANCE(DestroySurfaceKHR);
    VkWin32SurfaceCreateInfoKHR si = {.sType=VK_STRUCTURE_TYPE_WIN32_SURFACE_CREATE_INFO_KHR, .hwnd=hwnd, .hinstance=module};
    VkSurfaceKHR surface;
    CHECK(CreateWin32SurfaceKHR(instance, &si, NULL, &surface));
    VkBool32 supported = 0;
    CHECK(GetPhysicalDeviceSurfaceSupportKHR(gpu,family,surface,&supported));
    NEED(supported);
    VkSurfaceCapabilitiesKHR caps;
    CHECK(GetPhysicalDeviceSurfaceCapabilitiesKHR(gpu,surface,&caps));
    VkSurfaceFormatKHR formats[128];
    count = 128;
    CHECK(GetPhysicalDeviceSurfaceFormatsKHR(gpu,surface,&count,formats));
    unsigned pick = 0;
    for (; pick < count; pick++) {
        VkFormat f = formats[pick].format;
        if (f==VK_FORMAT_B8G8R8A8_UNORM || f==VK_FORMAT_B8G8R8A8_SRGB ||
            f==VK_FORMAT_R8G8B8A8_UNORM || f==VK_FORMAT_R8G8B8A8_SRGB) break;
    }
    NEED(pick<count);
    VkFormat format = formats[pick].format;
    VkExtent2D size = caps.currentExtent;
    if (mixed) {
        RECT r;
        NEED(GetClientRect(hwnd,&r));
        printf("client=%ldx%ld dpi=%u\n", r.right,r.bottom,GetDpiForWindow(hwnd));
        NEED(size.width == (UINT)r.right && size.height == (UINT)r.bottom);
    }
    printf("surface=%ux%u format=%d usage=%x\n",size.width,size.height,format,caps.supportedUsageFlags);
    NEED(size.width >= 16 && size.height >= 16 && size.width != UINT32_MAX);
    uint32_t usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    NEED((caps.supportedUsageFlags & usage)==usage);
    DEVICE(CreateSwapchainKHR);
    DEVICE(GetSwapchainImagesKHR);
    DEVICE(AcquireNextImageKHR);
    DEVICE(CreateFence);
    DEVICE(WaitForFences);
    VkSwapchainCreateInfoKHR sc = {.sType=VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR, .surface=surface,
        .minImageCount=caps.minImageCount, .imageFormat=format, .imageColorSpace=formats[pick].colorSpace,
        .imageExtent=size, .imageArrayLayers=1, .imageUsage=usage, .preTransform=caps.currentTransform,
        .compositeAlpha=caps.supportedCompositeAlpha & -caps.supportedCompositeAlpha,
        .presentMode=VK_PRESENT_MODE_FIFO_KHR,.clipped=VK_TRUE};
    VkSwapchainKHR chain;
    CHECK(CreateSwapchainKHR(device,&sc,NULL,&chain));
    VkImage images[16];
    count=16;
    CHECK(GetSwapchainImagesKHR(device,chain,&count,images));
    VkFenceCreateInfo fi={.sType=VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
    VkFence fence;
    CHECK(CreateFence(device,&fi,NULL,&fence));
    uint32_t index;
    CHECK(AcquireNextImageKHR(device,chain,5000000000ULL,VK_NULL_HANDLE,fence,&index));
    CHECK(WaitForFences(device,1,&fence,VK_TRUE,5000000000ULL));
    NEED(index<count);
    puts("swapchain acquire ok");

    DEVICE(CreateImageView);
    DEVICE(CreateRenderPass);
    DEVICE(CreateFramebuffer);
    DEVICE(CreateShaderModule);
    DEVICE(CreatePipelineLayout);
    DEVICE(CreateGraphicsPipelines);
    VkImageViewCreateInfo vi={.sType=VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,.image=images[index],
        .viewType=VK_IMAGE_VIEW_TYPE_2D,.format=format,.subresourceRange={VK_IMAGE_ASPECT_COLOR_BIT,0,1,0,1}};
    VkImageView view;
    CHECK(CreateImageView(device,&vi,NULL,&view));
    VkAttachmentDescription attachment={.format=format,.samples=VK_SAMPLE_COUNT_1_BIT,.loadOp=VK_ATTACHMENT_LOAD_OP_CLEAR,
        .storeOp=VK_ATTACHMENT_STORE_OP_STORE,.stencilLoadOp=VK_ATTACHMENT_LOAD_OP_DONT_CARE,
        .stencilStoreOp=VK_ATTACHMENT_STORE_OP_DONT_CARE,.initialLayout=VK_IMAGE_LAYOUT_UNDEFINED,
        .finalLayout=VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL};
    VkAttachmentReference color={0,VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL};
    VkSubpassDescription sub={.pipelineBindPoint=VK_PIPELINE_BIND_POINT_GRAPHICS,.colorAttachmentCount=1,.pColorAttachments=&color};
    VkSubpassDependency dep={.srcSubpass=0,.dstSubpass=VK_SUBPASS_EXTERNAL,
        .srcStageMask=VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,.dstStageMask=VK_PIPELINE_STAGE_TRANSFER_BIT,
        .srcAccessMask=VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,.dstAccessMask=VK_ACCESS_TRANSFER_READ_BIT};
    VkRenderPassCreateInfo ri={.sType=VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO,.attachmentCount=1,.pAttachments=&attachment,
        .subpassCount=1,.pSubpasses=&sub,.dependencyCount=1,.pDependencies=&dep};
    VkRenderPass pass;
    CHECK(CreateRenderPass(device,&ri,NULL,&pass));
    VkFramebufferCreateInfo frame={.sType=VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO,.renderPass=pass,
        .attachmentCount=1,.pAttachments=&view,.width=size.width,.height=size.height,.layers=1};
    VkFramebuffer fb;
    CHECK(CreateFramebuffer(device,&frame,NULL,&fb));
    VkPipelineShaderStageCreateInfo stages[2]={0};
    for (int i=0;i<2;i++) {
        VkShaderModuleCreateInfo shader={.sType=VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO,
            .codeSize=i?sizeof fragment:sizeof vertex,.pCode=i?fragment:vertex};
        stages[i].sType=VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
        stages[i].stage=i?VK_SHADER_STAGE_FRAGMENT_BIT:VK_SHADER_STAGE_VERTEX_BIT;
        stages[i].pName="main";
        CHECK(CreateShaderModule(device,&shader,NULL,&stages[i].module));
    }
    VkPipelineLayoutCreateInfo layout_info={.sType=VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
    VkPipelineLayout layout;
    CHECK(CreatePipelineLayout(device,&layout_info,NULL,&layout));
    VkPipelineVertexInputStateCreateInfo input={.sType=VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO};
    VkPipelineInputAssemblyStateCreateInfo assembly={.sType=VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO,
        .topology=VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST};
    VkViewport viewport={0,0,(float)size.width,(float)size.height,0,1};
    VkRect2D area={{0,0},size};
    VkPipelineViewportStateCreateInfo vs={.sType=VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO,
        .viewportCount=1,.pViewports=&viewport,.scissorCount=1,.pScissors=&area};
    VkPipelineRasterizationStateCreateInfo rs={.sType=VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO,
        .polygonMode=VK_POLYGON_MODE_FILL,.lineWidth=1};
    VkPipelineMultisampleStateCreateInfo ms={.sType=VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO,
        .rasterizationSamples=VK_SAMPLE_COUNT_1_BIT};
    VkPipelineColorBlendAttachmentState blend={.colorWriteMask=15};
    VkPipelineColorBlendStateCreateInfo bs={.sType=VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO,
        .attachmentCount=1,.pAttachments=&blend};
    VkGraphicsPipelineCreateInfo pi={.sType=VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO,.stageCount=2,.pStages=stages,
        .pVertexInputState=&input,.pInputAssemblyState=&assembly,.pViewportState=&vs,.pRasterizationState=&rs,
        .pMultisampleState=&ms,.pColorBlendState=&bs,.layout=layout,.renderPass=pass};
    VkPipeline pipeline;
    CHECK(CreateGraphicsPipelines(device,VK_NULL_HANDLE,1,&pi,NULL,&pipeline));
    DEVICE(CreateCommandPool);
    DEVICE(AllocateCommandBuffers);
    DEVICE(BeginCommandBuffer);
    DEVICE(CmdBeginRenderPass);
    DEVICE(CmdBindPipeline);
    DEVICE(CmdDraw);
    DEVICE(CmdEndRenderPass);
    DEVICE(CmdCopyImageToBuffer);
    DEVICE(CmdPipelineBarrier);
    DEVICE(EndCommandBuffer);
    DEVICE(QueuePresentKHR);
    VkCommandPoolCreateInfo pool_info={.sType=VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,.queueFamilyIndex=family};
    VkCommandPool pool;
    CHECK(CreateCommandPool(device,&pool_info,NULL,&pool));
    VkCommandBufferAllocateInfo ca={.sType=VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,.commandPool=pool,
        .level=VK_COMMAND_BUFFER_LEVEL_PRIMARY,.commandBufferCount=1};
    VkCommandBuffer cmd;
    CHECK(AllocateCommandBuffers(device,&ca,&cmd));
    VkCommandBufferBeginInfo begin={.sType=VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    CHECK(BeginCommandBuffer(cmd,&begin));
    VkClearValue black={.color={{0,0,0,1}}};
    VkRenderPassBeginInfo draw={.sType=VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,.renderPass=pass,
        .framebuffer=fb,.renderArea=area,.clearValueCount=1,.pClearValues=&black};
    CmdBeginRenderPass(cmd,&draw,VK_SUBPASS_CONTENTS_INLINE);
    CmdBindPipeline(cmd,VK_PIPELINE_BIND_POINT_GRAPHICS,pipeline);
    CmdDraw(cmd,3,1,0,0);
    CmdEndRenderPass(cmd);
    VkBufferImageCopy copy[2]={0};
    for (int i=0;i<2;i++) {
        copy[i].bufferOffset=i*4;
        copy[i].imageSubresource=(VkImageSubresourceLayers){VK_IMAGE_ASPECT_COLOR_BIT,0,0,1};
        copy[i].imageExtent=(VkExtent3D){1,1,1};
    }
    copy[0].imageOffset=(VkOffset3D){size.width/2,size.height/2,0};
    CmdCopyImageToBuffer(cmd,images[index],VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,buffer,2,copy);
    VkImageMemoryBarrier done_image={.sType=VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,.srcAccessMask=VK_ACCESS_TRANSFER_READ_BIT,
        .oldLayout=VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,.newLayout=VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
        .srcQueueFamilyIndex=VK_QUEUE_FAMILY_IGNORED,.dstQueueFamilyIndex=VK_QUEUE_FAMILY_IGNORED,
        .image=images[index],.subresourceRange=vi.subresourceRange};
    VkMemoryBarrier read={.sType=VK_STRUCTURE_TYPE_MEMORY_BARRIER,.srcAccessMask=VK_ACCESS_TRANSFER_WRITE_BIT,
        .dstAccessMask=VK_ACCESS_HOST_READ_BIT};
    CmdPipelineBarrier(cmd,VK_PIPELINE_STAGE_TRANSFER_BIT,VK_PIPELINE_STAGE_HOST_BIT|VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                       0,1,&read,0,NULL,1,&done_image);
    CHECK(EndCommandBuffer(cmd));
    VkSubmitInfo submit={.sType=VK_STRUCTURE_TYPE_SUBMIT_INFO,.commandBufferCount=1,.pCommandBuffers=&cmd};
    CHECK(QueueSubmit(queue,1,&submit,VK_NULL_HANDLE));
    CHECK(QueueWaitIdle(queue));
    uint8_t *p=data;
    ok=!p[0] && p[1]==255 && !p[2] && p[3]==255 && !p[4] && !p[5] && !p[6] && p[7]==255;
    printf("center=%02x%02x%02x%02x corner=%02x%02x%02x%02x %s\n",
           p[0],p[1],p[2],p[3],p[4],p[5],p[6],p[7],ok?"ok":"FAIL");
    VkPresentInfoKHR present={.sType=VK_STRUCTURE_TYPE_PRESENT_INFO_KHR,.swapchainCount=1,
        .pSwapchains=&chain,.pImageIndices=&index};
    CHECK(QueuePresentKHR(queue,&present));
    CHECK(QueueWaitIdle(queue));
    puts("present ok");
    if (argc>1 && !strcmp(argv[1],"hold")) Sleep(4000);
#define DROP(what,object) do { DEVICE(Destroy##what); Destroy##what(device,object,NULL); } while (0)
    DROP(CommandPool,pool);
    DROP(Pipeline,pipeline);
    DROP(PipelineLayout,layout);
    for (int i=0;i<2;i++) DROP(ShaderModule,stages[i].module);
    DROP(Framebuffer,fb);
    DROP(RenderPass,pass);
    DROP(ImageView,view);
    DROP(Fence,fence);
    DROP(SwapchainKHR,chain);
    DestroySurfaceKHR(instance,surface,NULL);
    DestroyWindow(hwnd);
done:
    UnmapMemory(device,memory);
    DestroyBuffer(device,buffer,NULL);
    FreeMemory(device,memory,NULL);
    DestroyDevice(device,NULL);
    DestroyInstance(instance,NULL);
    return !ok;
}
