/* SPDX-License-Identifier: MIT
 * 键控事件（NtCreateKeyedEvent、NtWaitForKeyedEvent、NtReleaseKeyedEvent；v5-23 出题，里程碑 M6：借来的 ntdll 的临界区
 * 有人在等时用句柄 0 的键控事件叫醒，底座没有 NtReleaseKeyedEvent，osu! 的 MIDI 线程崩了）。只在整卷问，前缀 NtWaitForKeyedEvent/。
 * 没有公开文档，参数的样子照 Wine 的 include/winternl.h 当线索（句柄、键、能不能被提醒、超时）；答什么全看真 Windows。
 * 每个等都有时限，打的只有状态码和「醒了没有」。 */

typedef NTS (NTAPI *keyed_create_t)(HANDLE *, ACCESS_MASK, void *, ULONG);
typedef NTS (NTAPI *keyed_wait_t)(HANDLE, const void *, BOOLEAN, const LARGE_INTEGER *);

static keyed_wait_t key_wait, key_release;

struct key_side { HANDLE handle; const void *key; int release; LONGLONG timeout; NTS status; LONG done; };

/* 另一条线程：等或放一次 */
static DWORD WINAPI key_thread(void *arg)
{
    struct key_side *side = arg;
    LARGE_INTEGER t; t.QuadPart = side->timeout;
    side->status = (side->release ? key_release : key_wait)(side->handle, side->key, FALSE, &t);
    InterlockedExchange(&side->done, 1);
    return 0;
}

static NTS key_now(int release, HANDLE handle, const void *key, LONGLONG timeout)
{
    LARGE_INTEGER t; t.QuadPart = timeout;
    return (release ? key_release : key_wait)(handle, key, FALSE, &t);
}

static HANDLE key_start(struct key_side *side, HANDLE handle, const void *key, int release)
{
    side->handle = handle; side->key = key; side->release = release; side->timeout = -20000000; side->status = -1; side->done = 0;
    return CreateThread(NULL, 0, key_thread, side, 0, NULL);
}

static void q_keyed(void)
{
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    keyed_create_t create = (keyed_create_t)(void *)GetProcAddress(ntdll, "NtCreateKeyedEvent");
    static LONG key1, key2;
    HANDLE keyed = NULL, closed = NULL, event, thread, second; struct key_side a, b; NTS s; int woken;

    key_wait = (keyed_wait_t)(void *)GetProcAddress(ntdll, "NtWaitForKeyedEvent");
    key_release = (keyed_wait_t)(void *)GetProcAddress(ntdll, "NtReleaseKeyedEvent");
    if (!create || !key_wait || !key_release) { SAY("NtWaitForKeyedEvent/create", "missing"); return; }
    s = create(&keyed, 0x1f0003, NULL, 0);
    SAY("NtWaitForKeyedEvent/create", "%08lX handle=%d", CODE(s), keyed != NULL);
    /* 没人等时放、没人放时等：到时间答什么 */
    SAY("NtWaitForKeyedEvent/release_nobody", "%08lX", CODE(key_now(1, keyed, &key1, 0)));
    SAY("NtWaitForKeyedEvent/release_nobody_wait", "%08lX", CODE(key_now(1, keyed, &key1, -500000)));
    SAY("NtWaitForKeyedEvent/wait_nobody", "%08lX", CODE(key_now(0, keyed, &key1, 0)));
    SAY("NtWaitForKeyedEvent/wait_nobody_wait", "%08lX", CODE(key_now(0, keyed, &key1, -500000)));
    /* 先等后放：两边都成功 */
    thread = key_start(&a, keyed, &key1, 0);
    Sleep(50);
    s = key_now(1, keyed, &key1, -20000000);
    WaitForSingleObject(thread, 3000); CloseHandle(thread);
    SAY("NtWaitForKeyedEvent/wait_then_release", "release=%08lX wait=%08lX", CODE(s), CODE(a.status));
    /* 先放后等：放的那边等着，等的人来了两边都成功 */
    thread = key_start(&a, keyed, &key1, 1);
    Sleep(50);
    s = key_now(0, keyed, &key1, -20000000);
    WaitForSingleObject(thread, 3000); CloseHandle(thread);
    SAY("NtWaitForKeyedEvent/release_then_wait", "wait=%08lX release=%08lX", CODE(s), CODE(a.status));
    /* 键不一样不算：等 key1 的不被放 key2 叫醒 */
    thread = key_start(&a, keyed, &key1, 0);
    Sleep(50);
    s = key_now(1, keyed, &key2, -1000000);
    Sleep(50);
    woken = a.done;
    SAY("NtWaitForKeyedEvent/other_key", "release=%08lX woken=%d", CODE(s), woken);
    s = key_now(1, keyed, &key1, -20000000);
    WaitForSingleObject(thread, 3000); CloseHandle(thread);
    SAY("NtWaitForKeyedEvent/other_key_then_same", "release=%08lX wait=%08lX", CODE(s), CODE(a.status));
    /* 两个人等同一个键，放一次只醒一个 */
    thread = key_start(&a, keyed, &key1, 0);
    second = key_start(&b, keyed, &key1, 0);
    Sleep(50);
    s = key_now(1, keyed, &key1, -20000000);
    Sleep(100);
    woken = a.done + b.done;
    SAY("NtWaitForKeyedEvent/one_of_two", "release=%08lX woken=%d", CODE(s), woken);
    key_now(1, keyed, &key1, -20000000);
    WaitForSingleObject(thread, 3000); WaitForSingleObject(second, 3000); CloseHandle(thread); CloseHandle(second);
    /* 单数的键 */
    SAY("NtWaitForKeyedEvent/odd_key_release", "%08lX", CODE(key_now(1, keyed, (const char *)&key1 + 1, 0)));
    SAY("NtWaitForKeyedEvent/odd_key_wait", "%08lX", CODE(key_now(0, keyed, (const char *)&key1 + 1, 0)));
    /* 句柄 0：系统那一个，照样能碰头 */
    thread = key_start(&a, NULL, &key2, 0);
    Sleep(50);
    s = key_now(1, NULL, &key2, -20000000);
    WaitForSingleObject(thread, 3000); CloseHandle(thread);
    SAY("NtWaitForKeyedEvent/handle_zero", "release=%08lX wait=%08lX", CODE(s), CODE(a.status));
    SAY("NtWaitForKeyedEvent/handle_zero_nobody", "%08lX", CODE(key_now(1, NULL, &key2, 0)));
    /* 类型不对、关了的句柄 */
    event = CreateEventW(NULL, TRUE, FALSE, NULL);
    SAY("NtWaitForKeyedEvent/wrong_type", "release=%08lX wait=%08lX", CODE(key_now(1, event, &key1, 0)),
        CODE(key_now(0, event, &key1, 0)));
    CloseHandle(event);
    create(&closed, 0x1f0003, NULL, 0);
    CloseHandle(closed);
    SAY("NtWaitForKeyedEvent/closed", "%08lX", CODE(key_now(1, closed, &key1, 0)));
    CloseHandle(keyed);
}
