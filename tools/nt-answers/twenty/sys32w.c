/* sys32w.c：管理员往 System32、SysWOW64 里写。refused＝我们带的系统文件里，真 Windows 上有、管理员也写不得的；does＝新建、盖、删、改名各怎么答；mine＝程序自己的运行库盖上去以后装的是谁（考完不还原，只在用完就扔的机器上跑）。 */
#include <windows.h>
#include <stdio.h>
static const char *names[] = {
    "acledit.dll", "aclui.dll", "activeds.dll", "activeds.tlb", "actxprxy.dll", "adsldp.dll", "adsldpc.dll", "advapi32.dll", "advpack.dll", "amsi.dll", "amstream.dll",
    "apisetschema.dll", "apphelp.dll", "appwiz.cpl", "appxdeploymentclient.dll", "arp.exe", "aspnet_regiis.exe", "atl.dll", "atl100.dll", "atl110.dll", "atl80.dll", "atl90.dll",
    "atlthunk.dll", "atmlib.dll", "attrib.exe", "authz.dll", "avicap32.dll", "avifil32.dll", "avifile.dll16", "avrt.dll", "bcp47langs.dll", "bcp47mrm.dll", "bcrypt.dll",
    "bcryptprimitives.dll", "bluetoothapis.dll", "browseui.dll", "bthprops.cpl", "cabarc.exe", "cabinet.dll", "cacls.exe", "cards.dll", "cdosys.dll", "certutil.exe",
    "cfgmgr32.dll", "chcp.com", "choice.exe", "clip.exe", "clock.exe", "clusapi.dll", "cmd.exe", "cng.sys", "colorcnv.dll", "combase.dll", "comcat.dll", "comctl32.dll",
    "comctl32_v6.dll", "comdlg32.dll", "coml2.dll", "comm.drv16", "commdlg.dll16", "compobj.dll16", "compstui.dll", "comsvcs.dll", "concrt140.dll", "conhost.exe", "connect.dll",
    "conpty.dll", "control.exe", "coremessaging.dll", "credui.dll", "crtdll.dll", "crypt32.dll", "cryptbase.dll", "cryptdlg.dll", "cryptdll.dll", "cryptext.dll", "cryptnet.dll",
    "cryptowinrt.dll", "cryptsp.dll", "cryptui.dll", "cryptxml.dll", "cscript.exe", "ctapi32.dll", "ctl3d.dll16", "ctl3d32.dll", "ctl3dv2.dll16", "curl.exe", "d2d1.dll",
    "d3d10.dll", "d3d10_1.dll", "d3d10core.dll", "d3d11.dll", "d3d12.dll", "d3d12core.dll", "d3d8.dll", "d3d8thk.dll", "d3d9.dll", "d3dcompiler_33.dll", "d3dcompiler_34.dll",
    "d3dcompiler_35.dll", "d3dcompiler_36.dll", "d3dcompiler_37.dll", "d3dcompiler_38.dll", "d3dcompiler_39.dll", "d3dcompiler_40.dll", "d3dcompiler_41.dll", "d3dcompiler_42.dll",
    "d3dcompiler_43.dll", "d3dcompiler_46.dll", "d3dcompiler_47.dll", "d3dim.dll", "d3dim700.dll", "d3drm.dll", "d3dx10_33.dll", "d3dx10_34.dll", "d3dx10_35.dll", "d3dx10_36.dll",
    "d3dx10_37.dll", "d3dx10_38.dll", "d3dx10_39.dll", "d3dx10_40.dll", "d3dx10_41.dll", "d3dx10_42.dll", "d3dx10_43.dll", "d3dx11_42.dll", "d3dx11_43.dll", "d3dx9_24.dll",
    "d3dx9_25.dll", "d3dx9_26.dll", "d3dx9_27.dll", "d3dx9_28.dll", "d3dx9_29.dll", "d3dx9_30.dll", "d3dx9_31.dll", "d3dx9_32.dll", "d3dx9_33.dll", "d3dx9_34.dll", "d3dx9_35.dll",
    "d3dx9_36.dll", "d3dx9_37.dll", "d3dx9_38.dll", "d3dx9_39.dll", "d3dx9_40.dll", "d3dx9_41.dll", "d3dx9_42.dll", "d3dx9_43.dll", "d3dxof.dll", "dataexchange.dll",
    "davclnt.dll", "dbgeng.dll", "dbghelp.dll", "dciman32.dll", "dcomp.dll", "ddeml.dll16", "ddraw.dll", "ddrawex.dll", "desk.cpl", "devenum.dll", "dhcpcsvc.dll", "dhcpcsvc6.dll",
    "dhtmled.ocx", "diasymreader.dll", "difxapi.dll", "dinput.dll", "dinput8.dll", "directmanipulation.dll", "dism.exe", "dispdib.dll16", "dispex.dll", "display.drv16",
    "dllhost.exe", "dmband.dll", "dmcompos.dll", "dmime.dll", "dmloader.dll", "dmscript.dll", "dmstyle.dll", "dmsynth.dll", "dmusic.dll", "dmusic32.dll", "dnsapi.dll",
    "dplay.dll", "dplaysvr.exe", "dplayx.dll", "dpnaddr.dll", "dpnet.dll", "dpnhpast.dll", "dpnhupnp.dll", "dpnlobby.dll", "dpnsvr.exe", "dpvoice.dll", "dpvsetup.exe",
    "dpwsockx.dll", "drmclien.dll", "dsdmo.dll", "dsound.dll", "dsquery.dll", "dssenh.dll", "dsuiext.dll", "dswave.dll", "dwmapi.dll", "dwrite.dll", "dx8vb.dll", "dxcore.dll",
    "dxdiag.exe", "dxdiagn.dll", "dxgi.dll", "dxtrans.dll", "dxva2.dll", "eject.exe", "elscore.dll", "embeddedbrowserwebview.dll", "esent.dll", "evr.dll", "expand.exe",
    "explorer.exe", "explorerframe.dll", "extrac32.exe", "faultrep.dll", "fc.exe", "feclient.dll", "find.exe", "findstr.exe", "fltlib.dll", "fltmgr.sys", "fntcache.dll",
    "fontsub.dll", "fsutil.exe", "fusion.dll", "fwpuclnt.dll", "gameinput.dll", "gameux.dll", "gamingtcui.dll", "gdi.exe16", "gdi32.dll", "gdiplus.dll", "geolocation.dll",
    "glu32.dll", "gpkcsp.dll", "graphicscapture.dll", "hal.dll", "hh.exe", "hhctrl.ocx", "hid.dll", "hidclass.sys", "hidparse.sys", "hlink.dll", "hnetcfg.dll", "hostname.exe",
    "hrtfapo.dll", "http.sys", "httpapi.dll", "hvsimanagementapi.dll", "ia2comproxy.dll", "icacls.exe", "iccvid.dll", "icinfo.exe", "icmp.dll", "icmui.dll", "icu.dll",
    "icuin.dll", "icuuc.dll", "ieframe.dll", "ieproxy.dll", "iertutil.dll", "iexplore.exe", "ifsmgr.vxd", "imaadp32.acm", "imagehlp.dll", "imm.dll16", "imm32.dll", "inetcomm.dll",
    "inetcpl.cpl", "inetmib1.dll", "infosoft.dll", "initpki.dll", "inkobj.dll", "inseng.dll", "ipconfig.exe", "iphlpapi.dll", "iprop.dll", "ir50_32.dll", "irprops.cpl",
    "itircl.dll", "itss.dll", "joy.cpl", "jscript.dll", "jsproxy.dll", "kbdus.dll", "keainie-console.exe", "kerberos.dll", "kernel32.dll", "kernelbase.dll", "keyboard.drv16",
    "klist.exe", "krnl386.exe16", "ksecdd.sys", "ksproxy.ax", "ksuser.dll", "ktmw32.dll", "l3codeca.acm", "l3codecx.ax", "light.msstyles", "loadperf.dll", "localspl.dll",
    "localui.dll", "lodctr.exe", "lz32.dll", "lzexpand.dll16", "magnification.dll", "makecab.exe", "mapi32.dll", "mapistub.dll", "mciavi32.dll", "mcicda.dll", "mciqtz32.dll",
    "mciseq.dll", "mciwave.dll", "mf.dll", "mf3216.dll", "mfasfsrcsnk.dll", "mferror.dll", "mfh264enc.dll", "mfmediaengine.dll", "mfmp4srcsnk.dll", "mfplat.dll", "mfplay.dll",
    "mfreadwrite.dll", "mfsrcsnk.dll", "mgmtapi.dll", "midimap.dll", "mlang.dll", "mmcndmgr.dll", "mmdevapi.dll", "mmdevldr.vxd", "mmsystem.dll16", "mofcomp.exe", "monodebg.vxd",
    "mouhid.sys", "mountmgr.sys", "mouse.drv16", "mp3dmod.dll", "mpr.dll", "mprapi.dll", "msacm.dll16", "msacm32.dll", "msacm32.drv", "msado15.dll", "msadp32.acm", "msasn1.dll",
    "msauddecmft.dll", "mscat32.dll", "mscms.dll", "mscoree.dll", "mscorwks.dll", "msctf.dll", "msctfmonitor.dll", "msctfp.dll", "msdaps.dll", "msdasql.dll", "msdelta.dll",
    "msdmo.dll", "msdrm.dll", "msftedit.dll", "msg711.acm", "msgsm32.acm", "mshta.exe", "mshtml.dll", "mshtml.tlb", "msi.dll", "msidb.exe", "msident.dll", "msiexec.exe",
    "msimg32.dll", "msimsg.dll", "msimtf.dll", "msinfo32.exe", "msisip.dll", "msisys.ocx", "msls31.dll", "msmpeg2vdec.dll", "msnet32.dll", "mspatcha.dll", "msports.dll",
    "msrle32.dll", "msscript.ocx", "mssign32.dll", "mssip32.dll", "mstask.dll", "msttsengine.dll", "msv1_0.dll", "msvcirt.dll", "msvcm80.dll", "msvcm90.dll", "msvcp100.dll",
    "msvcp110.dll", "msvcp120.dll", "msvcp120_app.dll", "msvcp140.dll", "msvcp140_1.dll", "msvcp140_2.dll", "msvcp140_atomic_wait.dll", "msvcp140_codecvt_ids.dll", "msvcp60.dll",
    "msvcp70.dll", "msvcp71.dll", "msvcp80.dll", "msvcp90.dll", "msvcp_win.dll", "msvcr100.dll", "msvcr110.dll", "msvcr120.dll", "msvcr120_app.dll", "msvcr70.dll", "msvcr71.dll",
    "msvcr80.dll", "msvcr90.dll", "msvcrt.dll", "msvcrt20.dll", "msvcrt40.dll", "msvcrtd.dll", "msvdsp.dll", "msvfw32.dll", "msvidc32.dll", "msvideo.dll16", "msvproc.dll",
    "mswsock.dll", "msxml.dll", "msxml2.dll", "msxml3.dll", "msxml4.dll", "msxml6.dll", "mtxdm.dll", "ncrypt.dll", "nddeapi.dll", "ndis.sys", "net.exe", "netapi32.dll",
    "netcfgx.dll", "netio.sys", "netprofm.dll", "netsh.exe", "netstat.exe", "netutils.dll", "newdev.dll", "ngen.exe", "ninput.dll", "normaliz.dll", "notepad.exe", "npmshtml.dll",
    "npptools.dll", "nsi.dll", "nsiproxy.sys", "ntdll.dll", "ntdsapi.dll", "ntoskrnl.exe", "ntprint.dll", "objsel.dll", "odbc32.dll", "odbcbcp.dll", "odbccp32.dll",
    "odbccu32.dll", "ole2.dll16", "ole2conv.dll16", "ole2disp.dll16", "ole2nls.dll16", "ole2prox.dll16", "ole2thk.dll16", "ole32.dll", "oleacc.dll", "oleaut32.dll",
    "olecli.dll16", "olecli32.dll", "oledb32.dll", "oledlg.dll", "olepro32.dll", "olesvr.dll16", "olesvr32.dll", "olethk32.dll", "oleview.exe", "opcservices.dll", "opengl32.dll",
    "packager.dll", "pdh.dll", "photometadatahandler.dll", "pidgen.dll", "ping.exe", "plugplay.exe", "pnputil.exe", "powercfg.exe", "powershell.exe", "powrprof.dll",
    "presentationfontcache.exe", "printui.dll", "prntvpt.dll", "profapi.dll", "progman.exe", "propsys.dll", "psapi.dll", "pstorec.dll", "pwrshplugin.dll", "qasf.dll", "qcap.dll",
    "qdvd.dll", "qedit.dll", "qmgr.dll", "qmgrprxy.dll", "quartz.dll", "query.dll", "qwave.dll", "rasapi16.dll16", "rasapi32.dll", "rasdlg.dll", "reg.exe", "regapi.dll",
    "regasm.exe", "regedit.exe", "regini.exe", "regsvcs.exe", "regsvr32.exe", "resampledmo.dll", "resutils.dll", "riched20.dll", "riched32.dll", "robocopy.exe", "rometadata.dll",
    "rpcrt4.dll", "rpcss.exe", "rsabase.dll", "rsaenh.dll", "rstrtmgr.dll", "rtutils.dll", "rtworkq.dll", "runas.exe", "rundll.exe16", "rundll32.exe", "samlib.dll", "sapi.dll",
    "sas.dll", "sc.exe", "scarddlg.dll", "scardsvr.dll", "sccbase.dll", "schannel.dll", "schedsvc.dll", "schtasks.exe", "scrobj.dll", "scrrun.dll", "scsiport.sys", "sdbinst.exe",
    "secedit.exe", "sechost.dll", "secur32.dll", "security.dll", "sensapi.dll", "serialui.dll", "servicemodelreg.exe", "services.exe", "setupapi.dll", "setupx.dll16", "setx.exe",
    "sfc.dll", "sfc_os.dll", "shcore.dll", "shdoclc.dll", "shdocvw.dll", "shell.dll16", "shell32.dll", "shfolder.dll", "shlwapi.dll", "shutdown.exe", "slbcsp.dll", "slc.dll",
    "snmpapi.dll", "softpub.dll", "sort.exe", "sound.drv16", "spoolss.dll", "spoolsv.exe", "sppc.dll", "srclient.dll", "srvcli.dll", "srvsvc.dll", "sspicli.dll", "start.exe",
    "stdole2.tlb", "stdole32.tlb", "sti.dll", "storage.dll16", "stress.dll16", "strmdll.dll", "subst.exe", "svchost.exe", "svrapi.dll", "sxs.dll", "system.drv16",
    "systeminfo.exe", "t2embed.dll", "tapi32.dll", "tar.exe", "taskkill.exe", "tasklist.exe", "taskmgr.exe", "taskschd.dll", "tbs.dll", "tdh.dll", "tdi.sys", "termsv.exe",
    "threadpoolwinrt.dll", "timeout.exe", "toolhelp.dll16", "traffic.dll", "twain.dll16", "twain_32.dll", "twaindsm.dll", "twinapi.appcore.dll", "typelib.dll16", "tzres.dll",
    "ucrtbase.dll", "uianimation.dll", "uiautomationcore.dll", "uiribbon.dll", "unicows.dll", "uninstaller.exe", "unlodctr.exe", "updspapi.dll", "url.dll", "urlmon.dll",
    "usbd.sys", "user.exe16", "user32.dll", "userenv.dll", "usp10.dll", "utildll.dll", "uxtheme.dll", "vbscript.dll", "vccorlib140.dll", "vcomp.dll", "vcomp100.dll",
    "vcomp110.dll", "vcomp120.dll", "vcomp140.dll", "vcomp90.dll", "vcruntime140.dll", "vcruntime140_1.dll", "vdhcp.vxd", "vdmdbg.dll", "ver.dll16", "version.dll", "vga.dll",
    "vidreszr.dll", "view.exe", "virtdisk.dll", "vmm.vxd", "vnbt.vxd", "vnetbios.vxd", "vssapi.dll", "vtdapi.vxd", "vulkan-1.dll", "vwin32.vxd", "w32skrnl.dll", "w32sys.dll16",
    "wbemdisp.dll", "wbemprox.dll", "wdscore.dll", "webservices.dll", "websocket.dll", "webview2loader.dll", "wer.dll", "wevtapi.dll", "wevtsvc.dll", "wevtutil.exe", "where.exe",
    "whoami.exe", "wiaservc.dll", "wimgapi.dll", "win32s16.dll16", "win32u.dll", "win87em.dll16", "winaspi.dll16", "winbio.dll", "winbrand.dll", "windebug.dll16",
    "windows.applicationmodel.dll", "windows.devices.bluetooth.dll", "windows.devices.enumeration.dll", "windows.devices.usb.dll", "windows.gaming.input.dll",
    "windows.gaming.ui.gamebar.dll", "windows.globalization.dll", "windows.media.devices.dll", "windows.media.dll", "windows.media.mediacontrol.dll",
    "windows.media.playback.backgroundmediaplayer.dll", "windows.media.playback.mediaplayer.dll", "windows.media.speech.dll", "windows.networking.connectivity.dll",
    "windows.networking.dll", "windows.networking.hostname.dll", "windows.perception.stub.dll", "windows.security.authentication.onlineid.dll",
    "windows.security.credentials.ui.userconsentverifier.dll", "windows.storage.applicationdata.dll", "windows.storage.dll", "windows.system.profile.systemid.dll",
    "windows.system.profile.systemmanufacturers.dll", "windows.ui.core.textinput.dll", "windows.ui.dll", "windows.ui.xaml.dll", "windows.web.dll", "windowscodecs.dll",
    "windowscodecsext.dll", "windowspowershell", "wineboot.exe", "winebrowser.exe", "winebth.sys", "winebus.sys", "winecfg.exe", "wineconsole.exe", "winecoreaudio.drv",
    "wined3d.dll", "winedbg.exe", "winedevice.exe", "winedmo.dll", "winefile.exe", "winegstreamer.dll", "winehid.sys", "winemac.drv", "winemapi.dll", "winemenubuilder.exe",
    "winemetal.dll", "winemine.exe", "winemsibuilder.exe", "winepath.exe", "wineps.drv", "wineps16.drv16", "winevdm.exe", "winevulkan.dll", "winevulkan.json", "winexinput.sys",
    "wing.dll16", "wing32.dll", "winhelp.exe16", "winhlp32.exe", "winhttp.dll", "wininet.dll", "winmgmt.exe", "winmm.dll", "winnls.dll16", "winnls32.dll", "winoldap.mod16",
    "winprint.dll", "winscard.dll", "winsock.dll16", "winspool.drv", "winsta.dll", "wintab.dll16", "wintab32.dll", "wintrust.dll", "wintypes.dll", "winusb.dll", "winver.exe",
    "wlanapi.dll", "wlanui.dll", "wldap32.dll", "wldp.dll", "wmadmod.dll", "wmasf.dll", "wmi.dll", "wmic.exe", "wmilib.sys", "wmiutils.dll", "wmp.dll", "wmphoto.dll",
    "wmplayer.exe", "wmvcore.dll", "wmvdecod.dll", "wnaspi32.dll", "wofutil.dll", "wordpad.exe", "wow32.dll", "wow64.dll", "wow64cpu.dll", "wow64win.dll", "wpc.dll", "write.exe",
    "ws2_32.dll", "wscript.exe", "wsdapi.dll", "wshom.ocx", "wsnmp32.dll", "wsock32.dll", "wtsapi32.dll", "wuapi.dll", "wuaueng.dll", "wuauserv.exe", "wusa.exe",
    "x3daudio1_0.dll", "x3daudio1_1.dll", "x3daudio1_2.dll", "x3daudio1_3.dll", "x3daudio1_4.dll", "x3daudio1_5.dll", "x3daudio1_6.dll", "x3daudio1_7.dll", "xactengine2_0.dll",
    "xactengine2_4.dll", "xactengine2_7.dll", "xactengine2_9.dll", "xactengine3_0.dll", "xactengine3_1.dll", "xactengine3_2.dll", "xactengine3_3.dll", "xactengine3_4.dll",
    "xactengine3_5.dll", "xactengine3_6.dll", "xactengine3_7.dll", "xapofx1_1.dll", "xapofx1_2.dll", "xapofx1_3.dll", "xapofx1_4.dll", "xapofx1_5.dll", "xaudio2_0.dll",
    "xaudio2_1.dll", "xaudio2_2.dll", "xaudio2_3.dll", "xaudio2_4.dll", "xaudio2_5.dll", "xaudio2_6.dll", "xaudio2_7.dll", "xaudio2_8.dll", "xaudio2_9.dll", "xcopy.exe",
    "xinput1_1.dll", "xinput1_2.dll", "xinput1_3.dll", "xinput1_4.dll", "xinput9_1_0.dll", "xinputuap.dll", "xmllite.dll", "xolehlp.dll", "xpsprint.dll", "xpssvcs.dll",
};
static WCHAR dir[MAX_PATH];
static WCHAR *in(const char *n) { static WCHAR b[4][MAX_PATH]; static int k; WCHAR *p = b[k++ & 3]; swprintf(p, MAX_PATH, L"%s\\%hs", dir, n); return p; }
static DWORD try_open(const WCHAR *p, DWORD access, DWORD how) { HANDLE h = CreateFileW(p, access, 7, 0, how, 0, 0); DWORD e = h == INVALID_HANDLE_VALUE ? GetLastError() : 0; if (!e) CloseHandle(h); return e; }
static void names_of(const char *what)
{
    int i; for (i = 0; i < (int)(sizeof names / sizeof *names); i++) { WCHAR *p = in(names[i]); if (GetFileAttributesW(p) != ~0u && try_open(p, GENERIC_WRITE, OPEN_EXISTING) == 5) printf("%s refused: %s\n", what, names[i]); }
}
/* 平常的管理员：备份、还原这几样特权都关着。GitHub 的机器上是开着的，系统文件也换得动，那不是安装程序碰到的 */
static void plain(void)
{
    static const char *n[] = { "SeBackupPrivilege", "SeRestorePrivilege", "SeTakeOwnershipPrivilege", "SeSecurityPrivilege" }; HANDLE t; int i; OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &t);
    for (i = 0; i < 4; i++) { TOKEN_PRIVILEGES p = {1}; LookupPrivilegeValueA(0, n[i], &p.Privileges[0].Luid); p.Privileges[0].Attributes = 0; AdjustTokenPrivileges(t, 0, &p, 0, 0, 0); }
}
static void put(const char *n, const char *d) { HANDLE h = CreateFileW(in(n), GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0); DWORD e = h == INVALID_HANDLE_VALUE ? GetLastError() : 0, w; if (!e) { WriteFile(h, d, strlen(d), &w, 0); CloseHandle(h); } printf("  make %s: %lu\n", n, e); }
#define DO(what, x) do { SetLastError(0); BOOL r_ = (x); printf("%s: %d %lu\n", what, r_, r_ ? 0 : GetLastError()); } while (0)
static void does(const char *what)
{
    static const char *some[] = { "kernel32.dll", "version.dll", "notepad.exe" }; int i; char w[90]; WIN32_FIND_DATAW f; HANDLE h; int c = 0; printf("-- %s\n", what);
    put("kwe1.ocx", "one"); put("kwe1.ocx", "again"); DO("make a folder", CreateDirectoryW(in("kwedir"), 0)); put("kwedir\\x.txt", "x"); DO("copy in", CopyFileW(in("kwe1.ocx"), in("kwe2.ocx"), TRUE)); DO("rename", MoveFileExW(in("kwe2.ocx"), in("kwe3.ocx"), 0));
    h = FindFirstFileW(in("kwe*"), &f); if (h != INVALID_HANDLE_VALUE) { do { printf("  found %ls\n", f.cFileName); c++; } while (FindNextFileW(h, &f)); FindClose(h); } printf("found %d\n", c);
    for (i = 0; i < 3; i++)
    {
        sprintf(w, "%s: read", some[i]); printf("%s %lu, write %lu, delete %lu, attributes %lu, all %lu, security %lu\n", w, try_open(in(some[i]), GENERIC_READ, 3), try_open(in(some[i]), GENERIC_WRITE, 3), try_open(in(some[i]), DELETE, 3), try_open(in(some[i]), FILE_WRITE_ATTRIBUTES, 3), try_open(in(some[i]), GENERIC_ALL, 3), try_open(in(some[i]), WRITE_DAC, 3));
        printf("  make new %lu, make always %lu, cut %lu, open always %lu\n", try_open(in(some[i]), GENERIC_READ, CREATE_NEW), try_open(in(some[i]), GENERIC_WRITE, CREATE_ALWAYS), try_open(in(some[i]), GENERIC_WRITE, TRUNCATE_EXISTING), try_open(in(some[i]), GENERIC_READ, OPEN_ALWAYS));
        DO("  copy over it", CopyFileW(in("kwe1.ocx"), in(some[i]), FALSE)); DO("  copy if new", CopyFileW(in("kwe1.ocx"), in(some[i]), TRUE)); DO("  move over it", MoveFileExW(in("kwe1.ocx"), in(some[i]), MOVEFILE_REPLACE_EXISTING)); DO("  move it away", MoveFileExW(in(some[i]), in("kwe9.dll"), 0)); DO("  delete it", DeleteFileW(in(some[i]))); DO("  its attributes", SetFileAttributesW(in(some[i]), 128)); DO("  link to it", CreateHardLinkW(in("kwe8.dll"), in(some[i]), 0)); DeleteFileW(in("kwe8.dll"));
    }
    put("kwea.dll", "a"); put("kweb.dll", "bb"); DO("move over one", MoveFileExW(in("kwea.dll"), in("kweb.dll"), 0)); DO("move over one, replace", MoveFileExW(in("kwea.dll"), in("kweb.dll"), MOVEFILE_REPLACE_EXISTING)); DO("delete", DeleteFileW(in("kweb.dll")));
    { WCHAR t[MAX_PATH], b[MAX_PATH]; UINT l = MAX_PATH, o = MAX_PATH; DWORD x = VerFindFileW(0, (WCHAR *)L"version.dll", 0, (WCHAR *)L"C:\\", t, &o, b, &l); printf("installer finds %lx, folder is system %d\n", x, !lstrcmpiW(b, dir)); }
    DO("remove the folder itself", RemoveDirectoryW(dir)); DO("rename drivers", MoveFileExW(in("drivers"), in("drivers2"), 0)); put("drivers\\kwe.sys", "sys"); DO("delete", DeleteFileW(in("drivers\\kwe.sys")));
    DO("load the new one", !!LoadLibraryExW(in("kwe1.ocx"), 0, LOAD_LIBRARY_AS_DATAFILE)); DO("delete", DeleteFileW(in("kwe1.ocx"))); DO("delete", DeleteFileW(in("kwe3.ocx"))); DO("delete", DeleteFileW(in("kwedir\\x.txt"))); DO("remove", RemoveDirectoryW(in("kwedir"))); DO("remove again", RemoveDirectoryW(in("kwedir")));
}
/* 程序带来的运行库盖在系统里许盖的那个名字上：以后按名字装的、问大小的都要是它那份。拿这个题自己当库，导出 its_mine */
__declspec(dllexport) int its_mine(void) { return 1; }
static void whose(const char *what, const char *n)
{
    WCHAR w[40], at[MAX_PATH] = {0}, me[MAX_PATH]; WIN32_FIND_DATAW f = {0}, g = {0}; HMODULE m; HANDLE h; swprintf(w, 40, L"%hs", n); m = LoadLibraryExW(w, 0, DONT_RESOLVE_DLL_REFERENCES); if (m) GetModuleFileNameW(m, at, MAX_PATH);
    GetModuleFileNameW(0, me, MAX_PATH); h = FindFirstFileW(me, &g); FindClose(h); h = FindFirstFileW(in(n), &f); if (h != INVALID_HANDLE_VALUE) FindClose(h);
    printf("%s: loaded %d, from there %d, mine %d, listed as mine %d\n", what, !!m, !lstrcmpiW(at, in(n)), m && GetProcAddress(m, "its_mine"), g.nFileSizeLow == f.nFileSizeLow); if (m) FreeLibrary(m);
}
static void mine(void)
{
    static const char *a = "vcomp140.dll", *b = "vcomp120.dll"; WCHAR me[MAX_PATH]; HANDLE h; DWORD w = 0; char x[2] = {0}; GetModuleFileNameW(0, me, MAX_PATH);
    if (sizeof(void *) == 4) GetSystemWow64DirectoryW(dir, MAX_PATH); else GetSystemDirectoryW(dir, MAX_PATH);
    DO("copy over", CopyFileW(me, in(a), FALSE)); whose("copied", a); DO("copy if new", CopyFileW(me, in(a), TRUE));
    DO("put the old one away", MoveFileExW(in(a), in("kwe-old.dll"), 0)); whose("the old one", "kwe-old.dll"); DO("back", MoveFileExW(in("kwe-old.dll"), in(a), MOVEFILE_REPLACE_EXISTING)); whose("back again", a);
    DO("copy aside", CopyFileW(me, in("kwe-new.dll"), FALSE)); DO("move over", MoveFileExW(in("kwe-new.dll"), in(b), MOVEFILE_REPLACE_EXISTING)); whose("moved", b);
    h = CreateFileW(in("concrt140.dll"), GENERIC_READ | GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0); printf("open to write: %d\n", h != INVALID_HANDLE_VALUE);
    DO("read", ReadFile(h, x, 2, &w, 0)); printf("  %lu %.2s\n", w, x); SetFilePointer(h, 0, 0, FILE_BEGIN); DO("write", WriteFile(h, "ZM", 2, &w, 0)); CloseHandle(h);
    h = CreateFileW(in("concrt140.dll"), GENERIC_READ, 7, 0, OPEN_EXISTING, 0, 0); DO("read again", ReadFile(h, x, 2, &w, 0)); printf("  %lu %.2s\n", w, x); CloseHandle(h);
    DeleteFileW(in(a)); DeleteFileW(in(b)); DeleteFileW(in("concrt140.dll"));
}
int main(int c, char **v)
{
    int bits; setvbuf(stdout, 0, _IONBF, 0); plain(); if (c > 1 && !strcmp(v[1], "mine")) { mine(); printf("done\n"); return 0; }
    for (bits = 0; bits < 2; bits++) { if (bits) { if (!GetSystemWow64DirectoryW(dir, MAX_PATH)) break; } else GetSystemDirectoryW(dir, MAX_PATH); if (c > 1 && !strcmp(v[1], "refused")) names_of(bits ? "wow64" : "system32"); else if (c > 1) does(bits ? "wow64" : "system32"); }
    printf("done\n"); return 0;
}
