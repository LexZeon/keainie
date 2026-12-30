/* SPDX-License-Identifier: MIT
 * 计划任务里没有的东西：文件夹少一层、少两层，任务没有，删没有的，更新没有的，各答什么错。
 * 安装、卸载和自动更新先问一句在不在，照错误码决定登记还是跳过。据微软 ITaskService::GetFolder、
 * ITaskFolder::GetTask、DeleteTask、DeleteFolder、RegisterTask。只登记，不运行，末尾都删掉。
 * 库：-lole32 -loleaut32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <taskschd.h>
#include <stdio.h>

static ITaskService *service;
static ITaskFolder *root;

static const WCHAR xml[] = L"<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">"
    L"<Triggers/><Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType></Principal></Principals>"
    L"<Actions Context=\"Author\"><Exec><Command>cmd.exe</Command></Exec></Actions></Task>";

static void ask(const char *when, const char *name, const WCHAR *text)
{
    BSTR path = SysAllocString(text), body = SysAllocString(xml);
    VARIANT none = {0};
    ITaskFolder *folder = NULL, *again = NULL;
    IRegisteredTask *task = NULL, *made = NULL;
    HRESULT a = ITaskService_GetFolder(service, path, &folder), b = ITaskFolder_GetFolder(root, path, &again);
    HRESULT c = ITaskFolder_GetTask(root, path, &task);
    HRESULT d = ITaskFolder_RegisterTask(root, path, body, TASK_UPDATE, none, none, TASK_LOGON_INTERACTIVE_TOKEN, none, &made);
    HRESULT e = ITaskFolder_DeleteTask(root, path, 0), f = ITaskFolder_DeleteFolder(root, path, 0);
    printf("Miss/%s_%s\tservice=%08lx folder=%08lx task=%08lx update=%08lx delete_task=%08lx delete_folder=%08lx left=%d%d%d\n",
           when, name, a, b, c, d, e, f, folder != NULL, again != NULL, task != NULL);
    if (folder) ITaskFolder_Release(folder);
    if (again) ITaskFolder_Release(again);
    if (task) IRegisteredTask_Release(task);
    if (made) IRegisteredTask_Release(made);
    SysFreeString(path);
    SysFreeString(body);
}

int main(void)
{
    VARIANT none = {0};
    BSTR slash = SysAllocString(L"\\"), top = SysAllocString(L"KeainieMiss"), one = SysAllocString(L"KeainieMiss\\One"), body = SysAllocString(xml);
    ITaskFolder *made = NULL, *sub = NULL;
    IRegisteredTask *task = NULL;
    HRESULT hr;
    setvbuf(stdout, NULL, _IONBF, 0);
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    if (FAILED(CoCreateInstance(&CLSID_TaskScheduler, NULL, CLSCTX_INPROC_SERVER, &IID_ITaskService, (void **)&service))) return 1;
    if (FAILED(ITaskService_Connect(service, none, none, none, none)) || FAILED(ITaskService_GetFolder(service, slash, &root))) return 1;
    ask("none", "one", L"KeainieMiss");
    ask("none", "one_slash", L"\\KeainieMiss");
    ask("none", "two", L"KeainieMiss\\Two");
    ask("none", "three", L"\\KeainieMiss\\Two\\Three");
    hr = ITaskFolder_CreateFolder(root, top, none, &made);
    printf("Miss/create\t%08lx\n", hr);
    ask("made", "in", L"KeainieMiss\\Two");
    ask("made", "deep", L"\\KeainieMiss\\Two\\Three");
    if (made)
    { /* 从里面那个文件夹问，名字是相对的 */
        BSTR two = SysAllocString(L"Two"), deep = SysAllocString(L"Two\\Three");
        HRESULT a = ITaskFolder_GetFolder(made, two, &sub), b = ITaskFolder_GetTask(made, two, &task);
        HRESULT c = ITaskFolder_GetFolder(made, deep, &sub), d = ITaskFolder_GetTask(made, deep, &task);
        printf("Miss/inside\tfolder=%08lx task=%08lx deep_folder=%08lx deep_task=%08lx\n", a, b, c, d);
        SysFreeString(two);
        SysFreeString(deep);
    }
    hr = ITaskFolder_RegisterTask(root, one, body, TASK_CREATE, none, none, TASK_LOGON_INTERACTIVE_TOKEN, none, &task);
    printf("Miss/register\t%08lx again=%08lx\n", hr, ITaskFolder_RegisterTask(root, one, body, TASK_CREATE, none, none, TASK_LOGON_INTERACTIVE_TOKEN, none, NULL));
    /* 任务当文件夹问，文件夹当任务问 */
    hr = ITaskService_GetFolder(service, one, &sub);
    printf("Miss/task_as_folder\t%08lx\n", hr);
    hr = ITaskFolder_GetTask(root, top, &task);
    printf("Miss/folder_as_task\t%08lx\n", hr);
    hr = ITaskFolder_DeleteFolder(root, top, 0);
    printf("Miss/not_empty\t%08lx\n", hr);
    hr = ITaskFolder_DeleteTask(root, one, 0);
    printf("Miss/delete\t%08lx folder=%08lx\n", hr, ITaskFolder_DeleteFolder(root, top, 0));
    /* 手里还拿着的文件夹已经删了 */
    if (made)
    {
        BSTR two = SysAllocString(L"Two");
        IRegisteredTaskCollection *all = NULL;
        ITaskFolderCollection *folders = NULL;
        HRESULT a = ITaskFolder_GetTask(made, two, &task), b = ITaskFolder_GetTasks(made, 0, &all), c = ITaskFolder_GetFolders(made, 0, &folders);
        printf("Miss/stale\ttask=%08lx tasks=%08lx folders=%08lx\n", a, b, c);
        SysFreeString(two);
    }
    ask("gone", "one", L"KeainieMiss");
    return 0;
}
