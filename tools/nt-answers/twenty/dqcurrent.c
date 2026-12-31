/* SPDX-License-Identifier: LGPL-2.1-or-later */
/* coremessaging.dll 的 GetDispatcherQueueForCurrentThread、CreateDispatcherQueueForCurrentThread：没有文档，WinUI 3 和 Win32 的背景材质都要。
 * 出处：微软文档 CreateDispatcherQueueController、DispatcherQueue.GetForCurrentThread。 */
#include <stdio.h>
#include <windows.h>

typedef struct { DWORD size; int thread; int apartment; } options;
typedef HRESULT (WINAPI *make)(options, IUnknown **);
typedef HRESULT (WINAPI *get)(IUnknown **);
typedef struct { HRESULT (WINAPI *QueryInterface)(void *, const GUID *, void **); ULONG (WINAPI *AddRef)(void *); ULONG (WINAPI *Release)(void *);
    void *inspectable[3]; HRESULT (WINAPI *get_DispatcherQueue)(void *, IUnknown **); } controller;
static const GUID IID_Queue = {0x603e88e4,0xa338,0x4ffe,{0xa4,0x57,0xa5,0xcf,0xb9,0xce,0xb8,0x99}};

int main(void)
{
    HMODULE lib = LoadLibraryA("coremessaging.dll");
    get mine = (get)(void *)GetProcAddress(lib, "GetDispatcherQueueForCurrentThread");
    get fresh = (get)(void *)GetProcAddress(lib, "CreateDispatcherQueueForCurrentThread");
    make create = (make)(void *)GetProcAddress(lib, "CreateDispatcherQueueController");
    options o = { sizeof(o), 2, 0 };
    IUnknown *q = (IUnknown *)(ULONG_PTR)4, *c = NULL, *own = NULL, *again = NULL, *as = NULL;
    HRESULT hr;

    printf("there %d %d %d\n", mine != NULL, fresh != NULL, create != NULL);
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    if (!mine) return 1;
    hr = mine(&q);
    printf("none yet %08lx %d\n", (unsigned long)hr, q == NULL ? 0 : q == (IUnknown *)(ULONG_PTR)4 ? 4 : 1);
    hr = create(o, &c);
    printf("controller %08lx %d\n", (unsigned long)hr, c != NULL);
    if (!c) return 1;
    q = NULL;
    hr = mine(&q);
    printf("now %08lx %d\n", (unsigned long)hr, q != NULL);
    (*(controller **)c)->get_DispatcherQueue(c, &own);
    mine(&again);
    printf("the controller's own %d, the same twice %d\n", own == q, again == q);
    if (q)
    {
        hr = q->lpVtbl->QueryInterface(q, &IID_Queue, (void **)&as);
        printf("a queue %08lx, itself %d\n", (unsigned long)hr, as == q);
    }
    if (fresh)
    {
        IUnknown *more = (IUnknown *)(ULONG_PTR)4;
        hr = fresh(&more);
        printf("another one here %08lx %d\n", (unsigned long)hr, more == NULL ? 0 : more == (IUnknown *)(ULONG_PTR)4 ? 4 : more == q ? 2 : 1);
    }
    return 0;
}
