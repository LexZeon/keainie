/* 微软 TASK_CREATION、ITaskFolder::DeleteFolder、IRegisteredTask::Enabled。
 * 两个线程同属 MTA。每轮新建独立文件夹，无触发器，不运行任务，末尾删掉。
 * 比对同名创建的赢家、禁用时的动作和删目录时刚登记的任务。 */
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <taskschd.h>
#include <stdio.h>

#define XML(arg) L"<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">" \
                 L"<Actions><Exec><Command>C:\\KeainieUnused.exe</Command><Arguments>" arg \
                 L"</Arguments></Exec></Actions></Task>"
enum { CREATE, DISABLE, REMOVE, STOP };
struct pair {
    ITaskFolder *root, *folder;
    IRegisteredTask *task;
    BSTR dir, name, old, newer[3];
    HANDLE start, done;
    int op;
    HRESULT answer;
};

static HRESULT save(struct pair *p, BSTR xml, LONG flags, IRegisteredTask **out)
{
    VARIANT empty = {0};
    IRegisteredTask *saved = NULL;
    HRESULT hr = ITaskFolder_RegisterTask(p->folder, p->name, xml, flags | TASK_IGNORE_REGISTRATION_TRIGGERS,
                                         empty, empty, TASK_LOGON_INTERACTIVE_TOKEN, empty, &saved);
    if (out) *out = saved;
    else if (saved) IRegisteredTask_Release(saved);
    return hr;
}

static DWORD WINAPI other(void *arg)
{
    struct pair *p = arg;
    HRESULT init = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    for (;;) {
        if (WaitForSingleObject(p->start, INFINITE) != WAIT_OBJECT_0 || p->op == STOP) break;
        if (FAILED(init)) p->answer = init;
        else if (p->op == CREATE) p->answer = save(p, p->old, TASK_CREATE, NULL);
        else if (p->op == DISABLE) p->answer = IRegisteredTask_put_Enabled(p->task, VARIANT_FALSE);
        else p->answer = ITaskFolder_DeleteFolder(p->root, p->dir, 0);
        SetEvent(p->done);
    }
    if (SUCCEEDED(init)) CoUninitialize();
    return 0;
}

static int check(struct pair *p, int round)
{
    WCHAR dir[80];
    VARIANT empty = {0};
    IRegisteredTask *found = NULL;
    BSTR xml = NULL;
    HRESULT a, b, read;
    int ok, saved = 0;
    swprintf(dir, 80, L"KeainiePair%lu_%d_%d", GetCurrentProcessId(), p->op, round);
    p->dir = SysAllocString(dir);
    if (!p->dir) return -1;
    a = ITaskFolder_CreateFolder(p->root, p->dir, empty, &p->folder);
    if (FAILED(a)) {
        printf("Pair/folder\t%08lx\n", a);
        SysFreeString(p->dir);
        return -1;
    }
    if (p->op == DISABLE && FAILED(a = save(p, p->old, TASK_CREATE, &p->task))) {
        printf("Pair/prepare\t%08lx\n", a);
        ok = -1;
        goto done;
    }
    SetEvent(p->start);
    /* 同长、变长、变短。不能只看字节数判断动作有没有改。 */
    a = save(p, p->newer[round % 3], p->op == DISABLE ? TASK_UPDATE : TASK_CREATE, NULL);
    if (WaitForSingleObject(p->done, 10000) != WAIT_OBJECT_0) {
        puts("Pair/timeout");
        exit(2);
    }
    b = p->answer;
    read = ITaskFolder_GetTask(p->folder, p->name, &found);
    if (SUCCEEDED(read)) {
        read = IRegisteredTask_get_Xml(found, &xml);
        if (SUCCEEDED(read) && xml) {
            if (wcsstr(xml, L">first<")) saved = 1;
            if (wcsstr(xml, (const WCHAR *const[]){L">other<", L">longer<", L">new<"}[round % 3])) saved = 2;
        }
    }
    if (p->op == DISABLE) ok = SUCCEEDED(a) && SUCCEEDED(b) && saved == 2;
    /* 空目录先被删掉也不要紧，登记时会重新建好 */
    else if (p->op == REMOVE) ok = SUCCEEDED(a) && saved == 2;
    else ok = (SUCCEEDED(a) != SUCCEEDED(b)) && saved == (SUCCEEDED(a) ? 2 : 1);
    if (!ok || !round)
        printf("Pair/%d.%d\tmain=%08lx other=%08lx read=%08lx saved=%d\n", p->op, round, a, b, read, saved);
    if (found) IRegisteredTask_Release(found);
    SysFreeString(xml);
    if (p->task) IRegisteredTask_Release(p->task);
    p->task = NULL;
    if (FAILED(ITaskFolder_DeleteTask(p->folder, p->name, 0))) ok = -1;
done:
    ITaskFolder_Release(p->folder);
    if (FAILED(ITaskFolder_DeleteFolder(p->root, p->dir, 0))) ok = -1;
    SysFreeString(p->dir);
    return ok;
}

int main(void)
{
    struct pair p = {0};
    ITaskService *svc = NULL;
    HANDLE thread = NULL;
    VARIANT empty = {0};
    BSTR slash;
    int bad = 0, round, result = 2;
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (FAILED(hr)) return 2;
    slash = SysAllocString(L"\\");
    p.name = SysAllocString(L"One");
    p.old = SysAllocString(XML(L"first"));
    p.newer[0] = SysAllocString(XML(L"other"));
    p.newer[1] = SysAllocString(XML(L"longer"));
    p.newer[2] = SysAllocString(XML(L"new"));
    p.start = CreateEventW(NULL, FALSE, FALSE, NULL);
    p.done = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!slash || !p.name || !p.old || !p.newer[0] || !p.newer[1] || !p.newer[2] || !p.start || !p.done) goto done;
    hr = CoCreateInstance(&CLSID_TaskScheduler, NULL, CLSCTX_INPROC_SERVER, &IID_ITaskService, (void **)&svc);
    if (FAILED(hr) || FAILED(hr = ITaskService_Connect(svc, empty, empty, empty, empty)) ||
        FAILED(hr = ITaskService_GetFolder(svc, slash, &p.root))) goto done;
    thread = CreateThread(NULL, 0, other, &p, 0, NULL);
    if (!thread) goto done;
    for (p.op = CREATE; p.op < STOP; ++p.op) {
        int errors = 0;
        for (round = 0; round < 12; ++round) {
            int ok = check(&p, round);
            if (ok < 0) goto done;
            if (!ok) ++errors;
        }
        printf("Pair/%d\tbad=%d/12\n", p.op, errors);
        bad += errors;
    }
    result = !!bad;
done:
    if (thread) {
        p.op = STOP;
        SetEvent(p.start);
        WaitForSingleObject(thread, INFINITE);
        CloseHandle(thread);
    }
    if (result == 2) printf("Pair/setup\t%08lx\n", hr);
    if (p.root) ITaskFolder_Release(p.root);
    if (svc) ITaskService_Release(svc);
    if (p.start) CloseHandle(p.start);
    if (p.done) CloseHandle(p.done);
    SysFreeString(p.old);
    for (int i = 0; i < 3; i++) SysFreeString(p.newer[i]);
    SysFreeString(p.name);
    SysFreeString(slash);
    CoUninitialize();
    return result;
}
