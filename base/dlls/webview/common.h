// SPDX-License-Identifier: LGPL-2.1-or-later
// WebView2.idl（同目录 LICENSE.txt）。双指针、按值的 Token、Color 不能和机器字混用。
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <stdint.h>
#include <stdio.h>
#include <math.h>
#include "wire.h"

typedef struct Obj Obj;
typedef struct Handler Handler;
typedef struct { INT64 value; } Token;
typedef struct { BYTE a,r,g,b; } Color;
typedef struct { UINT32 fields[6]; } KeyStatus;
#define UNKNOWN HRESULT (WINAPI *QueryInterface)(Obj*, REFIID, void**); \
    ULONG (WINAPI *AddRef)(Obj*); ULONG (WINAPI *Release)(Obj*)
typedef struct {
    HRESULT (WINAPI *QueryInterface)(Handler*, REFIID, void**);
    ULONG (WINAPI *AddRef)(Handler*);
    ULONG (WINAPI *Release)(Handler*);
    union {
        HRESULT (WINAPI *printed)(Handler*, HRESULT, BOOL);
        HRESULT (WINAPI *preview)(Handler*, HRESULT);
        HRESULT (WINAPI *event)(Handler*, Obj*, Obj*);
        HRESULT (WINAPI *complete)(Handler*, HRESULT, const void*);
    };
} HandlerTable;
struct Handler { const HandlerTable *v; };
#include "abi.h"
