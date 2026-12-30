// SPDX-License-Identifier: MIT
// Learn「ID2D1Properties」「D2D1_SUBPROPERTY」和各内建效果的属性表。
// d2dprops 已问默认值和错误长度。这里问上下限、越界和写失败后的值，不画图。
#define main props_main
#include "d2dprops.c"
#undef main
#include <math.h>

static void read_value(ID2D1Effect *p, UINT i, D2D1_PROPERTY_TYPE type) {
    BYTE b[80]={0};
    UINT n=CALL(p,GetValueSize,i);
    HRESULT hr=n>sizeof b ? E_OUTOFMEMORY : CALL(p,GetValue,i,type,b,n);
    printf(" %08lx/%u",hr,n);
    if (SUCCEEDED(hr)) for (UINT j=0;j<n;j++) printf("%02x",b[j]);
}

static void limits(const char *name, ID2D1Effect *p, UINT i) {
    ID2D1Properties *sub=NULL;
    HRESULT hr=CALL(p,GetSubProperties,i,&sub);
    printf("%s/%u/limits\t%08lx",name,i,hr);
    if (sub) {
        ID2D1Effect *s=(ID2D1Effect *)sub;
        read_value(s,D2D1_SUBPROPERTY_MIN,D2D1_PROPERTY_TYPE_UNKNOWN);
        read_value(s,D2D1_SUBPROPERTY_MAX,D2D1_PROPERTY_TYPE_UNKNOWN);
        DROP(sub);
    }
    puts("");
}

// 每次从新建实例写一次，按原类型读回，避免上题的钳位或状态影响下一题。
static void trial(const char *name, const CLSID *id, UINT i, D2D1_PROPERTY_TYPE type,
                  const char *tag, const void *data, UINT n) {
    ID2D1Effect *e=NULL;
    HRESULT hr=CALL(dc,CreateEffect,id,&e);
    printf("%s/%u/%s/",name,i,tag);
    for (UINT j=0;j<n;j++) printf("%02x",((const BYTE *)data)[j]);
    printf("\t%08lx",hr);
    if (e) {
        hr=CALL(e,SetValue,i,type,(const BYTE *)data,n);
        printf(" %08lx",hr);
        read_value(e,i,CALL(e,GetType,i));
        DROP(e);
    }
    puts("");
}

static void probe(const char *name, const CLSID *id) {
    static const float f[]={-251,-2,-1,-.001f,0,.5f,1,1.001f,2,2.001f,10,250,250.001f,
                            INFINITY,-INFINITY,NAN};
    static const UINT u[]={0,1,2,3,4,5,6,7,25,26,99,100,255,256,257,1024,1025};
    ID2D1Effect *p=NULL;
    HRESULT hr=CALL(dc,CreateEffect,id,&p);
    printf("%s/create\t%08lx\n",name,hr);
    if (!p) return;
    for (UINT i=0;i<CALL(p,GetPropertyCount);i++) {
        D2D1_PROPERTY_TYPE type=CALL(p,GetType,i);
        if (type==D2D1_PROPERTY_TYPE_FLOAT) {
            limits(name,p,i);
            for (UINT j=0;j<ARRAYSIZE(f);j++) trial(name,id,i,type,"float",f+j,4);
            trial(name,id,i,D2D1_PROPERTY_TYPE_UINT32,"wrong",u+1,4);
        } else if (type==D2D1_PROPERTY_TYPE_ENUM || type==D2D1_PROPERTY_TYPE_UINT32) {
            limits(name,p,i);
            for (UINT j=0;j<ARRAYSIZE(u);j++) trial(name,id,i,type,"uint",u+j,4);
            if (type==D2D1_PROPERTY_TYPE_ENUM)
                trial(name,id,i,type,"uint",&(UINT){UINT_MAX},4);
            trial(name,id,i,D2D1_PROPERTY_TYPE_UNKNOWN,"unknown",u+1,4);
            trial(name,id,i,D2D1_PROPERTY_TYPE_FLOAT,"wrong",f+4,4);
        } else if (type==D2D1_PROPERTY_TYPE_VECTOR2 && IsEqualGUID(id,&CLSID_D2D1Brightness)) {
            limits(name,p,i);
            for (UINT j=0;j<ARRAYSIZE(f);j++) {
                trial(name,id,i,type,"x",(float[]){f[j],.5f},8);
                trial(name,id,i,type,"y",(float[]){.5f,f[j]},8);
            }
        }
    }
    DROP(p);
}

int main(void) {
    // 第 66 项的 CLSID 来自 d2dprops/extra。
    static const CLSID kernel={0x58eb6e2a,0xd779,0x4b7d,{0xad,0x39,0x6f,0x5a,0x9f,0xc9,0xd2,0x88}};
    if (start()) {
        for (UINT i=0;i<ARRAYSIZE(effects);i++) probe(effects[i].name,effects[i].id);
        probe("DirectionalBlurKernel",&kernel);
    }
    return finish();
}
