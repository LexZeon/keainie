// SPDX-License-Identifier: MIT
// Learn「Built-in Effects」「ID2D1Properties」「D2D1_PROPERTY」。只问登记和刚创建时的属性。
// gcc -O2 -static d2dprops.c -o d2dprops.exe -ld2d1 -ld3d11 -ldxguid -lole32
#include "d2dprobe.h"

#define FX(x) {#x,&CLSID_D2D1##x}
static const struct { const char *name; const CLSID *id; } effects[] = {
    FX(2DAffineTransform), FX(3DPerspectiveTransform), FX(3DTransform), FX(ArithmeticComposite),
    FX(Atlas), FX(BitmapSource), FX(Blend), FX(Border), FX(Brightness), FX(ColorManagement),
    FX(ColorMatrix), FX(Composite), FX(ConvolveMatrix), FX(Crop), FX(DirectionalBlur),
    FX(DiscreteTransfer), FX(DisplacementMap), FX(DistantDiffuse), FX(DistantSpecular),
    FX(DpiCompensation), FX(Flood), FX(GammaTransfer), FX(GaussianBlur), FX(Scale),
    FX(Histogram), FX(HueRotation), FX(LinearTransfer), FX(LuminanceToAlpha),
    FX(Morphology), FX(OpacityMetadata), FX(PointDiffuse), FX(PointSpecular),
    FX(Premultiply), FX(Saturation), FX(Shadow), FX(SpotDiffuse), FX(SpotSpecular),
    FX(TableTransfer), FX(Tile), FX(Turbulence), FX(UnPremultiply),
    FX(YCbCr),
    FX(Contrast), FX(RgbToHue), FX(HueToRgb), FX(ChromaKey), FX(Emboss), FX(Exposure),
    FX(Grayscale), FX(Invert), FX(Posterize), FX(Sepia), FX(Sharpen), FX(Straighten),
    FX(TemperatureTint), FX(Vignette), FX(EdgeDetection), FX(HighlightsShadows),
    FX(LookupTable3D), FX(Opacity), FX(AlphaMask), FX(CrossFade), FX(Tint),
    FX(WhiteLevelAdjustment), FX(HdrToneMap)
};

static void string(const WCHAR *s) {
    char buf[4096];
    if (!WideCharToMultiByte(CP_UTF8,0,s,-1,buf,sizeof buf,NULL,NULL)) return;
    for (char *p=buf; *p; p++) putchar(strchr("\t\r\n",*p) ? ' ' : *p);
}

static void metadata(ID2D1Effect *p, UINT key, BOOL show) {
    UINT size = CALL(p,GetValueSize,key);
    WCHAR buf[4096] = {0};
    HRESULT hr = size > sizeof buf ? E_OUTOFMEMORY :
        CALL(p,GetValue,key,D2D1_PROPERTY_TYPE_STRING,(BYTE *)buf,size);
    printf(" %u/",size);
    if (FAILED(hr)) printf("hr=%08lx",hr);
    else {
        buf[ARRAYSIZE(buf)-1] = 0;
        printf("%u",(UINT)wcslen(buf));
        if (show) { putchar('='); string(buf); }
    }
}

static void number(ID2D1Effect *p, UINT key) {
    UINT v = 0;
    HRESULT hr = CALL(p,GetValue,key,D2D1_PROPERTY_TYPE_UINT32,(BYTE *)&v,sizeof v);
    if (FAILED(hr)) printf(" hr=%08lx",hr);
    else printf(" %u",v);
}

static void name_of(ID2D1Effect *p, UINT i) {
    WCHAR name[512] = {0};
    HRESULT hr = CALL(p,GetPropertyName,i,name,ARRAYSIZE(name));
    if (FAILED(hr)) printf("hr=%08lx",hr);
    else string(name);
}

// 「D2D1_SUBPROPERTY」：枚举项在 Fields 的子属性里。名字和 Index 分开问，不假定连续。
static void fields(const char *name, ID2D1Effect *p, UINT i) {
    ID2D1Properties *sub = NULL, *array = NULL;
    HRESULT hr = CALL(p,GetSubProperties,i,&sub);
    ID2D1Effect *s = (ID2D1Effect *)sub;
    if (s) hr = CALL(s,GetSubProperties,D2D1_SUBPROPERTY_FIELDS,&array);
    ID2D1Effect *a = (ID2D1Effect *)array;
    UINT n = a ? CALL(a,GetPropertyCount) : 0;
    printf("%s/%u/fields\t%08lx %u\n",name,i,hr,n);
    for (UINT j=0; j<n; j++) {
        ID2D1Properties *entry = NULL;
        printf("%s/%u/fields/%u\t",name,i,j);
        name_of(a,j);
        if (CALL(a,GetType,j)==D2D1_PROPERTY_TYPE_STRING) metadata(a,j,TRUE);
        if (SUCCEEDED(CALL(a,GetSubProperties,j,&entry)) && entry) {
            number((ID2D1Effect *)entry,D2D1_SUBPROPERTY_INDEX);
            metadata((ID2D1Effect *)entry,D2D1_SUBPROPERTY_DISPLAYNAME,TRUE);
        }
        puts("");
        DROP(entry);
    }
    DROP(array);
    DROP(sub);
}

static void describe(const char *name, ID2D1Effect *p, BOOL instance) {
    number(p,D2D1_PROPERTY_MIN_INPUTS);
    number(p,D2D1_PROPERTY_MAX_INPUTS);
    metadata(p,D2D1_PROPERTY_DISPLAYNAME,TRUE);
    metadata(p,D2D1_PROPERTY_CATEGORY,TRUE);
    metadata(p,D2D1_PROPERTY_AUTHOR,FALSE);
    metadata(p,D2D1_PROPERTY_DESCRIPTION,FALSE);
    UINT n = CALL(p,GetPropertyCount);
    printf(" %u\n",n);
    for (UINT i=0; i<n; i++) {
        // 工厂给的是声明，默认值向子属性 Default 要。实例直接读当前值。
        ID2D1Properties *sub = NULL;
        HRESULT hr = instance ? S_OK : CALL(p,GetSubProperties,i,&sub);
        ID2D1Effect *source = instance ? p : (ID2D1Effect *)sub;
        UINT key = instance ? i : D2D1_SUBPROPERTY_DEFAULT;
        UINT size = source ? CALL(source,GetValueSize,key) : 0;
        D2D1_PROPERTY_TYPE type = CALL(p,GetType,i);
        printf("%s/%u\t",name,i);
        name_of(p,i);
        BYTE *b = calloc(1,size ? size : 1);
        if (source && b) hr = CALL(source,GetValue,key,type,b,size);
        else if (source) hr = E_OUTOFMEMORY;
        printf(" %u %u %08lx ",(UINT)type,size,hr);
        if (source && b && SUCCEEDED(hr)) {
            // 接口指针只报空或非空，不能把进程地址当默认值。
            if ((type==D2D1_PROPERTY_TYPE_IUNKNOWN || type==D2D1_PROPERTY_TYPE_COLOR_CONTEXT)
                && size==sizeof(void *)) {
                IUnknown *obj;
                memcpy(&obj,b,sizeof obj);
                printf("%02x",obj!=NULL);
                DROP(obj);
            } else for (UINT j=0; j<size; j++) printf("%02x",b[j]);
        }
        puts("");
        free(b);
        DROP(sub);
        if (type==D2D1_PROPERTY_TYPE_ENUM) fields(name,p,i);
    }
}

// GetValue、SetValue 没承诺接受空地址。按 CreateProcessW 隔开两次试验，
// 让父进程分别记 HRESULT 或未处理异常的退出码。子进程不输出。
static void null_test(BOOL set) {
    WCHAR exe[32768], cmd[] = L"probe get";
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    si.cb = sizeof si;
    if (set) cmd[6] = 's';
    DWORD code = 0;
    if (!GetModuleFileNameW(NULL,exe,ARRAYSIZE(exe)) ||
        !CreateProcessW(exe,cmd,NULL,NULL,FALSE,CREATE_NO_WINDOW,NULL,NULL,&si,&pi)) {
        printf("null/%s\terror=%lu\n",set?"set":"get",GetLastError());
        return;
    }
    DWORD wait = WaitForSingleObject(pi.hProcess,10000);
    GetExitCodeProcess(pi.hProcess,&code);
    printf("null/%s\t%08lx %08lx\n",set?"set":"get",wait,code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

static void errors(void) {
    ID2D1Effect *e = NULL;
    HRESULT hr = CALL(dc,CreateEffect,&CLSID_D2D1GaussianBlur,&e);
    if (FAILED(hr) || !e) return;
    const UINT index[] = {CALL(e,GetPropertyCount),0,0,0};
    const UINT size[] = {4,3,5,0};
    for (UINT j=0; j<ARRAYSIZE(size); j++) {
        BYTE b[8] = {0};
        hr = CALL(e,GetValue,index[j],D2D1_PROPERTY_TYPE_FLOAT,b,size[j]);
        HRESULT set = CALL(e,SetValue,index[j],D2D1_PROPERTY_TYPE_FLOAT,b,size[j]);
        printf("invalid/%u/%u\t%08lx %08lx\n",index[j],size[j],hr,set);
    }
    DROP(e);
    null_test(FALSE);
    null_test(TRUE);
}

int main(int argc, char **argv) {
    if (argc==2) {
        freopen("NUL","w",stdout);
        ID2D1Effect *e = NULL;
        if (!start()) return E_FAIL;
        HRESULT hr = CALL(dc,CreateEffect,&CLSID_D2D1GaussianBlur,&e);
        if (FAILED(hr) || !e) return hr;
        return argv[1][0]=='s' ? CALL(e,SetValue,0,D2D1_PROPERTY_TYPE_FLOAT,NULL,4)
                               : CALL(e,GetValue,0,D2D1_PROPERTY_TYPE_FLOAT,NULL,4);
    }
    start();
    if (!factory) return finish();
    UINT got = 0, total = 0;
    HRESULT hr = CALL(factory,GetRegisteredEffects,NULL,0,&got,&total);
    printf("registered\t%08lx %u %u\n",hr,got,total);
    // Learn「GetRegisteredEffects」：总数多于头文件里列出的数时，补问差集。
    if (total > ARRAYSIZE(effects) && total <= 1024) {
        CLSID *ids = calloc(total,sizeof *ids);
        if (ids && SUCCEEDED(CALL(factory,GetRegisteredEffects,ids,total,&got,NULL))) {
            for (UINT j=0; j<got; j++) {
                UINT i=0;
                while (i<ARRAYSIZE(effects) && !IsEqualGUID(&ids[j],effects[i].id)) i++;
                if (i<ARRAYSIZE(effects)) continue;
                WCHAR guid[40];
                char label[512];
                if (!StringFromGUID2(&ids[j],guid,ARRAYSIZE(guid))) continue;
                snprintf(label,sizeof label,"extra/%ls",guid);
                ID2D1Effect *e=NULL;
                ID2D1Properties *decl=NULL;
                HRESULT result = dc ? CALL(dc,CreateEffect,&ids[j],&e) : E_FAIL;
                printf("%s\t%08lx",label,result);
                if (e) {
                    printf(" %u",CALL(e,GetInputCount));
                    describe(label,e,TRUE);
                } else if (SUCCEEDED(CALL(factory,GetEffectProperties,&ids[j],&decl)))
                    describe(label,(ID2D1Effect *)decl,FALSE);
                else puts("");
                DROP(decl);
                DROP(e);
            }
        }
        free(ids);
    }
    // 旧题只记作者的长度。这一行另问实际文字，原来的题名和格式不动。
    ID2D1Properties *author=NULL;
    if (SUCCEEDED(CALL(factory,GetEffectProperties,&CLSID_D2D1GaussianBlur,&author))) {
        printf("author\t");
        metadata((ID2D1Effect *)author,D2D1_PROPERTY_AUTHOR,TRUE);
        puts("");
        DROP(author);
    }
    const GUID unknown = {0x18029b73,0xf136,0x449e,{0x81,0x32,0x61,0x71,0xab,0x15,0x29,0x74}};
    ID2D1Properties *props = NULL;
    printf("unknown/properties\t%08lx\n",CALL(factory,GetEffectProperties,&unknown,&props));
    DROP(props);
    if (dc) {
        ID2D1Effect *e = NULL;
        printf("unknown/create\t%08lx\n",CALL(dc,CreateEffect,&unknown,&e));
        DROP(e);
    }
    for (UINT i=0; i<ARRAYSIZE(effects); i++) {
        ID2D1Effect *e = NULL;
        props = NULL;
        hr = dc ? CALL(dc,CreateEffect,effects[i].id,&e) : E_FAIL;
        printf("%s\t",effects[i].name);
        if (dc) printf("%08lx",hr);
        else printf("no-device");
        HRESULT declaration = CALL(factory,GetEffectProperties,effects[i].id,&props);
        if (e) {
            printf(" %u",CALL(e,GetInputCount));
            describe(effects[i].name,e,TRUE);
            printf("%s/factory\t%08lx",effects[i].name,declaration);
            if (props) {
                ID2D1Effect *p = (ID2D1Effect *)props;
                metadata(p,D2D1_PROPERTY_DISPLAYNAME,TRUE);
                metadata(p,D2D1_PROPERTY_CATEGORY,TRUE);
                metadata(p,D2D1_PROPERTY_AUTHOR,FALSE);
                metadata(p,D2D1_PROPERTY_DESCRIPTION,FALSE);
            }
            puts("");
        } else {
            printf(" factory=%08lx",declaration);
            if (props) describe(effects[i].name,(ID2D1Effect *)props,FALSE);
            else puts("");
        }
        DROP(props);
        DROP(e);
    }
    if (dc) errors();
    return finish();
}
