// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 IFileOperationProgressSink::PreDeleteItem。回调又要求执行时，外层还在用同一批项目。
// 同 trash-confirm.c，抽出实际入口，计数代替删除和释放。
#include <stdio.h>
typedef int HRESULT, BOOL, LONG, DWORD, HWND, IFileOperation;
struct list { int empty; };
enum { FALSE, TRUE, E_UNEXPECTED };
#define WINAPI
#define TRACE(...)
#define impl_from_IFileOperation(p) ((struct file_operation *)(p))
#define list_empty(p) ((p)->empty)
static int calls, releases;
struct file_operation;
static HRESULT perform_file_operations(struct file_operation *op);
static void free_file_operation_ops(struct file_operation *op) { ++releases; }
#include "trash-perform.inc"

static HRESULT perform_file_operations(struct file_operation *op)
{
    if (++calls == 1) file_operation_PerformOperations(&op->IFileOperation_iface);
    return 0;
}

int main(void)
{
    struct file_operation op = {0};
    file_operation_PerformOperations(&op.IFileOperation_iface);
    printf("perform=%d free=%d\n", calls, releases);
    return calls != 1 || releases != 1;
}
