// SPDX-License-Identifier: LGPL-2.1-or-later
// IMMNotificationClient、RegisterEndpointNotificationCallback。替身只喂 UID 和默认索引。
// 用驱动真实的路由入口，检查客户收到通知时已经能看见新状态。
#include "wine/list.h"

typedef struct {
    IMMDevice IMMDevice_iface;
    GUID devguid;
    EDataFlow flow;
    DWORD state;
    struct list entry;
} MMDevice;

static MMDevice pool[2][2], *MMDevice_def_play, *MMDevice_def_rec;
static struct list device_list = LIST_INIT(device_list);
static int failed, notices[4], nulls, roles[2][3], blocked;
static UINT size, selected;
static HRESULT snapshot_result;
static pthread_mutex_t devices = PTHREAD_MUTEX_INITIALIZER, clients = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t available = PTHREAD_COND_INITIALIZER;
static dispatch_semaphore_t arrived, waiting, finish;

#define AcquireSRWLockExclusive(x) pthread_mutex_lock(&devices)
#define ReleaseSRWLockExclusive(x) pthread_mutex_unlock(&devices)
#define EnterCriticalSection(x) pthread_mutex_lock(&clients)
#define LeaveCriticalSection(x) pthread_mutex_unlock(&clients)
#define WakeAllConditionVariable(x) pthread_cond_broadcast(&available)
#define SleepConditionVariableCS(x,y,z) do { dispatch_semaphore_signal(waiting); pthread_cond_wait(&available,&clients); } while(0)
#undef GetCurrentThreadId
#define GetCurrentThreadId() 7
#define StringFromGUID2(...) 0
#define RegOpenKeyExW(...) 1
#define RegSetValueExW(...) 0
#define RegCloseKey(...) 0
#define set_format(x) ((void)0)
#define CoTaskMemFree(x) ((void)0)
#define MMDevEnumImpl void
#define impl_from_IMMDeviceEnumerator(x) NULL
#define MMDevice_GetId(dev,out) (*(out) = (WCHAR *)&((MMDevice *)(dev))->devguid, S_OK)
#define IMMNotificationClient_OnDeviceAdded(c,id) record(0,0,0,id,0)
#define IMMNotificationClient_OnDeviceRemoved(c,id) record(1,0,0,id,0)
#define IMMNotificationClient_OnDeviceStateChanged(c,id,state) record(2,0,0,id,state)
#define IMMNotificationClient_OnDefaultDeviceChanged(c,f,r,id) record(3,f,r,id,0)

static int get_device_guid(EDataFlow flow, const char *name, GUID *id)
{
    id->Data1 = *name - '0';
    return 1;
}

static MMDevice *MMDevice_Create(const WCHAR *name, GUID *guid, EDataFlow flow, DWORD state, BOOL def)
{
    MMDevice *d = &pool[flow][guid->Data1-1];
    d->flow = flow;
    d->state = state;
    d->devguid = *guid;
    list_add_tail(&device_list, &d->entry);
    return d;
}

static MMDevice *effective(EDataFlow flow, ERole role)
{
    return flow == eRender ? MMDevice_def_play : MMDevice_def_rec;
}

static void wine_unix_call(UINT code, void *args)
{
    struct get_endpoint_ids_params *p = args;
    if (code == ca_route) { unix_route_streams(args); return; }
    p->num = size;
    p->default_idx = selected;
    p->endpoints[0].device = 16;
    p->endpoints[1].device = 18;
    memcpy((char *)p->endpoints + 16, "1\0002", 4);
    p->result = snapshot_result;
}

static void record(int kind, EDataFlow flow, ERole role, const WCHAR *id, DWORD state)
{
    struct list *entry;
    MMDevice *d;
    unsigned active = 0;
    if (pthread_mutex_trylock(&clients)) { failed = 1; return; }
    pthread_mutex_unlock(&clients);
    if (pthread_mutex_trylock(&devices)) { failed = 1; return; }
    LIST_FOR_EACH(entry, &device_list)
    {
        d = LIST_ENTRY(entry, MMDevice, entry);
        if (d->flow == flow && d->state == DEVICE_STATE_ACTIVE) ++active;
        if (kind == 2 && id == (WCHAR *)&d->devguid && d->state != state) failed = 1;
    }
    if (kind == 3)
    {
        d = effective(flow,role);
        if (active != size || (d ? (WCHAR *)&d->devguid : NULL) != id) failed = 1;
        if (!id) ++nulls;
        ++roles[flow][role];
    }
    pthread_mutex_unlock(&devices);
    ++notices[kind];
    if (blocked)
    {
        dispatch_semaphore_signal(arrived);
        dispatch_semaphore_wait(finish, DISPATCH_TIME_FOREVER);
    }
}

/* 派发 */
static IMMNotificationClient client;
static void *send_one(void *unused) { refresh(eCapture,FALSE); return NULL; }
static void *remove_one(void *unused)
{
    if (MMDevEnum_UnregisterEndpointNotificationCallback(NULL,&client) != S_OK) failed = 1;
    return NULL;
}

static int check_notifications(void)
{
    pthread_t sender, remover;
    stream_handle stream;
    listening = TRUE;
    CHECK(MMDevEnum_RegisterEndpointNotificationCallback(NULL,&client) == S_OK);
    size = 1;
    selected = 0;
    refresh(eRender,FALSE);
    stream = open_stream(eRender,CA_FOLLOW_DEFAULT);
    CHECK(stream);
    snapshot_result = S_FALSE;
    size = 0;
    CHECK(refresh(eRender,FALSE));
    CHECK(handle_get_stream(stream)->unit && MMDevice_def_play);
    snapshot_result = S_OK;
    size = 2;
    selected = 1;
    refuse = 2;
    CHECK(refresh(eRender,FALSE));
    CHECK(!handle_get_stream(stream)->unit && !handle_get_stream(stream)->invalid);
    refuse = 0;
    CHECK(!refresh(eRender,FALSE));
    CHECK(!refresh(eRender,FALSE));
    CHECK(handle_get_stream(stream)->dev_id == 2);
    CHECK(notices[0] == 2 && notices[2] == 2 && notices[3] == 6);
    selected = ~0u;
    refresh(eRender,FALSE);
    CHECK(nulls == 3 && !MMDevice_def_play);
    size = 0;
    refresh(eRender,FALSE);
    CHECK(notices[1] == 2 && notices[2] == 4 && notices[3] == 9);
    close_stream(stream);

    size = 1;
    selected = 0;
    refresh(eCapture,FALSE);
    CHECK(roles[1][0] == 1 && roles[1][1] == 1 && roles[1][2] == 1);
    arrived = dispatch_semaphore_create(0);
    waiting = dispatch_semaphore_create(0);
    finish = dispatch_semaphore_create(0);
    blocked = 1;
    size = 2;
    CHECK(!pthread_create(&sender,NULL,send_one,NULL));
    CHECK(!dispatch_semaphore_wait(arrived,dispatch_time(DISPATCH_TIME_NOW,2000000000)));
    CHECK(!pthread_create(&remover,NULL,remove_one,NULL));
    CHECK(!dispatch_semaphore_wait(waiting,dispatch_time(DISPATCH_TIME_NOW,2000000000)));
    dispatch_semaphore_signal(finish);
    pthread_join(sender,NULL);
    pthread_join(remover,NULL);
    blocked = 0;
    selected = 1;
    refresh(eCapture,FALSE);
    CHECK(!failed && notices[0] == 4 && notices[2] == 5 && notices[3] == 12);
    printf("新增=%d 移除=%d 状态=%d 默认=%d 空默认=%d 并发注销通过\n",
           notices[0],notices[1],notices[2],notices[3],nulls);
    return 0;
}
