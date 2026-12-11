/*
 * Probe driver: checks what ZwQuerySystemInformation(SystemModuleInformation
 * and SystemModuleInformationEx) tells a driver about the loaded kernel modules.
 *
 * Copyright 2026 Keainie contributors
 *
 * This library is free software; you can redistribute it and/or
 * modify it under the terms of the GNU Lesser General Public
 * License as published by the Free Software Foundation; either
 * version 2.1 of the License, or (at your option) any later version.
 *
 * This library is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
 * Lesser General Public License for more details.
 *
 * You should have received a copy of the GNU Lesser General Public
 * License along with this library; if not, write to the Free Software
 * Foundation, Inc., 51 Franklin St, Fifth Floor, Boston, MA 02110-1301, USA
 */

/*
 * Keainie ADR 0093.  Like a real driver it imports nothing but ntoskrnl.exe
 * (Wine treats a native image that imports kernel32 or ntdll as a plain DLL).
 * Load it as a kernel service (sc create ... type= kernel, sc start) with
 * WINEDEBUG=warn+debugstr and read the "keainie-kmod" lines: DbgPrint ends up there.
 */

#include <stdarg.h>
#include "ntstatus.h"
#define WIN32_NO_STATUS
#include "windef.h"
#include "winternl.h"
#include "ddk/wdm.h"

#include <string.h>
BOOLEAN WINAPI MmIsAddressValid( void * );
void * WINAPI RtlPcToFileHeader( void *, void ** );

static NTSTATUS (WINAPI *pZwQuerySystemInformation)( SYSTEM_INFORMATION_CLASS, void *, ULONG, ULONG * );
static int failures, checks;

static void check( BOOL ok, const char *label, const char *what )
{
    checks++;
    if (!ok) failures++;
    DbgPrint( "keainie-kmod %s: %s: %s\n", ok ? "PASS" : "FAIL", label, what );
}

static BOOL ends_with( const char *name, const char *tail )
{
    size_t n = strlen( name ), t = strlen( tail );
    return n >= t && !_stricmp( name + n - t, tail );
}

static IMAGE_NT_HEADERS *headers( void *base )
{
    if (!base || !MmIsAddressValid( base )) return NULL;
    return RtlImageNtHeader( base );
}

static void *routine( const WCHAR *name )
{
    UNICODE_STRING str;

    RtlInitUnicodeString( &str, name );
    return MmGetSystemRoutineAddress( &str );
}

static void check_list( RTL_PROCESS_MODULE_INFORMATION **mods, ULONG count, DRIVER_OBJECT *driver,
                        const char *label )
{
    void *ntoskrnl = NULL, *in_ntoskrnl = routine( L"IoCreateDevice" );
    BOOL self = FALSE, sizes = TRUE, kernel_only = TRUE;
    int hal_index = -1;
    ULONG i;

    RtlPcToFileHeader( in_ntoskrnl, &ntoskrnl );
    for (i = 0; i < count; i++)
    {
        RTL_PROCESS_MODULE_INFORMATION *m = mods[i];
        IMAGE_NT_HEADERS *nt = headers( m->ImageBaseAddress );
        const char *name = (const char *)m->Name;

        DbgPrint( "keainie-kmod %s %lu: base %p size %#lx order %u name %s\n", label, i,
                  m->ImageBaseAddress, m->ImageSize, m->LoadOrderIndex, name );
        if (!nt || nt->OptionalHeader.SizeOfImage != m->ImageSize) sizes = FALSE;
        if (m->ImageBaseAddress == driver->DriverStart && m->ImageSize == driver->DriverSize) self = TRUE;
        if (ends_with( name, "\\hal.dll" )) hal_index = i;
        else if (i && (!nt || nt->OptionalHeader.Subsystem != IMAGE_SUBSYSTEM_NATIVE)) kernel_only = FALSE;
    }

    check( ntoskrnl && count >= 1 && mods[0]->ImageBaseAddress == ntoskrnl
           && ends_with( (const char *)mods[0]->Name, "\\ntoskrnl.exe" ), label,
           "the first entry is ntoskrnl at the base that holds its own exports" );
    check( hal_index == -1 || hal_index == 1, label, "the HAL, if loaded, is the second entry" );
    check( sizes, label, "every entry is a mapped image whose header gives the listed size" );
    check( self, label, "this driver is listed with its DriverStart and DriverSize" );
    check( kernel_only, label, "apart from ntoskrnl and the HAL, only kernel-mode images are listed" );
}

static void probe_basic( DRIVER_OBJECT *driver )
{
    RTL_PROCESS_MODULE_INFORMATION *mods[256];
    RTL_PROCESS_MODULES *list;
    NTSTATUS status;
    ULONG len = 0, len2 = 0, i;
    char tiny[4];

    status = pZwQuerySystemInformation( SystemModuleInformation, tiny, sizeof(tiny), &len );
    check( status == STATUS_INFO_LENGTH_MISMATCH && len >= sizeof(*list), "basic",
           "too small a buffer gives STATUS_INFO_LENGTH_MISMATCH and the needed length" );
    if (!(list = ExAllocatePool( NonPagedPool, len ))) return;
    status = pZwQuerySystemInformation( SystemModuleInformation, list, len, &len2 );
    check( !status && len2 == len, "basic", "the needed length is enough" );
    if (!status)
    {
        check( len == offsetof( RTL_PROCESS_MODULES, Modules[list->ModulesCount] ), "basic",
               "the length covers exactly the listed modules" );
        for (i = 0; i < list->ModulesCount && i < ARRAY_SIZE(mods); i++) mods[i] = &list->Modules[i];
        check_list( mods, i, driver, "basic" );
    }
    ExFreePool( list );
}

static void probe_ex( DRIVER_OBJECT *driver )
{
    RTL_PROCESS_MODULE_INFORMATION *mods[256];
    RTL_PROCESS_MODULE_INFORMATION_EX *info, *entry;
    NTSTATUS status;
    ULONG len = 0, len2 = 0, count = 0;
    char tiny[2];

    status = pZwQuerySystemInformation( SystemModuleInformationEx, tiny, sizeof(tiny), &len );
    check( status == STATUS_INFO_LENGTH_MISMATCH && len > sizeof(*info), "ex",
           "too small a buffer gives STATUS_INFO_LENGTH_MISMATCH and the needed length" );
    if (!(info = ExAllocatePool( NonPagedPool, len ))) return;
    status = pZwQuerySystemInformation( SystemModuleInformationEx, info, len, &len2 );
    check( !status && len2 == len, "ex", "the needed length is enough" );
    if (!status)
    {
        for (entry = info; entry->NextOffset && count < ARRAY_SIZE(mods);
             entry = (RTL_PROCESS_MODULE_INFORMATION_EX *)((char *)entry + entry->NextOffset))
            mods[count++] = &entry->BaseInfo;
        check( (char *)entry + sizeof(entry->NextOffset) == (char *)info + len, "ex",
               "the list ends with a zero NextOffset at the end of the buffer" );
        check_list( mods, count, driver, "ex" );
    }
    ExFreePool( info );
}

static void WINAPI unload( DRIVER_OBJECT *driver )
{
}

NTSTATUS WINAPI DriverEntry( DRIVER_OBJECT *driver, UNICODE_STRING *path )
{
    DbgPrint( "keainie-kmod driver object %p: DriverStart %p DriverSize %#lx\n", driver,
              driver->DriverStart, driver->DriverSize );
    if (!(pZwQuerySystemInformation = routine( L"ZwQuerySystemInformation" )))
    {
        DbgPrint( "keainie-kmod FAIL: ntoskrnl has no ZwQuerySystemInformation\n" );
        return STATUS_UNSUCCESSFUL;
    }
    probe_basic( driver );
    probe_ex( driver );
    DbgPrint( "keainie-kmod done: %d of %d checks failed\n", failures, checks );
    driver->DriverUnload = unload;
    return STATUS_SUCCESS;
}
