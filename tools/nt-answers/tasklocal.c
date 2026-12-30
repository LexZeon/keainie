/* 微软 Task Scheduler 2.0 接口。只登记本题自己，动作只发一个事件，末尾删掉这次建的任务和目录。 */
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <taskschd.h>
#include <stdio.h>
#define TRY(expr) do { hr = (expr); if (FAILED(hr)) { printf("Task/%s\t%08lx\n", #expr, hr); goto done; } } while (0)
#define DROP(type, obj) do { if (obj) type##_Release(obj); } while (0)

int wmain(int argc, WCHAR **argv)
{
    ITaskService *svc = NULL;
    ITaskFolder *root = NULL, *folder = NULL;
    ITaskDefinition *def = NULL;
    ITriggerCollection *triggers = NULL;
    ITrigger *trigger = NULL;
    IActionCollection *actions = NULL;
    IAction *action = NULL;
    IExecAction *exec = NULL;
    IRegisteredTask *task = NULL, *copy = NULL;
    IRegisteredTaskCollection *list = NULL;
    IRunningTask *run = NULL;
    IUnknown *unknown = NULL;
    IEnumVARIANT *iter = NULL, *clone = NULL;
    VARIANT item = {0};
    ITaskSettings *settings = NULL;
    IPrincipal *principal = NULL;
    ITrigger *day = NULL;
    IDailyTrigger *daily = NULL;
    ITriggerCollection *saved_triggers = NULL;
    BSTR start = NULL;
    short days;
    TASK_LOGON_TYPE logon;
    BSTR escaped = NULL, saved = NULL;
    ITaskDefinition *read = NULL;
    IActionCollection *reopened = NULL;
    IAction *first = NULL;
    IExecAction *command = NULL;
    VARIANT empty = {0}, index = {0};
    VARIANT_BOOL enabled;
    TASK_STATE state;
    WCHAR path[MAX_PATH], event[100], dir[80];
    BSTR slash = NULL, name = NULL, sub = NULL, bin = NULL, args = NULL, xml = NULL;
    HANDLE hit = NULL;
    HRESULT hr;
    LONG n;
    int registered = 0, bad = 1;
    if (argc > 1 && wcscmp(argv[1], L"local")) {
        if (!(hit = OpenEventW(EVENT_MODIFY_STATE, FALSE, argv[1]))) return 2;
        SetEvent(hit);
        CloseHandle(hit);
        return 0;
    }
    swprintf(dir, 80, L"KeainieTask%lu", GetCurrentProcessId());
    swprintf(event, 100, L"Global\\%ls", dir);
    hit = CreateEventW(NULL, FALSE, FALSE, event);
    if (!hit || !GetModuleFileNameW(NULL, path, MAX_PATH)) return 2;
    slash = SysAllocString(L"\\");
    name = SysAllocString(L"One");
    sub = SysAllocString(dir);
    bin = SysAllocString(path);
    args = SysAllocString(event);
    CoInitialize(NULL);
    TRY(CoCreateInstance(&CLSID_TaskScheduler, NULL, CLSCTX_INPROC_SERVER, &IID_ITaskService, (void **)&svc));
    TRY(ITaskService_NewTask(svc, 0, &def));
    TRY(ITaskDefinition_get_Principal(def, &principal));
    TRY(IPrincipal_put_LogonType(principal, TASK_LOGON_INTERACTIVE_TOKEN));
    TRY(IPrincipal_get_LogonType(principal, &logon));
    if (logon != TASK_LOGON_INTERACTIVE_TOKEN) goto done;
    TRY(ITaskDefinition_get_Actions(def, &actions));
    TRY(IActionCollection_Create(actions, TASK_ACTION_EXEC, &action));
    TRY(IAction_QueryInterface(action, &IID_IExecAction, (void **)&exec));
    TRY(IExecAction_put_Path(exec, bin));
    escaped = SysAllocString(L"one & two <three>");
    TRY(IExecAction_put_Arguments(exec, argc == 1 ? args : escaped));
    TRY(ITaskDefinition_get_Triggers(def, &triggers));
    TRY(ITriggerCollection_Create(triggers, TASK_TRIGGER_REGISTRATION, &trigger));
    TRY(ITriggerCollection_get_Count(triggers, &n));
    printf("Task/triggers\t%ld\n", n);
    if (n != 1) goto done;
    start = SysAllocString(L"2099-01-02T03:04:05");
    TRY(ITriggerCollection_Create(triggers, TASK_TRIGGER_DAILY, &day));
    TRY(ITrigger_QueryInterface(day, &IID_IDailyTrigger, (void **)&daily));
    TRY(IDailyTrigger_put_StartBoundary(daily, start));
    TRY(IDailyTrigger_put_DaysInterval(daily, 3));
    TRY(IDailyTrigger_put_Enabled(daily, VARIANT_FALSE));
    IDailyTrigger_Release(daily);
    daily = NULL;
    ITrigger_Release(day);
    day = NULL;
    TRY(IActionCollection_get_Count(actions, &n));
    TRY(ITaskDefinition_get_XmlText(def, &xml));
    printf("Task/actions\t%ld cmd=%d trigger=%d\n", n, !!wcsstr(xml, L"<Command>"), !!wcsstr(xml, L"RegistrationTrigger"));
    if (n != 1 || !wcsstr(xml, L"<Command>") || !wcsstr(xml, L"RegistrationTrigger")) goto done;
    TRY(ITaskService_Connect(svc, empty, empty, empty, empty));
    TRY(ITaskService_GetFolder(svc, slash, &root));
    TRY(ITaskFolder_CreateFolder(root, sub, empty, &folder));
    TRY(ITaskFolder_RegisterTaskDefinition(folder, name, def, TASK_CREATE | TASK_IGNORE_REGISTRATION_TRIGGERS,
                                           empty, empty, TASK_LOGON_INTERACTIVE_TOKEN, empty, &task));
    registered = 1;
    TRY(ITaskFolder_GetTasks(folder, 0, &list));
    TRY(IRegisteredTaskCollection_get_Count(list, &n));
    printf("Task/list\t%ld\n", n);
    if (n != 1) goto done;
    V_VT(&index) = VT_I4;
    V_I4(&index) = 1;
    TRY(IRegisteredTaskCollection_get_Item(list, index, &copy));
    TRY(IRegisteredTaskCollection_get__NewEnum(list, &unknown));
    TRY(IUnknown_QueryInterface(unknown, &IID_IEnumVARIANT, (void **)&iter));
    TRY(IEnumVARIANT_Clone(iter, &clone));
    TRY(IEnumVARIANT_Skip(clone, 1));
    if (IEnumVARIANT_Next(clone, 1, &item, NULL) != S_FALSE) goto done;
    if (IEnumVARIANT_Next(iter, 1, &item, NULL) != S_OK || V_VT(&item) != VT_DISPATCH) goto done;
    VariantClear(&item);
    TRY(IRegisteredTask_get_Definition(copy, &read));
    TRY(ITaskDefinition_get_Triggers(read, &saved_triggers));
    TRY(ITriggerCollection_get_Item(saved_triggers, 2, &day));
    TRY(ITrigger_QueryInterface(day, &IID_IDailyTrigger, (void **)&daily));
    TRY(IDailyTrigger_get_DaysInterval(daily, &days));
    TRY(IDailyTrigger_get_Enabled(daily, &enabled));
    printf("Task/daily\t%d enabled=%d\n", days, enabled);
    if (days != 3 || enabled) goto done;
    TRY(ITaskDefinition_get_Actions(read, &reopened));
    TRY(IActionCollection_get_Item(reopened, 1, &first));
    TRY(IAction_QueryInterface(first, &IID_IExecAction, (void **)&command));
    TRY(IExecAction_get_Arguments(command, &saved));
    if (!saved || wcscmp(saved, argc == 1 ? args : escaped)) goto done;
    puts("Task/enum\tclone=1 args=1");
    TRY(IRegisteredTask_put_Enabled(task, VARIANT_FALSE));
    TRY(IRegisteredTask_get_State(copy, &state));
    TRY(IRegisteredTask_get_Enabled(copy, &enabled));
    printf("Task/disabled\t%d state=%d\n", !enabled, state);
    if (enabled || state != TASK_STATE_DISABLED) goto done;
    TRY(IRegisteredTask_put_Enabled(task, VARIANT_TRUE));
    if (WaitForSingleObject(hit, 0) != WAIT_TIMEOUT) goto done;
    if (argc == 1) {
        TRY(IRegisteredTask_Run(copy, empty, &run));
        if (WaitForSingleObject(hit, 5000)) goto done;
        puts("Task/run\t1");
        IRegisteredTask_Release(copy);
        copy = NULL;
        TRY(ITaskFolder_RegisterTask(folder, name, xml, TASK_UPDATE, empty, empty,
                                     TASK_LOGON_INTERACTIVE_TOKEN, empty, &copy));
        if (WaitForSingleObject(hit, 5000)) goto done;
        puts("Task/registration\t1");
    }
    TRY(ITaskDefinition_get_Settings(def, &settings));
    TRY(ITaskSettings_put_Hidden(settings, VARIANT_TRUE));
    DROP(IRegisteredTask, copy);
    copy = NULL;
    TRY(ITaskFolder_RegisterTaskDefinition(folder, name, def, TASK_UPDATE | TASK_IGNORE_REGISTRATION_TRIGGERS,
                                           empty, empty, TASK_LOGON_INTERACTIVE_TOKEN, empty, &copy));
    DROP(IRegisteredTaskCollection, list);
    list = NULL;
    TRY(ITaskFolder_GetTasks(folder, 0, &list));
    TRY(IRegisteredTaskCollection_get_Count(list, &n));
    if (n) goto done;
    DROP(IRegisteredTaskCollection, list);
    list = NULL;
    TRY(ITaskFolder_GetTasks(folder, TASK_ENUM_HIDDEN, &list));
    TRY(IRegisteredTaskCollection_get_Count(list, &n));
    if (n != 1) goto done;
    puts("Task/hidden\t0/1");
    TRY(ITaskFolder_DeleteTask(folder, name, 0));
    registered = 0;
    DROP(IRegisteredTaskCollection, list);
    list = NULL;
    TRY(ITaskFolder_GetTasks(folder, 0, &list));
    TRY(IRegisteredTaskCollection_get_Count(list, &n));
    printf("Task/after\t%ld\n", n);
    bad = n != 0;
done:
    if (registered) ITaskFolder_DeleteTask(folder, name, 0);
    if (folder && FAILED(ITaskFolder_DeleteFolder(root, sub, 0))) bad = 1;
    SysFreeString(start);
    DROP(IPrincipal, principal);
    DROP(IDailyTrigger, daily);
    DROP(ITrigger, day);
    DROP(ITriggerCollection, saved_triggers);
    DROP(IExecAction, command);
    DROP(IAction, first);
    DROP(IActionCollection, reopened);
    DROP(ITaskDefinition, read);
    DROP(ITaskSettings, settings);
    DROP(IEnumVARIANT, clone);
    DROP(IEnumVARIANT, iter);
    DROP(IUnknown, unknown);
    VariantClear(&item);
    SysFreeString(escaped);
    SysFreeString(saved);
    DROP(IRunningTask, run);
    DROP(IRegisteredTask, copy);
    DROP(IRegisteredTask, task);
    DROP(IRegisteredTaskCollection, list);
    DROP(IExecAction, exec);
    DROP(IAction, action);
    DROP(IActionCollection, actions);
    DROP(ITrigger, trigger);
    DROP(ITriggerCollection, triggers);
    DROP(ITaskDefinition, def);
    DROP(ITaskFolder, folder);
    DROP(ITaskFolder, root);
    DROP(ITaskService, svc);
    SysFreeString(slash); SysFreeString(name); SysFreeString(sub); SysFreeString(bin);
    SysFreeString(args); SysFreeString(xml);
    CoUninitialize();
    CloseHandle(hit);
    return bad;
}
