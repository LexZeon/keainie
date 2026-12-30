// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 IFileOperation::Advise、Unadvise。收到 PreDeleteItem 就退订，下一次不再接收。
#include <stdio.h>
#include <stdlib.h>
#include <wine/list.h>
typedef int IFileOperation, IFileOperationProgressSink, LONG, HWND, HRESULT, BOOL;
typedef unsigned DWORD;
struct copy_engine_operation { IFileOperationProgressSink *sink; };
enum { FALSE, TRUE, S_OK=0, E_INVALIDARG=-1, E_OUTOFMEMORY=-2 };
#define FAILED(hr) ((hr)<0)
#define TRACE(...)
#define WARN(...)
#define WINAPI
#define impl_from_IFileOperation(p) ((struct file_operation *)(p))
#define IFileOperationProgressSink_AddRef(p) (++*(p))
#define IFileOperationProgressSink_Release(p) (--*(p))
#include "trash-sink.inc"

static int calls;
static HRESULT stop(IFileOperationProgressSink *sink, struct file_operation *op,
                    struct copy_engine_operation *item, void *cookie)
{
    ++calls;
    return file_operation_Unadvise(&op->IFileOperation_iface, *(DWORD *)cookie);
}
int main(void)
{
    struct file_operation op={0};
    struct copy_engine_operation item={0};
    DWORD cookie=0;
    int refs=1;
    list_init(&op.sinks);
    if (file_operation_Advise(&op.IFileOperation_iface,&refs,&cookie)) return 2;
    file_operation_notify(&op,&item,FALSE,&cookie,stop);
    file_operation_notify(&op,&item,FALSE,&cookie,stop);
    printf("cookie=%u calls=%d refs=%d\n",cookie,calls,refs);
    return !cookie || calls!=1 || refs!=1;
}
