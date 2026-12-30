# SPDX-License-Identifier: MIT
"""只用虚构的导出表，检查清单的分档和定位。"""
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import stubs


class ScanTest(unittest.TestCase):
    def test_compare(self):
        header = '档\t库\t导出\t依据\t位置\t状态\n'
        with TemporaryDirectory() as tmp:
            old, new = Path(tmp) / 'old.tsv', Path(tmp) / 'new.tsv'
            old.write_text(header + '1\ta\tKeep\t导出桩\ta.spec:1\t待核\n'
                           '2\ta\tGone\t导出桩\ta.spec:2\t待核\n'
                           '2\tb\tKeep\t固定返回 0\tb.c:3\t待核\n')
            new.write_text(header + '1\ta\tKeep\t导出桩\ta.spec:7\t待核\n'
                           '2\ta\tNew\t部分提示\ta.c:8\t待核\n'
                           '2\tb\tKeep\t固定返回 0\tb.c:3\t已核\n')
            with redirect_stdout(StringIO()) as out:
                stubs.compare(old, new)
            self.assertEqual(out.getvalue().splitlines()[1:], [
                'a\tGone\t2\t导出桩\t待核\t—\t未命中\t—',
                'a\tNew\t—\t未命中\t—\t2\t部分提示\t待核',
                'b\tKeep\t2\t固定返回 0\t待核\t2\t固定返回 0\t已核',
            ])

    def test_entries(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            first = root / 'dlls' / 'kernelbase'
            second = root / 'dlls' / 'kernel32'
            for path in (first, second):
                path.mkdir(parents=True)
                (path / 'Makefile.in').write_text('IMPORTS = kernelbase\n')
            (first / 'kernelbase.spec').write_text('''# @ stub Gone
@ stub GetProcessGroupAffinity
2 stub @
7 stub -noname GetTest
8 stub -noname GetTest
@ stdcall Fixed() fixed
@ stdcall Half(long)
@ stdcall Fine()
@ stdcall Zero()
@ stdcall Empty()
@ stdcall Wrapped()
@ stdcall Done()
''')
            (first / 'example.c').write_text('''/* FIXME("stub"); */
BOOL WINAPI fixed(void) { SetLastError(ERROR_NOT_SUPPORTED); return FALSE; }
BOOL WINAPI Half(int value)
{
    if (!value) { FIXME("not implemented"); return FALSE; }
    return TRUE;
}
BOOL WINAPI Fine(void)
{
    /* FIXME("stub"); */
    return TRUE;
}
int WINAPI Zero(void) { return 0; }
BOOL WINAPI Empty(void) { FIXME("todo"); return TRUE; }
HRESULT WINAPI Wrapped(void) { return HRESULT_FROM_WIN32( ERROR_NOT_FOUND ); }
HRESULT WINAPI Done(void) { return S_OK; }
BOOL WINAPI Local(void) { return E_NOTIMPL; }
''')
            (second / 'kernel32.spec').write_text('''@ stdcall -import Fixed()
@ stdcall Via() KERNELBASE.Half
@ stdcall Again() kernel32.Via
@ stdcall Loop() kernel32.Loop
''')
            rows = {row[1:3]: (row[0], *row[3:]) for row in stubs.rows(root)}
            self.assertEqual(len(rows), 12)
            self.assertEqual(rows['kernelbase', 'GetProcessGroupAffinity'][0], 1)
            self.assertEqual(rows['kernelbase', '#2'][0], 3)
            self.assertEqual(rows['kernelbase', '#7（GetTest）'][0], 3)
            self.assertEqual(rows['kernelbase', 'Empty'][1], '空实现提示')
            self.assertEqual(rows['kernelbase', 'Wrapped'][1], '固定返回 HRESULT_FROM_WIN32(ERROR_NOT_FOUND)')
            self.assertEqual(rows['kernelbase', 'Zero'][1], '常量待核 0')
            self.assertEqual(rows['kernel32', 'Fixed'][1], '固定返回 ERROR_NOT_SUPPORTED')
            self.assertEqual(rows['kernel32', 'Again'][1:3], ('部分提示', 'kernelbase/example.c:5'))
            self.assertEqual(rows['kernel32', 'Via'][2], 'kernelbase/example.c:5')

    def test_fallback(self):
        self.assertTrue(stubs.disposition('cfgmgr32', 'CM_Get_Next_Log_Conf_Ex',
                                          '固定返回 CR_CALL_NOT_IMPLEMENTED').startswith('待核'))
        self.assertEqual(stubs.disposition('kernel32', 'GetPackageFullName', '导出桩'), '待核')
        self.assertEqual(stubs.disposition('user32', 'GetPointerDeviceRects',
                                           '固定返回 ERROR_INVALID_PARAMETER'), '待核')

    def test_retired(self):
        self.assertEqual(stubs.disposition('netapi32', 'NetAlertRaise', '导出桩'), '待核')
        self.assertEqual(stubs.disposition('netapi32', 'NetAlertRaise', '固定返回 ERROR_NOT_SUPPORTED'), '已核 0619')


if __name__ == '__main__':
    unittest.main()
