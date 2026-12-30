/* SPDX-License-Identifier: MIT
 * 安装包常登记的计划任务：放进还没有的文件夹，带用户名、最高权限、登录和定时触发。
 * 据微软 ITaskFolder::RegisterTask、Task Scheduler Schema、schtasks 命令。只登记、读回、删掉，不运行。
 * 每行一问，照样能问真机。最高权限和 SYSTEM 那几题在真机上要管理员。
 * MinGW-w64 -std=c11 -O1 -static -lole32 -loleaut32 -luuid -ladvapi32 */
#define COBJMACROS
#include <windows.h>
#include <initguid.h>
#include <taskschd.h>
#include <stdio.h>
#include <wchar.h>

#define NS L"http://schemas.microsoft.com/windows/2004/02/mit/task"
static ITaskService *service;
static ITaskFolder *root;
static WCHAR user[256];

static VARIANT text(const WCHAR *s)
{
    VARIANT v={0};
    if (s) { V_VT(&v)=VT_BSTR; V_BSTR(&v)=SysAllocString(s); }
    return v;
}

/* keep 是读回的 XML 里该有的字。name 里有反斜杠时，末尾连文件夹一起删。 */
static void ask(const char *what,const WCHAR *name,const WCHAR *principal,const WCHAR *triggers,
                const WCHAR *who,TASK_LOGON_TYPE logon,const WCHAR *keep)
{
    WCHAR xml[4096],dir[128],*cut;
    BSTR path=SysAllocString(name),body,out=NULL;
    VARIANT u=text(who),none={0};
    IRegisteredTask *task=NULL,*read=NULL;
    ITaskDefinition *def=NULL;
    ITriggerCollection *list=NULL;
    LONG count=-1;
    HRESULT hr,got=E_PENDING,twice=E_PENDING,gone=E_PENDING;
    swprintf(xml,ARRAYSIZE(xml),L"<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n<Task version=\"1.2\" xmlns=\"%ls\">"
        L"<RegistrationInfo><Description>rough</Description></RegistrationInfo><Triggers>%ls</Triggers>"
        L"<Principals><Principal id=\"Author\">%ls</Principal></Principals>"
        L"<Settings><IdleSettings><StopOnIdleEnd>true</StopOnIdleEnd></IdleSettings><Enabled>true</Enabled></Settings>"
        L"<Actions Context=\"Author\"><Exec><Command>cmd.exe</Command><Arguments>/c rem &amp; rem</Arguments></Exec></Actions></Task>",
        NS,triggers,principal);
    body=SysAllocString(xml);
    hr=ITaskFolder_RegisterTask(root,path,body,TASK_CREATE|TASK_IGNORE_REGISTRATION_TRIGGERS,u,none,logon,none,&task);
    if (SUCCEEDED(hr))
    {
        got=ITaskFolder_GetTask(root,path,&read);
        if (SUCCEEDED(got)) got=IRegisteredTask_get_Xml(read,&out);
        if (SUCCEEDED(got) && SUCCEEDED(IRegisteredTask_get_Definition(read,&def)) &&
            SUCCEEDED(ITaskDefinition_get_Triggers(def,&list))) ITriggerCollection_get_Count(list,&count);
        /* 读回来的再登记一次，不能丢东西 */
        if (out)
        {
            IRegisteredTask *again=NULL;
            twice=ITaskFolder_RegisterTask(root,path,out,TASK_UPDATE|TASK_IGNORE_REGISTRATION_TRIGGERS,none,none,logon,none,&again);
            if (again)
            {
                SysFreeString(out);
                out=NULL;
                IRegisteredTask_get_Xml(again,&out);
                IRegisteredTask_Release(again);
            }
        }
        gone=ITaskFolder_DeleteTask(root,path,0);
    }
    wcscpy(dir,name);
    while ((cut=wcsrchr(dir,'\\')))
    {
        BSTR folder;
        *cut=0;
        folder=SysAllocString(dir);
        ITaskFolder_DeleteFolder(root,folder,0);
        SysFreeString(folder);
    }
    printf("Rough/%s\thr=%08lx read=%08lx keep=%d again=%08lx gone=%08lx\n",what,hr,got,
           !keep || (out && wcsstr(out,keep)),twice,gone);
    fprintf(stderr,"%s triggers=%ld %ls\n",what,count,out ? out : L"");
    if (list) ITriggerCollection_Release(list);
    if (def) ITaskDefinition_Release(def);
    if (read) IRegisteredTask_Release(read);
    if (task) IRegisteredTask_Release(task);
    VariantClear(&u);
    SysFreeString(path); SysFreeString(body); SysFreeString(out);
}

static void missing(void)
{
    BSTR path=SysAllocString(L"KeainieRough1\\KeainieRough2\\One");
    IRegisteredTask *task=NULL;
    ITaskFolder *folder=NULL;
    HRESULT hr=ITaskFolder_GetTask(root,path,&task),had;
    path[wcslen(path)-4]=0;
    had=ITaskFolder_GetFolder(root,path,&folder);
    printf("Rough/no_folder\tget=%08lx folder=%08lx\n",hr,had);
    SysFreeString(path);
}

int main(void)
{
    static const WCHAR me[]=L"<LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel>";
    static const WCHAR logon_trigger[]=L"<LogonTrigger><Enabled>true</Enabled><Delay>PT30S</Delay></LogonTrigger>";
    WCHAR mine[512];
    VARIANT none={0};
    BSTR slash=SysAllocString(L"\\");
    DWORD n=ARRAYSIZE(user);
    setvbuf(stdout,NULL,_IONBF,0);
    CoInitializeEx(NULL,COINIT_MULTITHREADED);
    if (FAILED(CoCreateInstance(&CLSID_TaskScheduler,NULL,CLSCTX_INPROC_SERVER,&IID_ITaskService,(void **)&service))) return 1;
    if (FAILED(ITaskService_Connect(service,none,none,none,none)) || FAILED(ITaskService_GetFolder(service,slash,&root))) return 1;
    GetUserNameW(user,&n);
    swprintf(mine,ARRAYSIZE(mine),L"<UserId>%ls</UserId>%ls",user,me);
    missing();
    ask("plain",L"KeainieRough",me,L"",NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"/c rem &amp; rem");
    ask("folder",L"KeainieRough1\\One",me,L"",NULL,TASK_LOGON_INTERACTIVE_TOKEN,NULL);
    ask("folder_deep",L"KeainieRough1\\KeainieRough2\\One",me,L"",NULL,TASK_LOGON_INTERACTIVE_TOKEN,NULL);
    missing();
    ask("user",L"KeainieRough",mine,L"",NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<UserId>");
    ask("user_given",L"KeainieRough",me,L"",user,TASK_LOGON_INTERACTIVE_TOKEN,NULL);
    ask("highest",L"KeainieRough",L"<LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel>",L"",
        NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<RunLevel>HighestAvailable</RunLevel>");
    ask("group",L"KeainieRough",L"<GroupId>S-1-5-32-545</GroupId>",L"",NULL,TASK_LOGON_GROUP,L"<GroupId>");
    ask("system",L"KeainieRough",L"<UserId>S-1-5-18</UserId><RunLevel>HighestAvailable</RunLevel>",L"",
        NULL,TASK_LOGON_SERVICE_ACCOUNT,L"<UserId>S-1-5-18</UserId>");
    ask("logon",L"KeainieRough",me,logon_trigger,NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<LogonTrigger>");
    ask("time",L"KeainieRough",me,L"<TimeTrigger><Repetition><Interval>PT1H</Interval></Repetition>"
        L"<StartBoundary>2099-01-02T03:04:05</StartBoundary></TimeTrigger>",NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<Interval>PT1H</Interval>");
    ask("boot",L"KeainieRough",me,L"<BootTrigger/>",NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<BootTrigger");
    ask("weekly",L"KeainieRough",me,L"<CalendarTrigger><StartBoundary>2099-01-02T03:04:05</StartBoundary><ScheduleByWeek>"
        L"<DaysOfWeek><Monday/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek></CalendarTrigger>",
        NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<Monday");
    ask("daily",L"KeainieRough",me,L"<CalendarTrigger><StartBoundary>2099-01-02T03:04:05</StartBoundary><ScheduleByDay>"
        L"<DaysInterval>2</DaysInterval></ScheduleByDay></CalendarTrigger>",NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<DaysInterval>2</DaysInterval>");
    ask("event",L"KeainieRough",me,L"<EventTrigger><Subscription>&lt;QueryList&gt;&lt;Query Id=\"0\"/&gt;&lt;/QueryList&gt;</Subscription></EventTrigger>",
        NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"&lt;QueryList&gt;");
    ask("two",L"KeainieRough",me,L"<LogonTrigger/><CalendarTrigger><StartBoundary>2099-01-02T03:04:05</StartBoundary><ScheduleByDay>"
        L"<DaysInterval>5</DaysInterval></ScheduleByDay></CalendarTrigger>",NULL,TASK_LOGON_INTERACTIVE_TOKEN,L"<DaysInterval>5</DaysInterval>");
    printf("END\n");
    ITaskFolder_Release(root);
    ITaskService_Release(service);
    SysFreeString(slash);
    return 0;
}
