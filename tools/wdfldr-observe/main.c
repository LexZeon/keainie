/*
 * wdfldr.sys for observation: binds KMDF drivers to a function table whose
 * entries only record the call and report STATUS_NOT_IMPLEMENTED.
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
 * Keainie ADR 0087 / 0090: this is a development tool, not a framework.
 * WdfVersionBind really binds: the driver gets a complete table, one entry
 * per function it asks for.  Every entry writes its index, its first six
 * arguments and its return address to the log and returns
 * STATUS_NOT_IMPLEMENTED.  Nothing is faked as success.  The log tells which
 * framework functions a driver calls, in which order, so that each one can
 * then be implemented from its public documentation.
 *
 * The layout of the bind information (size, component name, version,
 * function count, pointer to the driver's table pointer, module) is the one
 * used by the LGPL wdfldr.sys implementations of Etaash Mathamsetty (2025)
 * and bluechxin (2026).  No Microsoft source or header was used.
 */

#include <stdarg.h>
#include <stdlib.h>
#include <string.h>

#include "ntstatus.h"
#define WIN32_NO_STATUS
#include "windef.h"
#include "winbase.h"
#include "winternl.h"
#include "ddk/wdm.h"
#include "wine/debug.h"

WINE_DEFAULT_DEBUG_CHANNEL(wdfldr);

typedef struct
{
    ULONG Major;
    ULONG Minor;
    ULONG Build;
} WDF_VERSION;

typedef struct
{
    ULONG Size;
    WCHAR *Component;
    WDF_VERSION Version;
    ULONG FuncCount;
    void **FuncTable;
    void *Module;
} WDF_BIND_INFO;

/* What the driver passes back as the first argument of every call.  Kept
 * zeroed: nothing in it is filled in, so nothing in it can mislead. */
#define GLOBALS_SIZE 0x400

struct client
{
    DRIVER_OBJECT *driver;
    UNICODE_STRING *reg_path;
    void *globals;
    void **table;
    ULONG count;
};

static struct client client;
static LONG call_serial;

static const char *mark( ULONG_PTR value )
{
    if (!value) return "";
    if (value == (ULONG_PTR)client.globals) return "(=globals)";
    if (value == (ULONG_PTR)client.driver) return "(=DriverObject)";
    if (value == (ULONG_PTR)client.reg_path) return "(=RegistryPath)";
    return "";
}

#ifdef __x86_64__

static NTSTATUS record( unsigned int index, ULONG_PTR a1, ULONG_PTR a2, ULONG_PTR a3,
                        ULONG_PTR a4, ULONG_PTR a5, ULONG_PTR a6, void *ret )
{
    LONG serial = InterlockedIncrement( &call_serial );

    ERR( "keainie-wdf call %ld index %u args %Ix%s %Ix%s %Ix%s %Ix%s %Ix %Ix ret %p -> not implemented\n",
         serial, index, a1, mark(a1), a2, mark(a2), a3, mark(a3), a4, mark(a4), a5, a6, ret );
    return STATUS_NOT_IMPLEMENTED;
}

#define STUB(n) \
    static NTSTATUS WINAPI stub_##n( ULONG_PTR a1, ULONG_PTR a2, ULONG_PTR a3, ULONG_PTR a4, \
                                     ULONG_PTR a5, ULONG_PTR a6 ) \
    { return record( n, a1, a2, a3, a4, a5, a6, __builtin_return_address(0) ); }
#define STUB8(n) STUB(n##0) STUB(n##1) STUB(n##2) STUB(n##3) STUB(n##4) STUB(n##5) STUB(n##6) STUB(n##7)
#define STUB64(n) STUB8(n##0) STUB8(n##1) STUB8(n##2) STUB8(n##3) STUB8(n##4) STUB8(n##5) STUB8(n##6) STUB8(n##7)

/* indexes are octal digits glued together: stub_0000 .. stub_0777 */
STUB64(00) STUB64(01) STUB64(02) STUB64(03) STUB64(04) STUB64(05) STUB64(06) STUB64(07)

#define REF(n) stub_##n,
#define REF8(n) REF(n##0) REF(n##1) REF(n##2) REF(n##3) REF(n##4) REF(n##5) REF(n##6) REF(n##7)
#define REF64(n) REF8(n##0) REF8(n##1) REF8(n##2) REF8(n##3) REF8(n##4) REF8(n##5) REF8(n##6) REF8(n##7)

static void *const stubs[] =
{
    REF64(00) REF64(01) REF64(02) REF64(03) REF64(04) REF64(05) REF64(06) REF64(07)
};

#endif

static const char *debugstr_us( const UNICODE_STRING *us )
{
    if (!us) return "<null>";
    return debugstr_wn( us->Buffer, us->Length / sizeof(WCHAR) );
}

NTSTATUS WINAPI WdfVersionBind( DRIVER_OBJECT *driver, UNICODE_STRING *reg_path,
                                WDF_BIND_INFO *info, void **globals )
{
    ULONG i;

    if (!driver || !reg_path || !info || !globals) return STATUS_INVALID_PARAMETER;

    ERR( "keainie-wdf bind driver %p %s size %lu component %s version %lu.%lu.%lu functions %lu\n",
         driver, debugstr_us( reg_path ), info->Size, debugstr_w( info->Component ),
         info->Version.Major, info->Version.Minor, info->Version.Build, info->FuncCount );

    if (info->Size < sizeof(*info) || !info->FuncTable) return STATUS_INVALID_PARAMETER;
    if (client.driver) return STATUS_OBJECT_NAME_COLLISION;

#ifdef __x86_64__
    if (info->FuncCount > ARRAY_SIZE(stubs))
    {
        ERR( "keainie-wdf bind refused: %lu functions, only %u can be recorded\n",
             info->FuncCount, (unsigned int)ARRAY_SIZE(stubs) );
        return STATUS_NOT_IMPLEMENTED;
    }
    if (!(client.table = calloc( info->FuncCount ? info->FuncCount : 1, sizeof(void *) )))
        return STATUS_NO_MEMORY;
    if (!(client.globals = calloc( 1, GLOBALS_SIZE )))
    {
        free( client.table );
        client.table = NULL;
        return STATUS_NO_MEMORY;
    }
    for (i = 0; i < info->FuncCount; i++) client.table[i] = stubs[i];
    client.count = info->FuncCount;
    client.driver = driver;
    client.reg_path = reg_path;

    *info->FuncTable = client.table;
    *globals = client.globals;
    ERR( "keainie-wdf bound: table %p globals %p\n", client.table, client.globals );
    return STATUS_SUCCESS;
#else
    (void)i;
    ERR( "keainie-wdf bind refused: only recorded on x86_64\n" );
    return STATUS_NOT_IMPLEMENTED;
#endif
}

NTSTATUS WINAPI WdfVersionUnbind( UNICODE_STRING *reg_path, WDF_BIND_INFO *info, void *globals )
{
    ERR( "keainie-wdf unbind %s info %p globals %p%s after %ld calls\n", debugstr_us( reg_path ), info,
         globals, mark( (ULONG_PTR)globals ), call_serial );
    if (globals != client.globals || !client.driver) return STATUS_INVALID_PARAMETER;

    if (info && info->FuncTable) *info->FuncTable = NULL;
    free( client.table );
    free( client.globals );
    memset( &client, 0, sizeof(client) );
    return STATUS_SUCCESS;
}

NTSTATUS WINAPI WdfVersionBindClass( void *a1, void *a2, void *a3 )
{
    ERR( "keainie-wdf bind class %p %p %p -> not implemented\n", a1, a2, a3 );
    return STATUS_NOT_IMPLEMENTED;
}

void WINAPI WdfVersionUnbindClass( void *a1, void *a2, void *a3 )
{
    ERR( "keainie-wdf unbind class %p %p %p\n", a1, a2, a3 );
}

NTSTATUS WINAPI DriverEntry( DRIVER_OBJECT *driver, UNICODE_STRING *path )
{
    return STATUS_SUCCESS;
}
