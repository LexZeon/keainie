/* SPDX-License-Identifier: MIT
 * 问真 Windows：这台机器有哪些网卡、各有什么地址、往外走哪一块（文档「IP Helper」）。
 * 每台机器的网卡不一样，所以只印不随机器变的：环回那一块整个印；往外走的那一块（没有名字叫「主」的，
 * 用 UDP 套接字连一个文档专用的地址 192.0.2.1 选路找出来，不发包）只印类型、标志、几处对不对得上。
 * InitializeIpInterfaceEntry、InitializeUnicastIpAddressEntry 借来的 iphlpapi 没有，这里自己清零。
 *   x86_64-w64-mingw32-gcc -O1 -o adapters.exe q_adapters.c -lws2_32 -liphlpapi
 */
#define _WIN32_WINNT 0x0A00
#include <winsock2.h>
#include <ws2tcpip.h>
#include <iphlpapi.h>
#include <netioapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>

static void line(const char *name, const char *format, ...)
{
    va_list v; va_start(v, format); printf("Adapters/%s\t", name); vprintf(format, v); va_end(v); putchar('\n'); fflush(stdout);
}
static const char *show(const struct sockaddr *a)
{
    static char b[4][64]; static int n; char *t = b[n++ & 3]; *t = 0;
    if (!a) return "none";
    if (a->sa_family == AF_INET) inet_ntop(AF_INET, &((struct sockaddr_in *)a)->sin_addr, t, 64);
    else if (a->sa_family == AF_INET6) inet_ntop(AF_INET6, &((struct sockaddr_in6 *)a)->sin6_addr, t, 64);
    else snprintf(t, 64, "family=%d", a->sa_family);
    return t;
}
static const char *life(ULONG seconds) { return seconds == 0xffffffff ? "forever" : seconds ? "some" : "0"; }

static IP_ADAPTER_ADDRESSES *adapters(ULONG family, ULONG flags)
{
    ULONG size = 0; IP_ADAPTER_ADDRESSES *list = NULL; DWORD e;
    while ((e = GetAdaptersAddresses(family, flags, NULL, list, &size)) == ERROR_BUFFER_OVERFLOW) list = calloc(1, size += 4096);
    if (e) { line("adapters_error", "%lu", e); return NULL; }
    return list;
}

/* 往外走的本机地址 */
static IN_ADDR outside(void)
{
    struct sockaddr_in a = {0}, me = {0}; int n = sizeof me; SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    a.sin_family = AF_INET; a.sin_port = htons(9); inet_pton(AF_INET, "192.0.2.1", &a.sin_addr);
    if (connect(s, (struct sockaddr *)&a, sizeof a)) line("outside_connect", "%d", WSAGetLastError());
    getsockname(s, (struct sockaddr *)&me, &n); closesocket(s);
    return me.sin_addr;
}

static int is_guid(const char *t) { return strlen(t) == 38 && t[0] == '{' && t[37] == '}' && t[9] == '-' && t[24] == '-'; }

static void unicast(const char *name, IP_ADAPTER_UNICAST_ADDRESS *u, int whole)
{
    line(name, "%s/%u prefix=%d suffix=%d dad=%d valid=%s preferred=%s lease=%s flags=%lx", whole ? show(u->Address.lpSockaddr) : "",
         whole || u->OnLinkPrefixLength > 32 ? u->OnLinkPrefixLength : 0, u->PrefixOrigin, u->SuffixOrigin, u->DadState,
         life(u->ValidLifetime), life(u->PreferredLifetime), life(u->LeaseLifetime), u->Flags);
}

static NET_LUID main_luid; static ULONG main_index; static char main_name[64]; static WCHAR main_alias[128];

static void list_adapters(IN_ADDR me)
{
    IP_ADAPTER_ADDRESSES *all = adapters(AF_UNSPEC, GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS), *a; int loops = 0, mains = 0;
    for (a = all; a; a = a->Next) {
        IP_ADAPTER_UNICAST_ADDRESS *u; IP_ADAPTER_PREFIX *p; IP_ADAPTER_MULTICAST_ADDRESS *m; char name[64]; int n = 0, mine = 0;
        for (u = a->FirstUnicastAddress; u; u = u->Next)
            if (u->Address.lpSockaddr->sa_family == AF_INET && ((struct sockaddr_in *)u->Address.lpSockaddr)->sin_addr.s_addr == me.s_addr) mine = 1;
        if (a->IfType == IF_TYPE_SOFTWARE_LOOPBACK) {
            loops++;
            line("loop", "index=%lu index6=%lu length=%lu friendly=%ls description=%ls suffix=%ls guid=%d", a->IfIndex, a->Ipv6IfIndex, a->Length, a->FriendlyName, a->Description, a->DnsSuffix, is_guid(a->AdapterName));
            line("loop_state", "status=%d flags=%lx mtu=%lx mac=%lu tx=%llx rx=%llx", a->OperStatus, a->Flags, a->Mtu, a->PhysicalAddressLength, a->TransmitLinkSpeed, a->ReceiveLinkSpeed);
            line("loop_metric", "v4=%lu v6=%lu", a->Ipv4Metric, a->Ipv6Metric);
            line("loop_luid", "type=%d index=%d compartment=%lu connection=%d tunnel=%d", (int)a->Luid.Info.IfType, (int)a->Luid.Info.NetLuidIndex, a->CompartmentId, a->ConnectionType, a->TunnelType);
            for (u = a->FirstUnicastAddress; u; u = u->Next) { snprintf(name, sizeof name, "loop_unicast_%s", u->Address.lpSockaddr->sa_family == AF_INET ? "v4" : "v6"); unicast(name, u, 1); }
            for (p = a->FirstPrefix; p; p = p->Next) { snprintf(name, sizeof name, "loop_prefix_%d", n++); line(name, "%s/%lu", show(p->Address.lpSockaddr), p->PrefixLength); }
            for (n = 0, m = a->FirstMulticastAddress; m; m = m->Next) n++;
            line("loop_multicast", "some=%d", n > 0);
            line("loop_gateway", "%d", a->FirstGatewayAddress != NULL);
            line("loop_wins", "%d", a->FirstWinsServerAddress != NULL);
        }
        if (mine) {
            mains++; main_luid = a->Luid; main_index = a->IfIndex; snprintf(main_name, sizeof main_name, "%s", a->AdapterName); wcsncpy(main_alias, a->FriendlyName, 127);
            line("main", "type=%s status=%d mac=%lu guid=%d luid_type=%d same_index=%d friendly=%d description=%d", a->IfType == 6 || a->IfType == 71 ? "card" : "other", a->OperStatus, a->PhysicalAddressLength,
                 is_guid(a->AdapterName), (int)a->Luid.Info.IfType == (int)a->IfType, a->Ipv6IfIndex == a->IfIndex || !a->Ipv6IfIndex, a->FriendlyName[0] != 0, a->Description[0] != 0);
            line("main_flags", "v4=%d v6=%d dhcp=%d receive_only=%d no_multicast=%d", !!(a->Flags & 0x80), !!(a->Flags & 0x100), !!(a->Flags & 4), !!(a->Flags & 8), !!(a->Flags & 0x10));
            line("main_state", "mtu=%d tx=%d rx=%d compartment=%lu connection=%d tunnel=%d", a->Mtu >= 1280 && a->Mtu <= 9000, a->TransmitLinkSpeed > 0, a->ReceiveLinkSpeed > 0, a->CompartmentId, a->ConnectionType, a->TunnelType);
            for (u = a->FirstUnicastAddress; u; u = u->Next) if (u->Address.lpSockaddr->sa_family == AF_INET) { unicast("main_unicast_v4", u, 0); break; }
            line("main_gateway", "%d", a->FirstGatewayAddress != NULL);
            line("main_dns", "%d", a->FirstDnsServerAddress != NULL);
            line("main_dhcp_server", "%d", a->Dhcpv4Server.iSockaddrLength > 0);
        }
    }
    line("loops", "%d", loops); line("mains", "%d", mains);
    for (all = adapters(AF_INET, 0), a = all, loops = 0; a; a = a->Next) { IP_ADAPTER_UNICAST_ADDRESS *u; for (u = a->FirstUnicastAddress; u; u = u->Next) loops += u->Address.lpSockaddr->sa_family != AF_INET; }
    line("only_v4_others", "%d", loops);
    for (a = all; a; a = a->Next) if (a->Luid.Value == main_luid.Value) line("no_gateway_flag", "%d prefixes=%d", a->FirstGatewayAddress != NULL, a->FirstPrefix != NULL);
    for (a = adapters(AF_INET, GAA_FLAG_SKIP_UNICAST | GAA_FLAG_SKIP_FRIENDLY_NAME); a; a = a->Next) if (a->Luid.Value == main_luid.Value) line("skipped", "unicast=%d friendly=%d", a->FirstUnicastAddress != NULL, a->FriendlyName != NULL && a->FriendlyName[0]);
}

static void entry2(const char *name, NET_LUID luid, int whole)
{
    MIB_IF_ROW2 r = {0}; DWORD e; char b[80]; r.InterfaceLuid = luid; e = GetIfEntry2(&r);
    if (e) { line(name, "error=%lu", e); return; }
    if (whole) line(name, "index=%lu alias=%ls description=%ls", r.InterfaceIndex, r.Alias, r.Description);
    else line(name, "index=%d alias=%d", r.InterfaceIndex == main_index, !wcscmp(r.Alias, main_alias));
    snprintf(b, sizeof b, "%s_kind", name);
    line(b, "tunnel=%d access=%d direction=%d admin=%d oper=%d media=%d connection=%d", r.TunnelType, r.AccessType, r.DirectionType, r.AdminStatus, r.OperStatus, r.MediaConnectState, r.ConnectionType);
    snprintf(b, sizeof b, "%s_medium", name);
    line(b, "medium=%d physical=%d mac=%lu permanent_same=%d", r.MediaType, r.PhysicalMediumType, r.PhysicalAddressLength, !memcmp(r.PhysicalAddress, r.PermanentPhysicalAddress, sizeof r.PhysicalAddress));
    snprintf(b, sizeof b, "%s_bits", name);
    line(b, "hardware=%d filter=%d connector=%d not_auth=%d not_media=%d paused=%d low=%d end=%d", r.InterfaceAndOperStatusFlags.HardwareInterface, r.InterfaceAndOperStatusFlags.FilterInterface, r.InterfaceAndOperStatusFlags.ConnectorPresent,
         r.InterfaceAndOperStatusFlags.NotAuthenticated, r.InterfaceAndOperStatusFlags.NotMediaConnected, r.InterfaceAndOperStatusFlags.Paused, r.InterfaceAndOperStatusFlags.LowPower, r.InterfaceAndOperStatusFlags.EndPointInterface);
    snprintf(b, sizeof b, "%s_traffic", name);
    line(b, "in=%d out=%d", r.InOctets > 0, r.OutOctets > 0);
}

static void ip_interface(const char *name, NET_LUID luid, ADDRESS_FAMILY family, int whole)
{
    MIB_IPINTERFACE_ROW r; DWORD e; memset(&r, 0, sizeof r); r.InterfaceLuid = luid; r.Family = family; e = GetIpInterfaceEntry(&r);
    if (e) { line(name, "error=%lu", e); return; }
    if (whole) line(name, "index=%lu mtu=%lx metric=%lu automatic=%d connected=%d forwarding=%d dad=%lu advertising=%d prefix=%lu", r.InterfaceIndex, r.NlMtu, r.Metric, r.UseAutomaticMetric, r.Connected, r.ForwardingEnabled, r.DadTransmits, r.AdvertisingEnabled, r.SitePrefixLength);
    else line(name, "index=%d mtu=%d metric=%d connected=%d forwarding=%d", r.InterfaceIndex == main_index, r.NlMtu >= 1280 && r.NlMtu <= 9000, r.Metric > 0, r.Connected, r.ForwardingEnabled);
}

/* 微软公开文档「ZwQueryVolumeInformationFile」第 4 类 FILE_FS_DEVICE_INFORMATION：类型、特性 */
typedef struct { union { LONG Status; PVOID Pointer; } u; ULONG_PTR Information; } STATUS_BLOCK;
static void device_numbers(const char *name, HANDLE h)
{
    LONG (WINAPI *query)(HANDLE, STATUS_BLOCK *, PVOID, ULONG, int) = (void *)GetProcAddress(GetModuleHandleA("ntdll"), "NtQueryVolumeInformationFile");
    ULONG got[2] = {0}; STATUS_BLOCK io = {{0}}; LONG status = query(h, &io, got, sizeof got, 4);
    line(name, "%lx type=%lx characteristics=%lx", status, got[0], got[1]);
}

static VOID WINAPI called(PVOID context, PMIB_IPINTERFACE_ROW row, MIB_NOTIFICATION_TYPE type) { int *got = context; got[0]++; got[1] = type; got[2] = row != NULL; }
static VOID WINAPI address_called(PVOID context, PMIB_UNICASTIPADDRESS_ROW row, MIB_NOTIFICATION_TYPE type) { int *got = context; got[0]++; got[1] = type; got[2] = row != NULL; }

int main(void)
{
    WSADATA data; IN_ADDR me, there, here; DWORD e, index = 0; char text[128]; WCHAR wide[300]; ULONG size; unsigned i; int n;
    WSAStartup(0x202, &data);
    me = outside(); inet_pton(AF_INET, "192.0.2.1", &there); inet_pton(AF_INET, "127.0.0.1", &here);
    list_adapters(me);

    { NET_LUID loop = {0}; NET_LUID back = {0}; GUID g; ULONG at = 0;
      e = ConvertInterfaceIndexToLuid(1, &loop); line("index_to_luid", "%lu same=%d", e, loop.Info.IfType == 24);
      e = ConvertInterfaceIndexToLuid(main_index, &back); line("index_to_luid_main", "%lu same=%d", e, back.Value == main_luid.Value);
      e = ConvertInterfaceIndexToLuid(0x7ffffff0, &back); line("index_to_luid_bad", "%lu", e);
      e = ConvertInterfaceLuidToIndex(&main_luid, &at); line("luid_to_index", "%lu same=%d", e, at == main_index);
      e = ConvertInterfaceLuidToNameA(&loop, text, sizeof text); line("loop_name", "%lu %s", e, e ? "" : text);
      e = ConvertInterfaceLuidToAlias(&loop, wide, 256); line("loop_alias", "%lu %ls", e, e ? L"" : wide);
      e = ConvertInterfaceLuidToGuid(&main_luid, &g); snprintf(text, sizeof text, "{%08lX-%04X-%04X-%02X%02X-%02X%02X%02X%02X%02X%02X}", g.Data1, g.Data2, g.Data3, g.Data4[0], g.Data4[1], g.Data4[2], g.Data4[3], g.Data4[4], g.Data4[5], g.Data4[6], g.Data4[7]);
      line("luid_to_guid", "%lu same=%d", e, !_stricmp(text, main_name));
      e = ConvertInterfaceGuidToLuid(&g, &back); line("guid_to_luid", "%lu same=%d", e, back.Value == main_luid.Value);
      e = ConvertInterfaceAliasToLuid(main_alias, &back); line("alias_to_luid", "%lu same=%d", e, back.Value == main_luid.Value);
      line("name_to_index", "same=%d", if_indextoname(main_index, text) && if_nametoindex(text) == main_index);
      entry2("loop_entry2", loop, 1); entry2("main_entry2", main_luid, 0);
      ip_interface("loop_interface4", loop, AF_INET, 1); ip_interface("loop_interface6", loop, AF_INET6, 1); ip_interface("main_interface4", main_luid, AF_INET, 0); }

    { MIB_IFTABLE *t = calloc(1, size = 400000); int loops = 0, mains = 0; e = GetIfTable(t, &size, TRUE); line("if_table", "%lu", e);
      for (i = 0; !e && i < t->dwNumEntries; i++) { MIB_IFROW *r = &t->table[i];
          if (r->dwType == 24 && !loops++) line("if_table_loop", "index=%lu mtu=%lx speed=%lu mac=%lu admin=%lu oper=%lu description=%.*s name=%d", r->dwIndex, r->dwMtu, r->dwSpeed, r->dwPhysAddrLen, r->dwAdminStatus, r->dwOperStatus, (int)r->dwDescrLen, r->bDescr, r->wszName[0] != 0);
          if (r->dwIndex == main_index) { mains++; line("if_table_main", "mac=%lu admin=%lu oper=%lu", r->dwPhysAddrLen, r->dwAdminStatus, r->dwOperStatus); } }
      line("if_table_found", "loop=%d main=%d", loops > 0, mains); }
    { MIB_IPADDRTABLE *t = calloc(1, size = 100000); e = GetIpAddrTable(t, &size, TRUE); line("addr_table", "%lu", e);
      for (i = 0; !e && i < t->dwNumEntries; i++) { MIB_IPADDRROW *r = &t->table[i];
          if (r->dwAddr == here.s_addr) line("addr_table_loop", "index=%lu mask=%08lx broadcast=%lu reassembly=%lu type=%x", r->dwIndex, r->dwMask, r->dwBCastAddr, r->dwReasmSize, r->wType);
          if (r->dwAddr == me.s_addr) line("addr_table_main", "index=%d mask=%d broadcast=%lu reassembly=%lu type=%x", r->dwIndex == main_index, r->dwMask != 0, r->dwBCastAddr, r->dwReasmSize, r->wType & 0xff7f); } }
    e = GetBestInterface(there.s_addr, &index); line("best_interface", "%lu main=%d", e, index == main_index);
    e = GetBestInterface(here.s_addr, &index); line("best_interface_loop", "%lu %lu", e, index);
    { MIB_IPFORWARDROW r = {0}; e = GetBestRoute(there.s_addr, 0, &r); line("best_route", "%lu to=%lu mask=%lu via=%d index=%d type=%lu protocol=%lu metric=%d", e, r.dwForwardDest, r.dwForwardMask, r.dwForwardNextHop != 0, r.dwForwardIfIndex == main_index, r.dwForwardType, r.dwForwardProto, r.dwForwardMetric1 > 0); }
    { SOCKADDR_INET to = {0}, from = {0}; MIB_IPFORWARD_ROW2 r; to.Ipv4.sin_family = AF_INET; to.Ipv4.sin_addr = there; memset(&r, 0, sizeof r);
      e = GetBestRoute2(NULL, 0, NULL, &to, 0, &r, &from); line("best_route2", "%lu prefix=%d from=%d index=%d", e, r.DestinationPrefix.PrefixLength, from.Ipv4.sin_addr.s_addr == me.s_addr, r.InterfaceIndex == main_index); }
    { MIB_IPFORWARD_TABLE2 *t = NULL; int whole = 0; e = GetIpForwardTable2(AF_INET, &t); line("routes", "%lu", e);
      for (i = 0; !e && i < t->NumEntries; i++) { MIB_IPFORWARD_ROW2 *r = &t->Table[i]; char name[96];
          if (r->InterfaceLuid.Info.IfType == 24) { snprintf(name, sizeof name, "route_%s_%d", show((struct sockaddr *)&r->DestinationPrefix.Prefix), r->DestinationPrefix.PrefixLength);
              line(name, "via=%s index=%lu metric=%lu protocol=%d loopback=%d autoconf=%d publish=%d immortal=%d origin=%d valid=%s", show((struct sockaddr *)&r->NextHop), r->InterfaceIndex, r->Metric, r->Protocol, r->Loopback, r->AutoconfigureAddress, r->Publish, r->Immortal, r->Origin, life(r->ValidLifetime)); }
          else if (!r->DestinationPrefix.PrefixLength && r->InterfaceIndex == main_index) whole = 1; }
      line("route_default", "%d", whole); }
    { MIB_UNICASTIPADDRESS_TABLE *t = NULL; e = GetUnicastIpAddressTable(AF_UNSPEC, &t); line("unicast_table", "%lu", e);
      for (i = 0, n = 0; !e && i < t->NumEntries; i++) { MIB_UNICASTIPADDRESS_ROW *r = &t->Table[i];
          if (r->InterfaceLuid.Info.IfType == 24) { snprintf(text, sizeof text, "unicast_%s", show((struct sockaddr *)&r->Address)); line(text, "index=%lu prefix=%d suffix=%d length=%d dad=%d skip=%d scope=%lx", r->InterfaceIndex, r->PrefixOrigin, r->SuffixOrigin, r->OnLinkPrefixLength, r->DadState, r->SkipAsSource, r->ScopeId.Value); }
          else if (r->Address.si_family == AF_INET && r->Address.Ipv4.sin_addr.s_addr == me.s_addr) n++; }
      line("unicast_main", "%d", n); }
    { MIB_UNICASTIPADDRESS_ROW r; memset(&r, 0, sizeof r); r.InterfaceIndex = 1; r.Address.Ipv4.sin_family = AF_INET; r.Address.Ipv4.sin_addr = here; e = GetUnicastIpAddressEntry(&r); line("unicast_entry", "%lu length=%d", e, r.OnLinkPrefixLength);
      memset(&r, 0, sizeof r); r.InterfaceIndex = 1; r.Address.Ipv4.sin_family = AF_INET; r.Address.Ipv4.sin_addr = there; e = GetUnicastIpAddressEntry(&r); line("unicast_entry_missing", "%lu", e); }
    { IP_ADAPTER_INFO *t = calloc(1, size = 100000), *a; int loops = 0; e = GetAdaptersInfo(t, &size); line("info", "%lu", e);
      for (a = e ? NULL : t; a; a = a->Next) { loops += a->Type == 24; if (a->Index == main_index) line("info_main", "type=%d mac=%u address=%d gateway=%d mask=%d same_name=%d", a->Type == 6 || a->Type == 71, a->AddressLength, inet_addr(a->IpAddressList.IpAddress.String) == me.s_addr, inet_addr(a->GatewayList.IpAddress.String) != 0, a->IpAddressList.IpMask.String[0] == '2', !_stricmp(a->AdapterName, main_name)); }
      line("info_loops", "%d", loops); }
    { FIXED_INFO *t = calloc(1, size = 20000); e = GetNetworkParams(t, &size); gethostname(text, sizeof text); line("params", "%lu host=%d routing=%u proxy=%u dns=%d", e, !_stricmp(t->HostName, text), t->EnableRouting, t->EnableProxy, t->DnsServerList.IpAddress.String[0] != 0); }
    { DWORD count = 0; e = GetNumberOfInterfaces(&count); line("interfaces", "%lu some=%d", e, count >= 2); }
    { MIB_IPNET_TABLE2 *t = NULL; e = GetIpNetTable2(AF_INET, &t); line("neighbours", "%lu", e == ERROR_NOT_FOUND ? 0 : e); }

    /* 网卡、地址变了告诉一声：先等着，撤掉 */
    { OVERLAPPED o = {0}; HANDLE h = NULL; DWORD got = 0; o.hEvent = CreateEventA(NULL, TRUE, FALSE, NULL);
      e = NotifyAddrChange(&h, &o); line("notify", "%lu handle=%d", e, h != NULL); line("notify_waiting", "%lu", WaitForSingleObject(o.hEvent, 100));
      SetLastError(0); n = CancelIPChangeNotify(&o); line("notify_cancel", "%d error=%lu", n, n ? 0 : GetLastError()); line("notify_cancelled", "%lu", WaitForSingleObject(o.hEvent, 2000));
      n = GetOverlappedResult(h, &o, &got, FALSE); line("notify_result", "%d error=%lu", n, n ? 0 : GetLastError()); }
    { HANDLE h = NULL; int got[3] = {0}; e = NotifyIpInterfaceChange(AF_UNSPEC, called, got, TRUE, &h); Sleep(200); line("notify_interface", "%lu handle=%d calls=%d type=%d row=%d", e, h != NULL, got[0], got[1], got[2]); line("notify_interface_cancel", "%lu", h ? CancelMibChangeNotify2(h) : 0); }
    { HANDLE h = NULL; int got[3] = {0}; e = NotifyUnicastIpAddressChange(AF_INET, address_called, got, FALSE, &h); Sleep(50); line("notify_address", "%lu handle=%d calls=%d", e, h != NULL, got[0]); if (h) CancelMibChangeNotify2(h); }

    /* 自己的套接字在不在表里 */
    { SOCKET s = socket(AF_INET, SOCK_STREAM, 0), u = socket(AF_INET, SOCK_DGRAM, 0); struct sockaddr_in a = {0}, b = {0}; MIB_TCPTABLE_OWNER_PID *t = calloc(1, size = 400000); MIB_UDPTABLE_OWNER_PID *v; int an = sizeof a, bn = sizeof b;
      a.sin_family = b.sin_family = AF_INET; a.sin_addr = b.sin_addr = here; bind(s, (struct sockaddr *)&a, sizeof a); listen(s, 1); bind(u, (struct sockaddr *)&b, sizeof b); getsockname(s, (struct sockaddr *)&a, &an); getsockname(u, (struct sockaddr *)&b, &bn);
      e = GetExtendedTcpTable(t, &size, FALSE, AF_INET, TCP_TABLE_OWNER_PID_ALL, 0);
      for (i = 0, n = 0; !e && i < t->dwNumEntries; i++) if ((u_short)t->table[i].dwLocalPort == a.sin_port && t->table[i].dwLocalAddr == here.s_addr) { n++; line("tcp_mine", "state=%lu pid=%d remote=%lu", t->table[i].dwState, t->table[i].dwOwningPid == GetCurrentProcessId(), t->table[i].dwRemoteAddr); }
      line("tcp_table", "%lu found=%d", e, n);
      v = calloc(1, size = 400000); e = GetExtendedUdpTable(v, &size, FALSE, AF_INET, UDP_TABLE_OWNER_PID, 0);
      for (i = 0, n = 0; !e && i < v->dwNumEntries; i++) if ((u_short)v->table[i].dwLocalPort == b.sin_port && v->table[i].dwLocalAddr == here.s_addr) { n++; line("udp_mine", "pid=%d", v->table[i].dwOwningPid == GetCurrentProcessId()); }
      line("udp_table", "%lu found=%d", e, n); }
    /* 设备自己：借来的 nsi.dll 打开的就是它（iphlpapi 问的都经它） */
    { DWORD want[] = {0, GENERIC_READ | GENERIC_WRITE}, got = 0; BYTE b[16] = {0};
      for (i = 0; i < 2; i++) { char name[40]; HANDLE h; SetLastError(0); h = CreateFileW(L"\\\\.\\Nsi", want[i], FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
          snprintf(name, sizeof name, "device_open_%lx", want[i]); line(name, "%d error=%lu", h != INVALID_HANDLE_VALUE, GetLastError()); if (h == INVALID_HANDLE_VALUE) continue;
          snprintf(name, sizeof name, "device_type_%lx", want[i]); SetLastError(0); e = GetFileType(h); line(name, "%lu error=%lu", e, GetLastError());
          SetLastError(0); n = ReadFile(h, b, 4, &got, NULL); snprintf(name, sizeof name, "device_read_%lx", want[i]); line(name, "%d got=%lu error=%lu", n, got, GetLastError());
          SetLastError(0); n = WriteFile(h, b, 4, &got, NULL); snprintf(name, sizeof name, "device_write_%lx", want[i]); line(name, "%d got=%lu error=%lu", n, got, GetLastError());
          snprintf(name, sizeof name, "device_numbers_%lx", want[i]); device_numbers(name, h);
          SetLastError(0); n = GetFileSize(h, NULL); snprintf(name, sizeof name, "device_size_%lx", want[i]); line(name, "%x error=%lu", n, GetLastError());
          CloseHandle(h); } }
    line("end", "1");
    return 0;
}
