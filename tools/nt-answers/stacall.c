/* SPDX-License-Identifier: MIT
 * 同一个进程里两个 STA（以及 STA 和 MTA）之间传接口、来回调。文档「CoMarshalInterThreadInterfaceInStream」
 * 「In-Process Server Threading Issues」。线程号不印，只印答案和是不是在主人的线程上做的。 */
#define COBJMACROS
#include <windows.h>
#include <objidl.h>
#include <stdio.h>

static DWORD home;      /* 对象的主人 */
static LONG on_home, elsewhere;

static HRESULT WINAPI persist_query(IPersist *me, REFIID id, void **out)
{
    if (IsEqualGUID(id, &IID_IUnknown) || IsEqualGUID(id, &IID_IPersist)) { *out = me; return S_OK; }
    *out = NULL;
    return E_NOINTERFACE;
}
static ULONG WINAPI persist_ref(IPersist *me) { (void)me; return 2; }
static HRESULT WINAPI class_id(IPersist *me, CLSID *out)
{
    (void)me;
    InterlockedIncrement(GetCurrentThreadId() == home ? &on_home : &elsewhere);
    memset(out, 0x5a, sizeof *out);
    return S_OK;
}
static IPersistVtbl table = { persist_query, persist_ref, persist_ref, class_id };
static IPersist object = { &table };

struct job { IStream *stream; DWORD model; HRESULT init, get, call; BOOL same, right; };

static DWORD WINAPI caller(void *arg)
{
    struct job *j = arg;
    IPersist *p = NULL;
    CLSID id;
    j->init = CoInitializeEx(NULL, j->model);
    j->get = CoGetInterfaceAndReleaseStream(j->stream, &IID_IPersist, (void **)&p);
    j->same = p == &object;
    if (p) {
        memset(&id, 0, sizeof id);
        j->call = IPersist_GetClassID(p, &id);
        j->right = id.Data1 == 0x5a5a5a5a;
        IPersist_Release(p);
    }
    CoUninitialize();
    return 0;
}

static void one(const char *name, DWORD model)
{
    struct job j = { .model = model, .get = E_PENDING, .call = E_PENDING };
    HRESULT hr = CoMarshalInterThreadInterfaceInStream(&IID_IPersist, (IUnknown *)&object, &j.stream);
    on_home = elsewhere = 0;
    if (FAILED(hr)) { printf("%s\t放 %08lx\n", name, hr); return; }
    HANDLE t = CreateThread(NULL, 0, caller, &j, 0, NULL);
    DWORD end = GetTickCount() + 10000;
    for (;;) {
        DWORD w = MsgWaitForMultipleObjects(1, &t, FALSE, 1000, QS_ALLINPUT);
        MSG m;
        if (w == WAIT_OBJECT_0) break;
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        if ((int)(GetTickCount() - end) > 0) { printf("%s\t十秒没完\n", name); fflush(stdout); ExitProcess(1); }
    }
    CloseHandle(t);
    printf("%s\t初始化 %08lx 取 %08lx 同一个 %d 叫 %08lx 答对 %d 主人线程 %ld 别处 %ld\n", name,
           j.init, j.get, j.same, j.call, j.right, on_home, elsewhere);
}

static DWORD WINAPI nothing(void *arg) { (void)arg; return 0; }

int main(void)
{
    home = GetCurrentThreadId();
    printf("主线程\t%08lx\n", CoInitializeEx(NULL, COINIT_APARTMENTTHREADED));
    one("STA 到 STA", COINIT_APARTMENTTHREADED);
    one("STA 到 MTA", COINIT_MULTITHREADED);
    for (int i = 0; i < 20000; i++) {   /* 开过很多线程以后照样行 */
        HANDLE t = CreateThread(NULL, 0, nothing, NULL, 0, NULL);
        if (!t) { printf("开线程\t%d 停在 %lu\n", i, GetLastError()); break; }
        WaitForSingleObject(t, INFINITE);
        CloseHandle(t);
    }
    one("两万条线程以后", COINIT_APARTMENTTHREADED);
    CoUninitialize();
    puts("END");
    return 0;
}
