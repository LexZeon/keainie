/* Keainie 的 D3D12 能力探针（MIT，ADR 0170）：问 D3D12 能建到哪个功能级别、支持到哪个着色器模型和资源绑定层级。
 * 用 mingw-w64 的公开头文件（d3d12.h），接口和数值照微软公开文档「D3D12CreateDevice」「ID3D12Device::CheckFeatureSupport」
 * 「D3D12_FEATURE」「D3D_FEATURE_LEVEL」「D3D_SHADER_MODEL」。
 * 输出一行一项：create_<级别>=<HRESULT>，max_feature_level、highest_shader_model、resource_binding_tier；最后一行 RESULT ok 或 RESULT bad。 */
#define COBJMACROS
#include <windows.h>
#include <d3d12.h>
#include <stdio.h>

int main(void)
{
    static const D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_12_0,
                                               D3D_FEATURE_LEVEL_12_1, D3D_FEATURE_LEVEL_12_2};
    static const char *names[] = {"11_0", "11_1", "12_0", "12_1", "12_2"};
    ID3D12Device *dev = NULL;
    int n = sizeof(levels) / sizeof(levels[0]), i;
    for (i = 0; i < n; ++i) {
        ID3D12Device *d = NULL;
        HRESULT hr = D3D12CreateDevice(NULL, levels[i], &IID_ID3D12Device, (void **)&d);
        printf("create_%s=%08lX\n", names[i], (unsigned long)hr);
        if (SUCCEEDED(hr)) {
            if (dev) ID3D12Device_Release(dev);
            dev = d;
        }
    }
    if (!dev) { printf("RESULT bad\n"); return 1; }
    D3D12_FEATURE_DATA_FEATURE_LEVELS fl = {(UINT)n, levels, D3D_FEATURE_LEVEL_11_0};
    HRESULT hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_FEATURE_LEVELS, &fl, sizeof(fl));
    printf("max_feature_level=%s%04X\n", SUCCEEDED(hr) ? "" : "failed:", SUCCEEDED(hr) ? (unsigned)fl.MaxSupportedFeatureLevel : (unsigned)hr);
    /* 着色器模型：从最高的问起，不支持的会被改小或者失败（文档「D3D12_FEATURE_DATA_SHADER_MODEL」） */
    D3D12_FEATURE_DATA_SHADER_MODEL sm = {D3D_HIGHEST_SHADER_MODEL};
    hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_SHADER_MODEL, &sm, sizeof(sm));
    for (D3D_SHADER_MODEL m = D3D_HIGHEST_SHADER_MODEL; FAILED(hr) && m > D3D_SHADER_MODEL_5_1; ) {
        m = m == D3D_SHADER_MODEL_6_0 ? D3D_SHADER_MODEL_5_1 : (D3D_SHADER_MODEL)(m - 1);
        sm.HighestShaderModel = m;
        hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_SHADER_MODEL, &sm, sizeof(sm));
    }
    printf("highest_shader_model=%s%X\n", SUCCEEDED(hr) ? "" : "failed:", SUCCEEDED(hr) ? (unsigned)sm.HighestShaderModel : (unsigned)hr);
    D3D12_FEATURE_DATA_D3D12_OPTIONS o;
    ZeroMemory(&o, sizeof(o));
    hr = ID3D12Device_CheckFeatureSupport(dev, D3D12_FEATURE_D3D12_OPTIONS, &o, sizeof(o));
    printf("resource_binding_tier=%s%u tiled_resources_tier=%u\n", SUCCEEDED(hr) ? "" : "failed:", (unsigned)o.ResourceBindingTier,
           (unsigned)o.TiledResourcesTier);
    ID3D12Device_Release(dev);
    printf("RESULT ok\n");
    return 0;
}
