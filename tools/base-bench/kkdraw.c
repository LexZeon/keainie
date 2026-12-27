// SPDX-License-Identifier: MIT
// Vulkan 1.1、VK_KHR_push_descriptor、LoaderDriverInterface 第五版。直连随包的 ICD，离屏逐点查。
// 复用 vktri.c 的渲染通道、管线和 SPIR-V 1.0 写法，不用窗口、装载器或着色器工具。
#include <dlfcn.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <time.h>
#define VK_NO_PROTOTYPES
#include <vulkan/vulkan.h>

#define CHECK(call) do { VkResult r_ = (call); \
    if (r_ != VK_SUCCESS) { printf("%s = %d\n", #call, r_); return 1; } } while (0)
#define NEED(test) do { if (!(test)) { printf("failed: %s\n", #test); return 1; } } while (0)
#define INSTANCE(func) PFN_vk##func func = (PFN_vk##func)get(instance, "vk" #func); NEED(func)
#define DEVICE(func) PFN_vk##func func = (PFN_vk##func)GetDeviceProcAddr(device, "vk" #func); NEED(func)

#define OP(n,code) (((n) << 16) | (code))
#define MODULE(limit) 0x07230203, 0x00010000, 0, limit, 0, OP(2,17),1, OP(3,14),0,1
#define MAIN 0x6e69616d, 0
#define TYPES OP(2,19),1, OP(3,33),2,1, OP(3,22),3,32, OP(4,23),4,3,4, \
    OP(4,32),5,3,4, OP(4,59),5,6,3, OP(4,43),3,7,0, OP(4,43),3,8,0x3f800000
#define BEGIN OP(5,54),1,9,0,2, OP(2,248),10
#define END(id) OP(3,62),6,id, OP(1,253), OP(1,56)

// 顶点的第 5 个位置从绑定 7 取齐次坐标，三个顶点盖满屏幕，裁剪到一个像素。
static const uint32_t vertex[] = {
    MODULE(14), OP(7,15),0,9,MAIN,6,12,
    OP(4,71),6,11,0, OP(4,71),12,30,5,
    TYPES, OP(4,32),11,1,4, OP(4,59),11,12,1,
    BEGIN, OP(4,61),4,13,12, END(13)
};

// 片元写两个推送 UBO + 第二个动态 UBO + 偏移 112 的推送常量。四个来源各管一个分量。
#define BIND(id,set,binding) OP(4,71),id,34,set, OP(4,71),id,33,binding
#define BLOCK(id,offset) OP(3,71),id,2, OP(5,72),id,0,35,offset
#define READ(ptr,var,at,val) OP(5,65),ptr,at,var,12, OP(4,61),4,val,at
static const uint32_t fragment[] = {
    MODULE(34), OP(6,15),4,9,MAIN,6, OP(3,16),9,7, OP(4,71),6,30,0,
    BLOCK(13,0), BLOCK(19,112), BIND(16,0,0), BIND(17,0,7), BIND(18,1,7),
    TYPES, OP(4,21),11,32,0, OP(4,43),11,12,0,
    OP(3,30),13,4, OP(4,32),14,2,13, OP(4,32),15,2,4,
    OP(4,59),14,16,2, OP(4,59),14,17,2, OP(4,59),14,18,2,
    OP(3,30),19,4, OP(4,32),20,9,19, OP(4,32),21,9,4, OP(4,59),20,22,9,
    BEGIN, READ(15,16,23,24), READ(15,17,25,26), READ(15,18,27,28), READ(21,22,29,30),
    OP(5,129),4,31,24,26, OP(5,129),4,32,28,30, OP(5,129),4,33,31,32, END(33)
};

enum { W=64, H=64, N=W*H, STEP=256, VBO=3*256*STEP, INDIRECT=VBO+64, OUT=VBO+256 };

static void expected(unsigned i, unsigned seed, uint8_t rgba[4]) {
    rgba[0]=((i/2)*73 + seed) & 255;
    rgba[1]=((i/5)*31 + seed) & 255;
    rgba[2]=((i/3)*19 + seed) & 255;
    rgba[3]=((i/17)*11 + seed) & 255;
}

int main(int argc, char **argv) {
    setbuf(stdout,NULL);
    NEED(argc==2);
    void *lib=dlopen(argv[1],RTLD_NOW|RTLD_LOCAL|RTLD_FIRST);
    if (!lib) { fprintf(stderr,"%s\n",dlerror()); return 1; }
    VkResult (*negotiate)(uint32_t *)=dlsym(lib,"vk_icdNegotiateLoaderICDInterfaceVersion");
    PFN_vkGetInstanceProcAddr get=dlsym(lib,"vk_icdGetInstanceProcAddr");
    NEED(negotiate && get);
    uint32_t version=5;
    CHECK(negotiate(&version));
    VkInstance instance=VK_NULL_HANDLE;
    INSTANCE(CreateInstance);
    VkApplicationInfo app={.sType=VK_STRUCTURE_TYPE_APPLICATION_INFO,.apiVersion=VK_API_VERSION_1_1};
    VkInstanceCreateInfo ci={.sType=VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,.pApplicationInfo=&app};
    CHECK(CreateInstance(&ci,NULL,&instance));
    INSTANCE(DestroyInstance);
    INSTANCE(EnumeratePhysicalDevices);
    uint32_t count;
    INSTANCE(GetPhysicalDeviceProperties);
    INSTANCE(GetPhysicalDeviceQueueFamilyProperties);
    INSTANCE(GetPhysicalDeviceMemoryProperties);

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

    NEED(props.limits.minUniformBufferOffsetAlignment<=STEP);
    VkQueueFamilyProperties families[32];
    count = 32;
    GetPhysicalDeviceQueueFamilyProperties(gpu, &count, families);
    uint32_t family = 0;
    while (family < count && !(families[family].queueFlags & VK_QUEUE_GRAPHICS_BIT)) family++;
    NEED(family < count);
    float priority = 1;
    VkDeviceQueueCreateInfo queue_info = {.sType=VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
        .queueFamilyIndex=family,.queueCount=1,.pQueuePriorities=&priority};

    const char *push=VK_KHR_PUSH_DESCRIPTOR_EXTENSION_NAME;
    VkDeviceCreateInfo di={.sType=VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO,.queueCreateInfoCount=1,
        .pQueueCreateInfos=&queue_info,.enabledExtensionCount=1,.ppEnabledExtensionNames=&push};
    VkDevice device;
    CHECK(CreateDevice(gpu, &di, NULL, &device));
    DEVICE(DestroyDevice);
    DEVICE(GetDeviceQueue);
    DEVICE(QueueSubmit);
    DEVICE(QueueWaitIdle);
    VkQueue queue = VK_NULL_HANDLE;
    GetDeviceQueue(device, family, 0, &queue);
    NEED(queue);
    DEVICE(CreateBuffer);
    DEVICE(GetBufferMemoryRequirements);
    DEVICE(AllocateMemory);
    DEVICE(BindBufferMemory);
    DEVICE(MapMemory);
    DEVICE(UnmapMemory);
    DEVICE(FreeMemory);
    DEVICE(DestroyBuffer);
    VkBuffer buffer;
    VkBufferCreateInfo bi = {.sType=VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, .size=OUT+4*N,
        .usage=VK_BUFFER_USAGE_TRANSFER_DST_BIT|VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT|
               VK_BUFFER_USAGE_VERTEX_BUFFER_BIT|VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT};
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

    memset(data,0,OUT+4*N);
    uint8_t *bytes=data;
    for (int c=0;c<3;c++) for (int i=0;i<256;i++)
        ((float *)(bytes+(256*c+i)*STEP))[c]=i/255.f;
    const float positions[]={-1,-1,0,1, 3,-1,0,1, -1,3,0,1};
    memcpy(bytes+VBO,positions,sizeof positions);
    VkDrawIndirectCommand indirect={3,1,0,0};
    memcpy(bytes+INDIRECT,&indirect,sizeof indirect);

    DEVICE(CreateImage);
    DEVICE(GetImageMemoryRequirements);
    DEVICE(BindImageMemory);
    VkImage image;
    VkFormat format=VK_FORMAT_R8G8B8A8_UNORM;
    VkExtent2D size={W,H};
    VkImageCreateInfo ii={.sType=VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,.imageType=VK_IMAGE_TYPE_2D,
        .format=format,.extent={W,H,1},.mipLevels=1,.arrayLayers=1,.samples=VK_SAMPLE_COUNT_1_BIT,
        .usage=VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT|VK_IMAGE_USAGE_TRANSFER_SRC_BIT};
    CHECK(CreateImage(device,&ii,NULL,&image));
    GetImageMemoryRequirements(device,image,&req);
    NEED(req.memoryTypeBits);
    ai.memoryTypeIndex=__builtin_ctz(req.memoryTypeBits);
    ai.allocationSize=req.size;
    VkDeviceMemory pixels;
    CHECK(AllocateMemory(device,&ai,NULL,&pixels));
    CHECK(BindImageMemory(device,image,pixels,0));
    DEVICE(CreateImageView);
    DEVICE(CreateRenderPass);
    DEVICE(CreateFramebuffer);
    DEVICE(CreateShaderModule);
    DEVICE(CreatePipelineLayout);
    DEVICE(CreateGraphicsPipelines);
    VkImageViewCreateInfo vi={.sType=VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,.image=image,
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

    DEVICE(CreateDescriptorSetLayout);
    DEVICE(CreateDescriptorPool);
    DEVICE(AllocateDescriptorSets);
    DEVICE(UpdateDescriptorSets);
    VkDescriptorSetLayout sets[2];
    const VkDescriptorType dyn=VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER_DYNAMIC;
    const VkDescriptorType ubo=VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
    for (int k=0;k<2;k++) {
        VkDescriptorSetLayoutBinding bindings[2]={
            {0,k?dyn:ubo,1,VK_SHADER_STAGE_FRAGMENT_BIT,NULL},
            {7,k?dyn:ubo,1,VK_SHADER_STAGE_FRAGMENT_BIT,NULL}};
        VkDescriptorSetLayoutCreateInfo si={.sType=VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO,
            .flags=k?0:VK_DESCRIPTOR_SET_LAYOUT_CREATE_PUSH_DESCRIPTOR_BIT_KHR,
            .bindingCount=2,.pBindings=bindings};
        CHECK(CreateDescriptorSetLayout(device,&si,NULL,&sets[k]));
    }
    VkDescriptorPoolSize capacity={dyn,2};
    VkDescriptorPoolCreateInfo dpi={.sType=VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
        .maxSets=1,.poolSizeCount=1,.pPoolSizes=&capacity};
    VkDescriptorPool descriptors;
    CHECK(CreateDescriptorPool(device,&dpi,NULL,&descriptors));
    VkDescriptorSetAllocateInfo dai={.sType=VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
        .descriptorPool=descriptors,.descriptorSetCount=1,.pSetLayouts=&sets[1]};
    VkDescriptorSet set;
    CHECK(AllocateDescriptorSets(device,&dai,&set));
    VkDescriptorBufferInfo infos[2]={{buffer,0,16},{buffer,512*STEP,16}};
    VkWriteDescriptorSet writes[2];
    for (int k=0;k<2;k++)
        writes[k]=(VkWriteDescriptorSet){.sType=VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,.dstSet=set,
            .dstBinding=k?7:0,.descriptorCount=1,.descriptorType=dyn,.pBufferInfo=&infos[k]};
    UpdateDescriptorSets(device,2,writes,0,NULL);
    for (int k=0;k<2;k++) { writes[k].dstSet=VK_NULL_HANDLE; writes[k].descriptorType=ubo; }

    VkPushConstantRange range={VK_SHADER_STAGE_FRAGMENT_BIT,112,16};
    VkPipelineLayoutCreateInfo layout_info={.sType=VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO,
        .setLayoutCount=2,.pSetLayouts=sets,.pushConstantRangeCount=1,.pPushConstantRanges=&range};
    VkPipelineLayout layout;
    CHECK(CreatePipelineLayout(device,&layout_info,NULL,&layout));
    VkVertexInputBindingDescription binding={7,16,VK_VERTEX_INPUT_RATE_VERTEX};
    VkVertexInputAttributeDescription attr={5,7,VK_FORMAT_R32G32B32A32_SFLOAT,0};
    VkPipelineVertexInputStateCreateInfo input={.sType=VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO,
        .vertexBindingDescriptionCount=1,.pVertexBindingDescriptions=&binding,
        .vertexAttributeDescriptionCount=1,.pVertexAttributeDescriptions=&attr};
    VkDynamicState scissor=VK_DYNAMIC_STATE_SCISSOR;
    VkPipelineDynamicStateCreateInfo dynamic={.sType=VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO,
        .dynamicStateCount=1,.pDynamicStates=&scissor};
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
        .pDynamicState=&dynamic,.pVertexInputState=&input,.pInputAssemblyState=&assembly,.pViewportState=&vs,.pRasterizationState=&rs,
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

    DEVICE(CmdSetScissor);
    DEVICE(CmdBindVertexBuffers);
    DEVICE(CmdPushDescriptorSetKHR);
    DEVICE(CmdPushDescriptorSetWithTemplateKHR);
    DEVICE(CreateDescriptorUpdateTemplate);
    // VK_KHR_push_descriptor：和 Zink 一样也走模板，源数据和直接写指向同一对 UBO。
    VkDescriptorUpdateTemplateEntry entries[2]={
        {0,0,1,ubo,0,sizeof *infos}, {7,0,1,ubo,sizeof *infos,sizeof *infos}};
    VkDescriptorUpdateTemplateCreateInfo ti={.sType=VK_STRUCTURE_TYPE_DESCRIPTOR_UPDATE_TEMPLATE_CREATE_INFO,
        .descriptorUpdateEntryCount=2,.pDescriptorUpdateEntries=entries,
        .templateType=VK_DESCRIPTOR_UPDATE_TEMPLATE_TYPE_PUSH_DESCRIPTORS_KHR,
        .pipelineBindPoint=VK_PIPELINE_BIND_POINT_GRAPHICS,.pipelineLayout=layout,.set=0};
    VkDescriptorUpdateTemplate update;
    CHECK(CreateDescriptorUpdateTemplate(device,&ti,NULL,&update));
    DEVICE(CmdPushConstants);
    DEVICE(CmdBindDescriptorSets);
    DEVICE(CmdDrawIndirect);
    DEVICE(ResetCommandPool);
    DEVICE(TrimCommandPool);
    VkCommandPoolCreateInfo pool_info={.sType=VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,.queueFamilyIndex=family};
    VkCommandPool pool;
    CHECK(CreateCommandPool(device,&pool_info,NULL,&pool));
    VkCommandBufferAllocateInfo ca={.sType=VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,.commandPool=pool,
        .level=VK_COMMAND_BUFFER_LEVEL_PRIMARY,.commandBufferCount=1};
    VkCommandBuffer cmd;
    CHECK(AllocateCommandBuffers(device,&ca,&cmd));

    // Vulkan Command Buffer Lifecycle：不设 ONE_TIME，每次等队列空闲再改读回区和重提。
    for (unsigned round=0;round<3;round++) {
        unsigned seed=round*37+1;
        uint64_t start=clock_gettime_nsec_np(CLOCK_MONOTONIC);
        VkCommandBufferBeginInfo begin={.sType=VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
        CHECK(BeginCommandBuffer(cmd,&begin));
        VkClearValue black={.color={{0,0,0,1}}};
        VkRenderPassBeginInfo draw={.sType=VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,.renderPass=pass,
            .framebuffer=fb,.renderArea=area,.clearValueCount=1,.pClearValues=&black};
        CmdBeginRenderPass(cmd,&draw,VK_SUBPASS_CONTENTS_INLINE);
        CmdBindPipeline(cmd,VK_PIPELINE_BIND_POINT_GRAPHICS,pipeline);
        VkDeviceSize offset=VBO;
        CmdBindVertexBuffers(cmd,7,1,&buffer,&offset);
        for (unsigned i=0;i<N;i++) {
            uint8_t color[4];
            expected(i,seed,color);
            VkRect2D rect={{i%W,i/W},{1,1}};
            CmdSetScissor(cmd,0,1,&rect);
            infos[0].offset=color[0]*STEP;
            infos[1].offset=(256+color[1])*STEP;
            // 偶数笔改红，每五笔改绿。其余笔有的复推相同内容，有的不推。
            if (!(i%10))
                CmdPushDescriptorSetWithTemplateKHR(cmd,update,layout,0,infos);
            else if (!(i%5) || !(i%2) || i%4==1)
                CmdPushDescriptorSetKHR(cmd,VK_PIPELINE_BIND_POINT_GRAPHICS,layout,0,i%5?1:2,writes);
            if (!(i%3)) {
                uint32_t offsets[2]={((i+1)%256)*STEP,color[2]*STEP};
                CmdBindDescriptorSets(cmd,VK_PIPELINE_BIND_POINT_GRAPHICS,layout,1,1,&set,2,offsets);
            }
            if (!(i%17)) {
                float a[4]={0,0,0,color[3]/255.f};
                CmdPushConstants(cmd,layout,VK_SHADER_STAGE_FRAGMENT_BIT,112,sizeof a,a);
            }
            if (i%19) CmdDraw(cmd,3,1,0,0);
            else CmdDrawIndirect(cmd,buffer,INDIRECT,1,sizeof indirect);
        }
        CmdEndRenderPass(cmd);
        VkBufferImageCopy copy={.bufferOffset=OUT,.imageSubresource={VK_IMAGE_ASPECT_COLOR_BIT,0,0,1},
            .imageExtent={W,H,1}};
        CmdCopyImageToBuffer(cmd,image,VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,buffer,1,&copy);
        VkMemoryBarrier read={.sType=VK_STRUCTURE_TYPE_MEMORY_BARRIER,.srcAccessMask=VK_ACCESS_TRANSFER_WRITE_BIT,
            .dstAccessMask=VK_ACCESS_HOST_READ_BIT};
        CmdPipelineBarrier(cmd,VK_PIPELINE_STAGE_TRANSFER_BIT,VK_PIPELINE_STAGE_HOST_BIT,0,1,&read,0,NULL,0,NULL);
        CHECK(EndCommandBuffer(cmd));
        printf("第%u轮 录制%u笔 %.3f ms\n",round+1,N,(clock_gettime_nsec_np(CLOCK_MONOTONIC)-start)/1e6);
        for (unsigned repeat=0;repeat<3;repeat++) {
            memset(bytes+OUT,0xcc,4*N);
            VkSubmitInfo submit={.sType=VK_STRUCTURE_TYPE_SUBMIT_INFO,.commandBufferCount=1,.pCommandBuffers=&cmd};
            CHECK(QueueSubmit(queue,1,&submit,VK_NULL_HANDLE));
            CHECK(QueueWaitIdle(queue));
            for (unsigned i=0;i<N;i++) {
                uint8_t want[4], *got=bytes+OUT+4*i;
                expected(i,seed,want);
                if (memcmp(want,got,4)) {
                    printf("提交%u (%u,%u) 期望 %u %u %u %u 得到 %u %u %u %u\n",
                        repeat+1,i%W,i/W,want[0],want[1],want[2],want[3],got[0],got[1],got[2],got[3]);
                    return 1;
                }
            }
            printf("提交%u %u 点全对\n",repeat+1,N);
        }
        CHECK(ResetCommandPool(device,pool,round==1?VK_COMMAND_POOL_RESET_RELEASE_RESOURCES_BIT:0));
        if (round==1) TrimCommandPool(device,pool,0);
    }
#define DROP(what,object) do { DEVICE(Destroy##what); Destroy##what(device,object,NULL); } while (0)
    DROP(CommandPool,pool);
    DROP(DescriptorUpdateTemplate,update);
    DROP(Pipeline,pipeline);
    DROP(PipelineLayout,layout);
    for (int i=0;i<2;i++) DROP(ShaderModule,stages[i].module);
    DROP(Framebuffer,fb);
    DROP(RenderPass,pass);
    DROP(ImageView,view);
    DROP(DescriptorPool,descriptors);
    for (int i=0;i<2;i++) DROP(DescriptorSetLayout,sets[i]);
    DROP(Image,image);
    FreeMemory(device,pixels,NULL);
    UnmapMemory(device,memory);
    DestroyBuffer(device,buffer,NULL);
    FreeMemory(device,memory,NULL);
    DestroyDevice(device,NULL);
    DestroyInstance(instance,NULL);
    return 0;
}
