// SPDX-License-Identifier: MIT
// B151 第二轮。按 Learn 各内建效果的属性表和 d2dprops 的序号，分别问默认值和非默认值。
// 沿用 d2ddraw 的图、偏移、两种目标和输出格式，避免给原来的答案增加缺行。
#define main original_draw_probe
#include "d2ddraw.c"
#undef main

static void more(void) {
    CASE(GaussianBlur,1,3) F(0,3); U(1,k); DONE
    CASE(Shadow,1,3) F(0,3); U(2,k); DONE
    CASE(Brightness,1,4)
        if (k&1) F(0,0.875f,1);
        if (k&2) F(1,0.125f,0);
    DONE
    CASE(Contrast,1,3) F(0,0.5f*((int)k-1)); DONE
    CASE(HighlightsShadows,1,4)
        if (k) F(k-1,0.5f);
    DONE
    CASE(3DTransform,1,2)
        if (k) F(2,1,0,0,0.01f, 0,1,0,0, 0,0,1,0, 3,2,0,1);
    DONE
    CASE(3DPerspectiveTransform,1,4)
        F(6,16,16,0);
        if (k) F(7,k==1?30:0,k==2?30:0,k==3?30:0);
    DONE
    CASE(DpiCompensation,1,2) F(2,96,96*(1+k)); DONE
    CASE(ColorManagement,1,3)
        if (k) {
            for (UINT j=0;j<2;++j) {
                ID2D1ColorContext *ctx=NULL;
                D2D1_COLOR_SPACE space=(j==0)==(k==1)?D2D1_COLOR_SPACE_SRGB:D2D1_COLOR_SPACE_SCRGB;
                HRESULT hr=CALL(dc,CreateColorContext,space,NULL,0,&ctx);
                printf("%s/context%u\t%08lx\n",key,j,hr);
                if (ctx) { set(e,2*j,&ctx,sizeof ctx); DROP(ctx); }
            }
        }
    DONE
    CASE(LuminanceToAlpha,1,1) DONE
    CASE(CrossFade,2,3) F(0,k*.5f); DONE
    CASE(Tint,1,2) F(0,0.25f,0.5f,0.75f,0.5f); U(1,k); DONE
    CASE(WhiteLevelAdjustment,1,2) F(0,80*(1+k)); DONE
    CASE(RgbToHue,1,2) U(0,k); DONE
    CASE(HueToRgb,1,2) U(0,k); DONE
    CASE(SpotDiffuse,1,1) F(0,16,16,30); F(1,16,16,0); F(3,30); DONE
    CASE(SpotSpecular,1,1) F(0,16,16,30); F(1,16,16,0); F(3,30); DONE
    CASE(ChromaKey,1,2) F(0,0.5f,0.5f,0.5f); F(1,0.25f); U(3,k); DONE
    CASE(Posterize,1,1) DONE
    CASE(Sepia,1,1) DONE
    CASE(Sharpen,1,1) F(0,1); DONE
    CASE(Atlas,1,1) F(0,3,4,24,28); DONE
    CASE(Emboss,1,1) DONE
    CASE(EdgeDetection,1,1) DONE
    CASE(Straighten,1,1) F(0,15); DONE
    CASE(TemperatureTint,1,1) F(0,0.5f); DONE
    CASE(Vignette,1,1) DONE
    CASE(HdrToneMap,1,1) DONE
    CASE(Turbulence,0,4) F(1,32,32); F(2,0.1f,0.2f); U(3,1); U(4,k/2?17:0); U(5,k%2); DONE
}

int main(void) {
    if (start()) for (UINT k=0;k<2;++k) {
        format=k?"rgba16f":"bgra8";
        if (surfaces(format,k?DXGI_FORMAT_R16G16B16A16_FLOAT:DXGI_FORMAT_B8G8R8A8_UNORM)) more();
        cleanup();
    }
    return finish();
}
