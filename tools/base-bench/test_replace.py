# SPDX-License-Identifier: MIT
"""python3 -I tools/base-bench/test_replace.py。只读 Server 2025 原卷，不启动底座。"""
from pathlib import Path
import runpy
import unittest

probe = runpy.run_path(str(Path(__file__).with_name("replace.py")))
rows = (probe["QUESTIONS"] / "replace.windows-2025.txt").read_bytes().splitlines()
local = [row for row in rows if b"_far_" not in row]
original = b"RP/del_other_name_no_delete 0 new=new other=old"
known = b"RP/del_other_name_no_delete 32 doc=old new=new other=old"


def check(lines, cross=True):
    return probe["check_answers"](b"\r\n".join(lines) + b"\r\n", cross)


class Replace(unittest.TestCase):
    def test_scope(self):
        self.assertEqual(check(local, False), "ReplaceFile 75/75，DeleteFile 16/16")
        self.assertEqual(check(rows), "ReplaceFile 115/115，DeleteFile 24/24，跨进程 48/48")
        for lines, cross in [(local, True), (rows, False), (rows[1:], True), (rows + [b"END"], True)]:
            with self.assertRaises(SystemExit):
                check(lines, cross)

    def test_only_one_known_difference(self):
        for lines, cross, score in [(local, False, "15/16"), (rows, True, "23/24")]:
            changed = [known if line == original else line for line in lines]
            self.assertIn(f"DeleteFile {score}", check(changed, cross))
            self.assertIn(known.decode(), check(changed, cross))
            for error in [known.replace(b"32", b"5"), known.replace(b"doc=old", b"doc=new")]:
                with self.assertRaises(SystemExit):
                    check([error if line == original else line for line in lines], cross)

    def test_backup_contents(self):
        # RP/bak_far_r3 答 1175。备份仍要是 BAK，不能只核对错误号。
        name = b"RP/bak_far_r3 1175 doc=old new=new bak="
        with self.assertRaises(SystemExit) as error:
            check([row.replace(name + b"BAK", name + b"new") for row in rows])
        self.assertIn("+" + name.decode() + "new", str(error.exception))

    def test_every_remote_answer_matters(self):
        # 已知差异和跨进程的错可以同时出现，不能看总分或只核对题名。
        for source in [rows, [known if row == original else row for row in rows]]:
            for i, row in enumerate(source):
                if b"_far_" not in row:
                    continue
                name, _, rest = row.split(b" ", 2)
                edits = [(1, []), (1, [row, row]), (1, [name + b" 999 " + rest]),
                         (1, [row.replace(b"doc=", b"doc=X")]),
                         (1, [row + b" extra=old"]), (1, [row.replace(b"_far_", b"_own_")]),
                         (2, [source[i + 1], row])]
                for count, replacement in edits:
                    with self.subTest(row=row, replacement=replacement), self.assertRaises(SystemExit):
                        check(source[:i] + replacement + source[i + count:])


if __name__ == "__main__":
    unittest.main()
