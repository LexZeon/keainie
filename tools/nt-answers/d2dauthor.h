// SPDX-License-Identifier: MIT
// Learn「Custom effects」及下列接口页。MinGW 的 C 版只有前置声明，
// 按公开的 COM 方法顺序只补题里用到的部分。未调用的方法只占位。
#pragma once
#include <d2d1effectauthor.h>

typedef ID2D1EffectContext Context;
typedef ID2D1TransformGraph Graph;
typedef ID2D1TransformNode Node;
typedef ID2D1EffectImpl Impl;
typedef ID2D1ResourceTexture Texture;
typedef ID2D1VertexBuffer Vertices;
typedef ID2D1DrawInfo Info;
typedef void (WINAPI *Unused)(void);

struct ContextMethods {
    IUnknownVtbl base;
    Unused dpi;
    HRESULT (WINAPI *CreateEffect)(Context *,REFCLSID,ID2D1Effect **);
    Unused level;
    HRESULT (WINAPI *CreateTransformNodeFromEffect)(Context *,ID2D1Effect *,Node **);
    HRESULT (WINAPI *CreateBlendTransform)(Context *,UINT,const D2D1_BLEND_DESCRIPTION *,ID2D1BlendTransform **);
    HRESULT (WINAPI *CreateBorderTransform)(Context *,D2D1_EXTEND_MODE,D2D1_EXTEND_MODE,ID2D1BorderTransform **);
    HRESULT (WINAPI *CreateOffsetTransform)(Context *,D2D1_POINT_2L,ID2D1OffsetTransform **);
    HRESULT (WINAPI *CreateBoundsAdjustmentTransform)(Context *,const D2D1_RECT_L *,ID2D1BoundsAdjustmentTransform **);
    HRESULT (WINAPI *LoadPixelShader)(Context *,REFGUID,const BYTE *,UINT);
    HRESULT (WINAPI *LoadVertexShader)(Context *,REFGUID,const BYTE *,UINT);
    HRESULT (WINAPI *LoadComputeShader)(Context *,REFGUID,const BYTE *,UINT);
    Unused loaded;
    HRESULT (WINAPI *CreateResourceTexture)(Context *,const GUID *,const D2D1_RESOURCE_TEXTURE_PROPERTIES *,
                                             const BYTE *,const UINT *,UINT,Texture **);
    Unused find;
    HRESULT (WINAPI *CreateVertexBuffer)(Context *,const D2D1_VERTEX_BUFFER_PROPERTIES *,const GUID *,
                                          const D2D1_CUSTOM_VERTEX_BUFFER_PROPERTIES *,Vertices **);
};
struct ID2D1EffectContext { const struct ContextMethods *lpVtbl; };

struct NodeMethods {
    IUnknownVtbl base;
    UINT (WINAPI *GetInputCount)(Node *);
};
struct ID2D1TransformNode { const struct NodeMethods *lpVtbl; };

struct GraphMethods {
    IUnknownVtbl base;
    UINT (WINAPI *GetInputCount)(Graph *);
    HRESULT (WINAPI *SetSingleTransformNode)(Graph *,Node *);
    HRESULT (WINAPI *AddNode)(Graph *,Node *);
    HRESULT (WINAPI *RemoveNode)(Graph *,Node *);
    HRESULT (WINAPI *SetOutputNode)(Graph *,Node *);
    HRESULT (WINAPI *ConnectNode)(Graph *,Node *,Node *,UINT);
    HRESULT (WINAPI *ConnectToEffectInput)(Graph *,UINT,Node *,UINT);
    void (WINAPI *Clear)(Graph *);
    HRESULT (WINAPI *SetPassthroughGraph)(Graph *,UINT);
};
struct ID2D1TransformGraph { const struct GraphMethods *lpVtbl; };

// ID2D1DrawInfo 和 ID2D1ComputeInfo 都从 ID2D1RenderInfo 派生。
#define RENDER_METHODS     IUnknownVtbl base;     HRESULT (WINAPI *SetInputDescription)(Info *,UINT,D2D1_INPUT_DESCRIPTION);     HRESULT (WINAPI *SetOutputBuffer)(Info *,D2D1_BUFFER_PRECISION,D2D1_CHANNEL_DEPTH);     void (WINAPI *SetCached)(Info *,BOOL);     Unused hint
struct DrawMethods {
    RENDER_METHODS;
    HRESULT (WINAPI *SetPixelShaderConstantBuffer)(Info *,const BYTE *,UINT);
    HRESULT (WINAPI *SetResourceTexture)(Info *,UINT,Texture *);
    Unused vertexConstants;
    HRESULT (WINAPI *SetPixelShader)(Info *,REFGUID,D2D1_PIXEL_OPTIONS);
    HRESULT (WINAPI *SetVertexProcessing)(Info *,Vertices *,D2D1_VERTEX_OPTIONS,
                                           const D2D1_BLEND_DESCRIPTION *,const D2D1_VERTEX_RANGE *,const GUID *);
};
struct ID2D1DrawInfo { const struct DrawMethods *lpVtbl; };
typedef struct ComputeInfo ComputeInfo;
struct ComputeMethods {
    RENDER_METHODS;
    Unused constants;
    HRESULT (WINAPI *SetComputeShader)(ComputeInfo *,REFGUID);
};
struct ComputeInfo { const struct ComputeMethods *lpVtbl; };

// ID2D1ComputeTransform 在这套 MinGW 里缺声明。接口编号待真机 QueryInterface 核对。
static const GUID compute_iid = {0x0d85573c,0x01e3,0x4f7d,{0xbf,0xd9,0x0d,0x60,0x60,0x8b,0xf3,0xc3}};
typedef struct Transform Transform;
struct TransformMethods {
    IUnknownVtbl base;
    UINT (WINAPI *GetInputCount)(Transform *);
    HRESULT (WINAPI *MapOutputRectToInputRects)(Transform *,const D2D1_RECT_L *,D2D1_RECT_L *,UINT);
    HRESULT (WINAPI *MapInputRectsToOutputRect)(Transform *,const D2D1_RECT_L *,const D2D1_RECT_L *,
                                                 UINT,D2D1_RECT_L *,D2D1_RECT_L *);
    HRESULT (WINAPI *MapInvalidRect)(Transform *,UINT,D2D1_RECT_L,D2D1_RECT_L *);
    HRESULT (WINAPI *SetInfo)(Transform *,Info *);
    HRESULT (WINAPI *CalculateThreadgroups)(Transform *,const D2D1_RECT_L *,UINT *,UINT *,UINT *);
};
