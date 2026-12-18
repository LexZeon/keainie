/* SPDX-License-Identifier: MIT
 * 显示设备和显示配置（ADR 0296，第五版；文档「EnumDisplayDevicesW」「DISPLAY_DEVICEW」「GetDisplayConfigBufferSizes」「QueryDisplayConfig」
 * 「DISPLAYCONFIG_PATH_INFO」「DISPLAYCONFIG_MODE_INFO」「DisplayConfigGetDeviceInfo」「DISPLAYCONFIG_SOURCE_DEVICE_NAME」
 * 「DISPLAYCONFIG_TARGET_DEVICE_NAME」「DISPLAYCONFIG_ADAPTER_NAME」「D3DKMTOpenAdapterFromLuid」「D3DKMTOpenAdapterFromGdiDisplayName」
 * 「D3DKMTCloseAdapter」）。真游戏甲、乙（SDL）一开头问这些给显示器起名字、找显卡，底座以前答还没做。
 * 和机器有关的（显卡、显示器的名字、设备号、注册表里的路径、刷新率、目标号）只打关系或有没有，原样的值打到 stderr 给人看，不进答案。
 * dd_adapter_*：EnumDisplayDevicesW(NULL, 第几个) 的名字、状态位、几个字符串有没有、cb 给各种大小写了哪些、要接口名、越界；
 * dd_monitor_*：EnumDisplayDevicesW(显卡的名字, 第几个) 的显示器、要接口名、名字大小写、坏的名字；
 * dd_sizes_*：GetDisplayConfigBufferSizes 几种标志、坏的标志、空指针；
 * dd_query_*：QueryDisplayConfig 正好、太小、空指针、给拓扑，path 和 mode 里的值和别处对不对得上；
 * dd_info_*：DisplayConfigGetDeviceInfo 源的名字、目标的名字、显卡的名字，大小不对、显卡号不对、种类不对；
 * dd_kmt_*：D3DKMTOpenAdapterFromLuid、D3DKMTOpenAdapterFromGdiDisplayName、D3DKMTCloseAdapter。
 * 不问的（第一到四版问过，真 Windows 自己崩）：cb 0x10000 的 EnumDisplayDevicesW、个数指针给空的 QueryDisplayConfig。
 * 目标 mode 的信号信息（像素率、行频、场频）跟机器走：GitHub 上的 Hyper-V 全答 0xFFFFFFFE，只打到 stderr。
 * window.c 在 main 前包含这个文件，probe_keyboard() 以后调 probe_display()。 */

/* 这一段每打一行就冲一次（第二版崩在后面某道题，管道上整块缓冲，崩之前的几十行一起丢了，看不出停在哪）；文件末尾取消 */
#define printf(...) (printf(__VA_ARGS__), fflush(stdout))

/* D3DKMT 的几个结构照文档自己写（文档「D3DKMT_OPENADAPTERFROMLUID」「D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME」「D3DKMT_CLOSEADAPTER」） */
typedef struct { LUID AdapterLuid; UINT hAdapter; } dd_open_luid;
typedef struct { WCHAR DeviceName[32]; UINT hAdapter; LUID AdapterLuid; UINT VidPnSourceId; } dd_open_gdi;
typedef struct { UINT hAdapter; } dd_close;
typedef LONG (APIENTRY *dd_open_luid_fn)(dd_open_luid *);
typedef LONG (APIENTRY *dd_open_gdi_fn)(dd_open_gdi *);
typedef LONG (APIENTRY *dd_close_fn)(dd_close *);

/* 第一个显卡的名字（\\.\DISPLAY1 那样），后面的题拿它当显示器的上一层、和别处的名字比 */
static WCHAR dd_adapter_name[32];

static int dd_wlen(const WCHAR *s, int max)
{
    int n = 0;
    while (n < max && s[n])
        n++;
    return n;
}

/* 这一段还是不是填进去的 a5（整段看，ADR 0294 后来） */
static int dd_untouched(const void *p, size_t n)
{
    const unsigned char *b = (const unsigned char *)p;
    for (size_t i = 0; i < n; i++)
        if (b[i] != 0xa5)
            return 0;
    return 1;
}

static int dd_starts(const WCHAR *s, const WCHAR *prefix)
{
    return _wcsnicmp(s, prefix, wcslen(prefix)) == 0;
}

static int dd_ends(const WCHAR *s, const WCHAR *suffix)
{
    size_t n = wcslen(s), m = wcslen(suffix);
    return n >= m && _wcsicmp(s + n - m, suffix) == 0;
}

/* 一次 EnumDisplayDevicesW，填 a5 再问，cb 由调用的人给；答几、错误码、四个字段各写没写 */
static BOOL dd_ask(const WCHAR *device, DWORD index, DWORD cb, DWORD flags, DISPLAY_DEVICEW *d, DWORD *error)
{
    memset(d, 0xa5, sizeof(*d));
    d->cb = cb;
    SetLastError(0xdead);
    BOOL ret = EnumDisplayDevicesW(device, index, d, flags);
    *error = GetLastError();
    return ret;
}

static void dd_say_device(const char *key, BOOL ret, DWORD error, const DISPLAY_DEVICEW *d)
{
    printf("Window/dd_%s\tret=%d error=%lx", key, ret, error);
    if (ret)
        printf(" cb=%lu name_untouched=%d string_untouched=%d flags_untouched=%d id_untouched=%d key_untouched=%d",
               d->cb, dd_untouched(d->DeviceName, sizeof(d->DeviceName)), dd_untouched(d->DeviceString, sizeof(d->DeviceString)),
               dd_untouched(&d->StateFlags, sizeof(d->StateFlags)), dd_untouched(d->DeviceID, sizeof(d->DeviceID)),
               dd_untouched(d->DeviceKey, sizeof(d->DeviceKey)));
    printf("\n");
}

static void dd_info(const char *key, const DISPLAY_DEVICEW *d)
{
    fprintf(stderr, "info dd_%s name=%ls string=%ls flags=%08lx id=%ls key=%ls\n", key, d->DeviceName, d->DeviceString,
            d->StateFlags, d->DeviceID, d->DeviceKey);
}

static void dd_adapters(void)
{
    DISPLAY_DEVICEW d;
    DWORD error;
    BOOL ret = dd_ask(NULL, 0, sizeof(d), 0, &d, &error);
    if (ret) {
        dd_info("adapter_0", &d);
        memcpy(dd_adapter_name, d.DeviceName, sizeof(dd_adapter_name));
        /* 状态位只打这几个公开的：接在桌面上 1、主的 4、镜像 8、VGA 兼容 0x10、可拔的 0x20、断开的 0x2000000、远程 0x4000000、裁过模式 0x8000000 */
        printf("Window/dd_adapter_0\tret=%d error=%lx cb=%lu name=%ls name_len=%d string=%d flags=%08lx id=%d id_pci_or_root=%d key_video=%d key_len_ok=%d\n",
               ret, error, d.cb, d.DeviceName, dd_wlen(d.DeviceName, 32), d.DeviceString[0] != 0,
               d.StateFlags & 0x0E00003D, d.DeviceID[0] != 0,
               dd_starts(d.DeviceID, L"PCI\\") || dd_starts(d.DeviceID, L"ROOT\\") || dd_starts(d.DeviceID, L"VMBUS\\"),
               dd_starts(d.DeviceKey, L"\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Video\\{"),
               dd_wlen(d.DeviceKey, 128) < 128);
    } else {
        printf("Window/dd_adapter_0\tret=%d error=%lx\n", ret, error);
    }

    /* 有几个、接在桌面上的有几个（和 SM_CMONITORS 比）、主的是不是第一个、名字是不是一个个往上数 */
    int count = 0, attached = 0, primary_at = -1, names_in_order = 1;
    for (DWORD i = 0; i < 64; i++) {
        if (!dd_ask(NULL, i, sizeof(d), 0, &d, &error))
            break;
        WCHAR want[32];
        swprintf(want, 32, L"\\\\.\\DISPLAY%lu", i + 1);
        names_in_order &= _wcsicmp(want, d.DeviceName) == 0;
        if (d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
            attached++;
        if ((d.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) && primary_at < 0)
            primary_at = (int)i;
        count++;
    }
    fprintf(stderr, "info dd_adapter_count count=%d attached=%d\n", count, attached);
    printf("Window/dd_adapter_count\tsome=%d attached_is_monitors=%d primary_at=%d names_in_order=%d end_ret=%d end_error=%lx\n",
           count > 0, attached == GetSystemMetrics(SM_CMONITORS), primary_at, names_in_order, 0, error);

    ret = dd_ask(NULL, 0x7fffffff, sizeof(d), 0, &d, &error);
    printf("Window/dd_adapter_far\tret=%d error=%lx cb=%lu name_untouched=%d name_empty=%d string_untouched=%d flags=%08lx id_untouched=%d key_untouched=%d\n",
           ret, error, d.cb, dd_untouched(d.DeviceName, sizeof(d.DeviceName)), d.DeviceName[0] == 0,
           dd_untouched(d.DeviceString, sizeof(d.DeviceString)), d.StateFlags, dd_untouched(d.DeviceID, sizeof(d.DeviceID)),
           dd_untouched(d.DeviceKey, sizeof(d.DeviceKey)));

    /* cb 给各种大小：0、少 1、到 DeviceID 前、到 DeviceKey 前、多 8、很大 */
    static const struct { const char *key; DWORD cb; } cbs[] = {
        { "adapter_cb0", 0 },
        { "adapter_cb_small", 4 },
        { "adapter_cb_before_id", offsetof(DISPLAY_DEVICEW, DeviceID) },
        { "adapter_cb_before_key", offsetof(DISPLAY_DEVICEW, DeviceKey) },
        { "adapter_cb_less1", sizeof(DISPLAY_DEVICEW) - 1 },
        { "adapter_cb_more8", sizeof(DISPLAY_DEVICEW) + 8 },
    };
    for (size_t i = 0; i < sizeof(cbs) / sizeof(cbs[0]); i++) {
        ret = dd_ask(NULL, 0, cbs[i].cb, 0, &d, &error);
        dd_say_device(cbs[i].key, ret, error, &d);
    }

    /* cb 大一些：堆上 1024 字节，看 840 以后写没写。cb 给 0x10000 时真 Windows 栈上、堆上都崩（第一到三版）：
     * 像是照 cb 从它自己那份 840 字节的结构往外拷，拷出了它的栈；所以只问 1024 */
    {
        unsigned char *big = (unsigned char *)HeapAlloc(GetProcessHeap(), 0, 1024);
        if (big) {
            memset(big, 0xa5, 1024);
            ((DISPLAY_DEVICEW *)big)->cb = 1024;
            SetLastError(0xdead);
            ret = EnumDisplayDevicesW(NULL, 0, (DISPLAY_DEVICEW *)big, 0);
            error = GetLastError();
            printf("Window/dd_adapter_cb_1024\tret=%d error=%lx cb=%lu after_untouched=%d\n", ret, error, ((DISPLAY_DEVICEW *)big)->cb,
                   dd_untouched(big + sizeof(DISPLAY_DEVICEW), 1024 - sizeof(DISPLAY_DEVICEW)));
            HeapFree(GetProcessHeap(), 0, big);
        }
    }

    /* 要接口名（EDD_GET_DEVICE_INTERFACE_NAME = 1）：显卡这一层 DeviceID 变不变 */
    DISPLAY_DEVICEW plain;
    dd_ask(NULL, 0, sizeof(plain), 0, &plain, &error);
    ret = dd_ask(NULL, 0, sizeof(d), EDD_GET_DEVICE_INTERFACE_NAME, &d, &error);
    if (ret)
        dd_info("adapter_iface", &d);
    printf("Window/dd_adapter_iface\tret=%d error=%lx id_same=%d id_iface=%d other_same=%d\n", ret, error,
           ret && wcscmp(plain.DeviceID, d.DeviceID) == 0, ret && dd_starts(d.DeviceID, L"\\\\?\\"),
           ret && wcscmp(plain.DeviceName, d.DeviceName) == 0 && wcscmp(plain.DeviceString, d.DeviceString) == 0 &&
               plain.StateFlags == d.StateFlags && wcscmp(plain.DeviceKey, d.DeviceKey) == 0);
    ret = dd_ask(NULL, 0, sizeof(d), 0x80000000, &d, &error);
    printf("Window/dd_adapter_badflags\tret=%d error=%lx\n", ret, error);
}

static void dd_monitors(void)
{
    DISPLAY_DEVICEW d;
    DWORD error;
    WCHAR want[64];
    swprintf(want, 64, L"%ls\\Monitor0", dd_adapter_name);
    BOOL ret = dd_ask(dd_adapter_name, 0, sizeof(d), 0, &d, &error);
    if (ret) {
        dd_info("monitor_0", &d);
        printf("Window/dd_monitor_0\tret=%d error=%lx cb=%lu name_ok=%d string=%d flags=%08lx id_monitor=%d key_class=%d\n", ret, error,
               d.cb, _wcsicmp(want, d.DeviceName) == 0, d.DeviceString[0] != 0, d.StateFlags & 0x0E00003F,
               dd_starts(d.DeviceID, L"MONITOR\\"),
               dd_starts(d.DeviceKey, L"\\Registry\\Machine\\System\\CurrentControlSet\\Control\\Class\\{4d36e96e-e325-11ce-bfc1-08002be10318}\\"));
    } else {
        printf("Window/dd_monitor_0\tret=%d error=%lx\n", ret, error);
    }

    ret = dd_ask(dd_adapter_name, 0, sizeof(d), EDD_GET_DEVICE_INTERFACE_NAME, &d, &error);
    if (ret)
        dd_info("monitor_iface", &d);
    printf("Window/dd_monitor_iface\tret=%d error=%lx id_display=%d id_class=%d\n", ret, error, ret && dd_starts(d.DeviceID, L"\\\\?\\DISPLAY#"),
           ret && dd_ends(d.DeviceID, L"#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"));

    ret = dd_ask(dd_adapter_name, 1, sizeof(d), 0, &d, &error);
    printf("Window/dd_monitor_1\tret=%d error=%lx name_untouched=%d name_empty=%d string_untouched=%d flags=%08lx id_untouched=%d key_untouched=%d\n",
           ret, error, dd_untouched(d.DeviceName, sizeof(d.DeviceName)), d.DeviceName[0] == 0, dd_untouched(d.DeviceString, sizeof(d.DeviceString)),
           d.StateFlags, dd_untouched(d.DeviceID, sizeof(d.DeviceID)), dd_untouched(d.DeviceKey, sizeof(d.DeviceKey)));

    WCHAR lower[32];
    for (int i = 0; i < 32; i++)
        lower[i] = towlower(dd_adapter_name[i]);
    ret = dd_ask(lower, 0, sizeof(d), 0, &d, &error);
    printf("Window/dd_monitor_lower\tret=%d error=%lx name_ok=%d\n", ret, error, ret && _wcsicmp(want, d.DeviceName) == 0);

    static const struct { const char *key; const WCHAR *name; } bad[] = {
        { "monitor_display9", L"\\\\.\\DISPLAY9" },
        { "monitor_noprefix", L"DISPLAY1" },
        { "monitor_empty", L"" },
        { "monitor_of_monitor", NULL },
    };
    for (size_t i = 0; i < sizeof(bad) / sizeof(bad[0]); i++) {
        const WCHAR *name = bad[i].name ? bad[i].name : want;
        ret = dd_ask(name, 0, sizeof(d), 0, &d, &error);
        /* 空串当没给（列显卡）还是当坏名字：看名字是不是显卡的 */
        printf("Window/dd_%s\tret=%d error=%lx is_adapter=%d\n", bad[i].key, ret, error, ret && _wcsicmp(d.DeviceName, dd_adapter_name) == 0);
    }
    ret = dd_ask(dd_adapter_name, 0, 0, 0, &d, &error);
    dd_say_device("monitor_cb0", ret, error, &d);
}

static void dd_sizes(void)
{
    static const struct { const char *key; UINT32 flags; } f[] = {
        { "sizes_active", QDC_ONLY_ACTIVE_PATHS },
        { "sizes_all", QDC_ALL_PATHS },
        { "sizes_database", QDC_DATABASE_CURRENT },
        { "sizes_active_virtual", QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE },
        { "sizes_zero", 0 },
        { "sizes_two_kinds", QDC_ONLY_ACTIVE_PATHS | QDC_ALL_PATHS },
        { "sizes_unknown_bit", QDC_ONLY_ACTIVE_PATHS | 0x1000 },
        { "sizes_virtual_alone", QDC_VIRTUAL_MODE_AWARE },
    };
    UINT32 active_paths = 0;
    for (size_t i = 0; i < sizeof(f) / sizeof(f[0]); i++) {
        UINT32 paths = 0xa5a5a5a5, modes = 0xa5a5a5a5;
        LONG ret = GetDisplayConfigBufferSizes(f[i].flags, &paths, &modes);
        if (i == 0)
            active_paths = paths;
        fprintf(stderr, "info dd_%s paths=%u modes=%u\n", f[i].key, paths, modes);
        if (ret != ERROR_SUCCESS || paths == 0xa5a5a5a5)
            printf("Window/dd_%s\tret=%ld paths=%x modes=%x\n", f[i].key, ret, paths, modes);
        else if (i == 0 || i == 3)
            /* 只要接着的：一台显示器一条，模式是源、目标各一个（看虚拟模式的多出桌面那一个） */
            printf("Window/dd_%s\tret=%ld paths_is_monitors=%d modes_per_path=%u\n", f[i].key, ret,
                   paths == (UINT32)GetSystemMetrics(SM_CMONITORS), paths ? modes / paths : 0);
        else
            printf("Window/dd_%s\tret=%ld paths_at_least_active=%d modes_some=%d\n", f[i].key, ret, paths >= active_paths, modes > 0);
    }
    UINT32 n = 0;
    LONG ret = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, NULL, &n);
    printf("Window/dd_sizes_null_paths\tret=%ld\n", ret);
    ret = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &n, NULL);
    printf("Window/dd_sizes_null_modes\tret=%ld\n", ret);
}

/* QueryDisplayConfig 正好时拿到的，后面的题要用 */
static DISPLAYCONFIG_PATH_INFO dd_path;
static DISPLAYCONFIG_MODE_INFO dd_modes[8];
static int dd_have_path;

static void dd_query(void)
{
    UINT32 paths = 0, modes = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &paths, &modes) != ERROR_SUCCESS || paths == 0 || paths > 8 || modes > 8) {
        printf("Window/dd_query_active\tsizes_failed paths=%u modes=%u\n", paths, modes);
        return;
    }
    DISPLAYCONFIG_PATH_INFO p[8];
    DISPLAYCONFIG_MODE_INFO m[8];
    memset(p, 0xa5, sizeof(p));
    memset(m, 0xa5, sizeof(m));
    UINT32 np = paths, nm = modes;
    LONG ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, p, &nm, m, NULL);
    printf("Window/dd_query_active\tret=%ld paths_same=%d modes_same=%d after_untouched=%d\n", ret, np == paths, nm == modes,
           dd_untouched(&p[np < 8 ? np : 7], np < 8 ? sizeof(p[0]) : 0));
    if (ret != ERROR_SUCCESS)
        return;
    dd_path = p[0];
    memcpy(dd_modes, m, sizeof(m));
    dd_have_path = 1;

    DISPLAYCONFIG_PATH_SOURCE_INFO *s = &p[0].sourceInfo;
    DISPLAYCONFIG_PATH_TARGET_INFO *t = &p[0].targetInfo;
    fprintf(stderr, "info dd_path0 luid=%08lx:%08lx source=%u target=%u tech=%d rotation=%d scaling=%d refresh=%u/%u scan=%d status=%x/%x flags=%x\n",
            (unsigned long)s->adapterId.HighPart, s->adapterId.LowPart, s->id, t->id, t->outputTechnology, t->rotation, t->scaling,
            t->refreshRate.Numerator, t->refreshRate.Denominator, t->scanLineOrdering, s->statusFlags, t->statusFlags, p[0].flags);
    printf("Window/dd_query_path0\tflags=%x source_id=%u source_status=%x luid_some=%d same_luid=%d target_status=%x available=%d rotation=%d scaling=%d refresh_some=%d scan=%d\n",
           p[0].flags, s->id, s->statusFlags, s->adapterId.LowPart != 0 || s->adapterId.HighPart != 0,
           memcmp(&s->adapterId, &t->adapterId, sizeof(LUID)) == 0, t->statusFlags, t->targetAvailable, t->rotation, t->scaling,
           t->refreshRate.Numerator != 0 && t->refreshRate.Denominator != 0, t->scanLineOrdering);

    /* 源、目标的 mode 在哪、种类、号、显卡号和 path 对不对得上；源的大小、格式、位置 */
    UINT32 si = s->modeInfoIdx, ti = t->modeInfoIdx;
    int s_ok = si < nm, t_ok = ti < nm;
    printf("Window/dd_query_modes\tsource_idx_ok=%d target_idx_ok=%d", s_ok, t_ok);
    if (s_ok) {
        DISPLAYCONFIG_MODE_INFO *x = &m[si];
        printf(" source_type=%d source_id_same=%d source_luid_same=%d w_is_screen=%d h_is_screen=%d format=%d pos=%ld,%ld", x->infoType,
               x->id == s->id, memcmp(&x->adapterId, &s->adapterId, sizeof(LUID)) == 0,
               x->sourceMode.width == (UINT32)GetSystemMetrics(SM_CXSCREEN), x->sourceMode.height == (UINT32)GetSystemMetrics(SM_CYSCREEN),
               x->sourceMode.pixelFormat, x->sourceMode.position.x, x->sourceMode.position.y);
    }
    if (t_ok) {
        DISPLAYCONFIG_MODE_INFO *x = &m[ti];
        DISPLAYCONFIG_VIDEO_SIGNAL_INFO *v = &x->targetMode.targetVideoSignalInfo;
        fprintf(stderr, "info dd_target_mode pixel_rate=%llu h=%u/%u v=%u/%u active=%ux%u total=%ux%u standard=%x scan=%d\n",
                (unsigned long long)v->pixelRate, v->hSyncFreq.Numerator, v->hSyncFreq.Denominator, v->vSyncFreq.Numerator,
                v->vSyncFreq.Denominator, v->activeSize.cx, v->activeSize.cy, v->totalSize.cx, v->totalSize.cy,
                v->videoStandard, v->scanLineOrdering);
        printf(" target_type=%d target_id_same=%d target_luid_same=%d active_ge_total=%d", x->infoType, x->id == t->id,
               memcmp(&x->adapterId, &t->adapterId, sizeof(LUID)) == 0, v->activeSize.cx <= v->totalSize.cx && v->activeSize.cy <= v->totalSize.cy);
    }
    printf("\n");

    /* 太小：path 少一条、mode 少一个、都给 0 */
    np = paths - 1;
    nm = modes;
    memset(p, 0xa5, sizeof(p));
    ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, p, &nm, m, NULL);
    printf("Window/dd_query_few_paths\tret=%ld np=%u nm_same=%d untouched=%d\n", ret, np, nm == modes, dd_untouched(p, sizeof(p[0])));
    np = paths;
    nm = modes - 1;
    ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, p, &nm, m, NULL);
    printf("Window/dd_query_few_modes\tret=%ld np_same=%d nm_less=%d\n", ret, np == paths, nm == modes - 1);
    np = paths + 2;
    nm = modes + 2;
    memset(p, 0xa5, sizeof(p));
    ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, p, &nm, m, NULL);
    printf("Window/dd_query_more\tret=%ld np_is_paths=%d nm_is_modes=%d after_untouched=%d\n", ret, np == paths, nm == modes,
           dd_untouched(&p[paths], sizeof(p[0])));

    /* 空指针、给拓扑、坏的标志 */
    np = paths;
    nm = modes;
    ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, NULL, &nm, m, NULL);
    printf("Window/dd_query_null_paths\tret=%ld\n", ret);
    ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, p, &nm, NULL, NULL);
    printf("Window/dd_query_null_modes\tret=%ld\n", ret);
    DISPLAYCONFIG_TOPOLOGY_ID topo = (DISPLAYCONFIG_TOPOLOGY_ID)0xa5a5a5a5;
    np = paths;
    nm = modes;
    ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &np, p, &nm, m, &topo);
    printf("Window/dd_query_active_topology\tret=%ld topo_untouched=%d\n", ret, topo == (DISPLAYCONFIG_TOPOLOGY_ID)0xa5a5a5a5);
    ret = QueryDisplayConfig(0, &np, p, &nm, m, NULL);
    printf("Window/dd_query_zero_flags\tret=%ld\n", ret);

    /* 要虚拟模式（QDC_VIRTUAL_MODE_AWARE）：源的 mode 号换成两半（低 16 位克隆组、高 16 位源 mode 号），多出桌面那一个 */
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE, &paths, &modes) == ERROR_SUCCESS && paths <= 8 && modes <= 8) {
        np = paths;
        nm = modes;
        ret = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE, &np, p, &nm, m, NULL);
        printf("Window/dd_query_virtual\tret=%ld", ret);
        if (ret == ERROR_SUCCESS) {
            printf(" flags=%x types=", p[0].flags);
            for (UINT32 i = 0; i < nm; i++)
                printf("%d", m[i].infoType);
        }
        printf("\n");
    }
}

static void dd_device_info(void)
{
    if (!dd_have_path) {
        printf("Window/dd_info\tno_path\n");
        return;
    }
    DISPLAYCONFIG_SOURCE_DEVICE_NAME src;
    memset(&src, 0xa5, sizeof(src));
    src.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    src.header.size = sizeof(src);
    src.header.adapterId = dd_path.sourceInfo.adapterId;
    src.header.id = dd_path.sourceInfo.id;
    LONG ret = DisplayConfigGetDeviceInfo(&src.header);
    printf("Window/dd_info_source\tret=%ld name_is_adapter=%d\n", ret, ret == 0 && _wcsicmp(src.viewGdiDeviceName, dd_adapter_name) == 0);

    src.header.size = sizeof(src) - 1;
    ret = DisplayConfigGetDeviceInfo(&src.header);
    printf("Window/dd_info_source_small\tret=%ld\n", ret);
    src.header.size = sizeof(src) + 8;
    ret = DisplayConfigGetDeviceInfo(&src.header);
    printf("Window/dd_info_source_big\tret=%ld\n", ret);
    src.header.size = sizeof(src);
    src.header.adapterId.LowPart ^= 0x5a5a;
    ret = DisplayConfigGetDeviceInfo(&src.header);
    printf("Window/dd_info_source_bad_luid\tret=%ld\n", ret);
    src.header.adapterId = dd_path.sourceInfo.adapterId;
    src.header.id = 77;
    ret = DisplayConfigGetDeviceInfo(&src.header);
    printf("Window/dd_info_source_bad_id\tret=%ld\n", ret);

    DISPLAYCONFIG_TARGET_DEVICE_NAME tgt;
    memset(&tgt, 0xa5, sizeof(tgt));
    tgt.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
    tgt.header.size = sizeof(tgt);
    tgt.header.adapterId = dd_path.targetInfo.adapterId;
    tgt.header.id = dd_path.targetInfo.id;
    ret = DisplayConfigGetDeviceInfo(&tgt.header);
    if (ret == 0)
        fprintf(stderr, "info dd_info_target flags=%x tech=%d edid=%04x:%04x connector=%u friendly=%ls path=%ls\n", tgt.flags.value,
                tgt.outputTechnology, tgt.edidManufactureId, tgt.edidProductCodeId, tgt.connectorInstance, tgt.monitorFriendlyDeviceName,
                tgt.monitorDevicePath);
    DISPLAY_DEVICEW mon;
    DWORD error;
    BOOL have_mon = dd_ask(dd_adapter_name, 0, sizeof(mon), EDD_GET_DEVICE_INTERFACE_NAME, &mon, &error);
    printf("Window/dd_info_target\tret=%ld tech_same=%d friendly_len_ok=%d path_is_monitor_iface=%d\n", ret,
           ret == 0 && tgt.outputTechnology == dd_path.targetInfo.outputTechnology, ret == 0 && dd_wlen(tgt.monitorFriendlyDeviceName, 64) < 64,
           ret == 0 && have_mon && _wcsicmp(tgt.monitorDevicePath, mon.DeviceID) == 0);

    DISPLAYCONFIG_ADAPTER_NAME ad;
    memset(&ad, 0xa5, sizeof(ad));
    ad.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME;
    ad.header.size = sizeof(ad);
    ad.header.adapterId = dd_path.sourceInfo.adapterId;
    ad.header.id = 0;
    ret = DisplayConfigGetDeviceInfo(&ad.header);
    if (ret == 0)
        fprintf(stderr, "info dd_info_adapter path=%ls\n", ad.adapterDevicePath);
    printf("Window/dd_info_adapter\tret=%ld path_iface=%d path_display_class=%d\n", ret, ret == 0 && dd_starts(ad.adapterDevicePath, L"\\\\?\\"),
           ret == 0 && dd_ends(ad.adapterDevicePath, L"#{5b45201d-f2f2-4f3b-85bb-30ff1f953599}"));

    DISPLAYCONFIG_DEVICE_INFO_HEADER h;
    memset(&h, 0, sizeof(h));
    h.type = (DISPLAYCONFIG_DEVICE_INFO_TYPE)0;
    h.size = sizeof(h);
    h.adapterId = dd_path.sourceInfo.adapterId;
    ret = DisplayConfigGetDeviceInfo(&h);
    printf("Window/dd_info_type0\tret=%ld\n", ret);
    h.type = (DISPLAYCONFIG_DEVICE_INFO_TYPE)0x7f;
    ret = DisplayConfigGetDeviceInfo(&h);
    printf("Window/dd_info_type_unknown\tret=%ld\n", ret);
}

static void dd_kmt(void)
{
    HMODULE gdi = GetModuleHandleW(L"gdi32.dll");
    dd_open_luid_fn open_luid = gdi ? (dd_open_luid_fn)(void *)GetProcAddress(gdi, "D3DKMTOpenAdapterFromLuid") : NULL;
    dd_open_gdi_fn open_gdi = gdi ? (dd_open_gdi_fn)(void *)GetProcAddress(gdi, "D3DKMTOpenAdapterFromGdiDisplayName") : NULL;
    dd_close_fn close_adapter = gdi ? (dd_close_fn)(void *)GetProcAddress(gdi, "D3DKMTCloseAdapter") : NULL;
    printf("Window/dd_kmt_exports\tluid=%d gdi=%d close=%d\n", open_luid != NULL, open_gdi != NULL, close_adapter != NULL);
    if (!open_luid || !open_gdi || !close_adapter || !dd_have_path)
        return;

    dd_open_luid o;
    memset(&o, 0xa5, sizeof(o));
    o.AdapterLuid = dd_path.sourceInfo.adapterId;
    LONG s = open_luid(&o);
    printf("Window/dd_kmt_open_luid\tstatus=%08lx handle_some=%d", (unsigned long)s, s == 0 && o.hAdapter != 0 && o.hAdapter != 0xa5a5a5a5);
    if (s == 0) {
        dd_open_luid again;
        again.AdapterLuid = o.AdapterLuid;
        LONG s2 = open_luid(&again);
        printf(" second=%08lx handle_differs=%d", (unsigned long)s2, s2 == 0 && again.hAdapter != o.hAdapter);
        dd_close c = { again.hAdapter };
        if (s2 == 0)
            close_adapter(&c);
        c.hAdapter = o.hAdapter;
        LONG cs = close_adapter(&c);
        LONG cs2 = close_adapter(&c);
        printf(" close=%08lx close_again=%08lx", (unsigned long)cs, (unsigned long)cs2);
    }
    printf("\n");

    memset(&o, 0xa5, sizeof(o));
    o.AdapterLuid.LowPart = 0x5a5a5a5a;
    o.AdapterLuid.HighPart = 0x5a5a;
    s = open_luid(&o);
    printf("Window/dd_kmt_open_bad_luid\tstatus=%08lx untouched=%d\n", (unsigned long)s, o.hAdapter == 0xa5a5a5a5);
    dd_close c = { 0 };
    s = close_adapter(&c);
    printf("Window/dd_kmt_close_zero\tstatus=%08lx\n", (unsigned long)s);

    dd_open_gdi g;
    memset(&g, 0xa5, sizeof(g));
    memcpy(g.DeviceName, dd_adapter_name, sizeof(g.DeviceName));
    s = open_gdi(&g);
    printf("Window/dd_kmt_open_gdi\tstatus=%08lx handle_some=%d luid_same=%d source_same=%d\n", (unsigned long)s,
           s == 0 && g.hAdapter != 0 && g.hAdapter != 0xa5a5a5a5, s == 0 && memcmp(&g.AdapterLuid, &dd_path.sourceInfo.adapterId, sizeof(LUID)) == 0,
           s == 0 && g.VidPnSourceId == dd_path.sourceInfo.id);
    if (s == 0) {
        c.hAdapter = g.hAdapter;
        close_adapter(&c);
    }
    memset(&g, 0xa5, sizeof(g));
    memcpy(g.DeviceName, L"\\\\.\\DISPLAY9", sizeof(L"\\\\.\\DISPLAY9"));
    s = open_gdi(&g);
    printf("Window/dd_kmt_open_gdi_bad\tstatus=%08lx\n", (unsigned long)s);
}

static void probe_display(void)
{
    dd_adapters();
    dd_monitors();
    dd_sizes();
    dd_query();
    dd_device_info();
    dd_kmt();
}

#undef printf
