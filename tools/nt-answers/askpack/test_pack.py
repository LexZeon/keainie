# SPDX-License-Identifier: MIT
"""只测打包和收卷。样本是临时占位行，不写真机答案目录。"""
from pathlib import Path
import tempfile
import unittest

import check
import pack


class PackTest(unittest.TestCase):
    def test_arguments(self):
        for arg in ["a/b", "a:b", "x&y", "a\nb", "%TEMP%", "x>y"]:
            with self.subTest(arg=arg), self.assertRaises(ValueError):
                pack.runner([("case", "case.exe", arg)])

    def test_separate_processes(self):
        self.assertEqual(len(set(pack.LABELS)), 16)
        runs = [(f"case-{arg}", "case.exe", arg) for arg in pack.LABELS]
        cmd = pack.runner(runs)
        self.assertEqual(cmd.count("case.exe "), 16)
        self.assertEqual(cmd.count('set "rc=%errorlevel%"'), 16)
        self.assertNotIn("\n", cmd.replace("\r\n", ""))
        for tag, _, arg in runs:
            self.assertIn(f"case.exe {arg} >..\\..\\answers\\{tag}.txt", cmd)
            self.assertIn(f"echo {tag}\t%rc%", cmd)

    def test_sources(self):
        for name, _ in pack.PAPERS:
            with self.subTest(name=name):
                text = pack.source(pack.ROOT / (name + ".c"))
                self.assertNotIn('#include "', text)
                self.assertEqual(text.count("int status = paper_main("), 1)
                self.assertIn("_IONBF", text)
                self.assertNotIn(str(pack.ROOT), text)

    def test_collection(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            expected = {"a": 2, "b": 1}
            status = folder / "status.tsv"
            status.write_bytes(b"a\t0\r\nb\t0\r\n")
            for tag, count in expected.items():
                (folder / (tag + ".txt")).write_bytes(b"sample\r\n" * count)
                (folder / (tag + ".err")).write_bytes(b"")
            self.assertEqual(check.review(folder, expected), [])
            status.write_bytes(b"a\t-1073741819\r\na\t0\r\n")
            (folder / "a.txt").write_bytes(b"sample\r\npartial")
            (folder / "b.err").unlink()
            issues = check.review(folder, expected)
            self.assertEqual(len(issues), 5)
            for hint in ["重复", "缺退出码", "-1073741819", "中断", "缺输出"]:
                self.assertTrue(any(hint in msg for msg in issues))


if __name__ == "__main__":
    unittest.main()
