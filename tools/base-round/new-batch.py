#!/usr/bin/env python3
"""出新一批题：一条命令把文件和四处接线弄好（开发流程 v4，ADR 0252「流程改进日志」）。

    python3 -I tools/base-round/new-batch.py <文件名> <前缀> <批次说明> [--write]

- 文件名是 tools/nt-answers 下的 q_xxx.h（不带路径），已经有了就拒绝（2026-12-14 新建 q_link.h 时把已有的覆盖了）；
- 前缀是题名的开头，比如 NtSetInformationFile/link_，已经有题用了就拒绝；几个前缀用逗号隔开（问到几个调用的一批）；
- 接在整卷最后一批后面：probe.c 的 #include 和调用、answers.yml 里只在整卷问的 later、
  base/crates/host/tests/questions/main.rs 的 SYNC_IN_THE_WHOLE_PROBE；
- 前缀不是 Nt 开头的（比如 fastfail/、TimerResolution/），compare.awk 认得的前缀里也加上，不然整卷不算它的分
  （2026-12-14 TimerResolution/ 这一批漏了，round.sh 说新对 15 道，整卷分数却没动）。
- 不带 --write 只说要改什么。写出来的 .h 只是个架子，题自己写。
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
ANSWERS = ROOT / "tools/nt-answers"


def main(argv):
    args = [a for a in argv if a != "--write"]
    write = "--write" in argv
    if len(args) != 3:
        print(__doc__)
        return 2
    file_name, prefix_list, note = args
    prefixes = [p for p in prefix_list.split(",") if p]
    if not prefixes:
        print("要至少一个前缀")
        return 2
    prefix = prefixes[0]
    if not re.fullmatch(r"q_[a-z0-9_]+\.h", file_name):
        print(f"文件名要像 q_xxx.h：{file_name}")
        return 2
    stem = file_name[:-2]
    header = ANSWERS / file_name
    if header.exists():
        print(f"已经有 {header.relative_to(ROOT)} 了，换个名字（不覆盖）")
        return 1
    probe = ANSWERS / "probe.c"
    probe_text = probe.read_text(encoding="utf-8")
    if re.search(rf"\b{stem}\(", probe_text):
        print(f"probe.c 里已经有 {stem}() 了，换个名字")
        return 1
    for table in sorted(ANSWERS.glob("windows*/windows-*.tsv")):
        lines = table.read_text(encoding="utf-8").splitlines()
        for one in prefixes:
            if any(line.startswith(one) for line in lines):
                print(f"{table.relative_to(ROOT)} 里已经有 {one} 开头的题，换个前缀")
                return 1

    # 整卷最后一批：main 里最后一行单独的 q_xxx(); 调用，和它的 #include
    calls = re.findall(r"^    (q_[a-z0-9_]+)\(\);$", probe_text, re.M)
    last = calls[-1]
    include_line = f'#include "{last}.h"\n'
    call_line = f"    {last}();\n"
    if probe_text.count(include_line) != 1 or probe_text.count(call_line) != 1:
        print(f"probe.c 里找不到唯一的 {include_line.strip()} 和 {call_line.strip()}，手动接")
        return 1
    probe_new = probe_text.replace(include_line, include_line + f'#include "{stem}.h"\n').replace(
        call_line, call_line + f"    {stem}();\n"
    )

    workflow = ROOT / ".github/workflows/answers.yml"
    workflow_text = workflow.read_text(encoding="utf-8")
    later = re.search(r"^(\s*later='\^.*)\)'$", workflow_text, re.M)
    if not later:
        print("answers.yml 里找不到 later='^...)'，手动接")
        return 1
    workflow_new = workflow_text.replace(later.group(0), later.group(1) + "".join("|" + re.escape(one) for one in prefixes) + ")'", 1)

    questions = ROOT / "base/crates/host/tests/questions/main.rs"
    questions_text = questions.read_text(encoding="utf-8")
    start = questions_text.index("const SYNC_IN_THE_WHOLE_PROBE: &[&str] = &[")
    end = questions_text.index("\n];", start)
    questions_new = (
        questions_text[:end]
        + f"\n    // {note}（{file_name}），只在整卷问"
        + "".join(f'\n    "{one}",' for one in prefixes)
        + questions_text[end:]
    )

    compare = ROOT / "tools/nt-answers/compare.awk"
    compare_text = compare.read_text(encoding="utf-8")
    known = re.search(r"^\$1 !~ /\^\(([^)]*)\)", compare_text, re.M)
    if not known:
        print("compare.awk 里找不到认得的前缀，手动接")
        return 1
    groups = known.group(1).split("|")
    new_groups = []
    for one in prefixes:
        group = one.split("/")[0]
        if not re.fullmatch(r"Nt[A-Za-z]+", group) and group not in groups and group not in new_groups:
            new_groups.append(group)
    compare_new = compare_text
    if new_groups:
        compare_new = compare_text.replace(known.group(0), known.group(0)[:-1] + "".join("|" + g for g in new_groups) + ")", 1)
        notes = "".join(f"# {note}（{g}/，{file_name}）也单算一项。\n" for g in new_groups)
        compare_new = compare_new.replace("BEGIN { FS", notes + "BEGIN { FS", 1)

    skeleton = f"""/* SPDX-License-Identifier: MIT
 * {note}。整卷 {last} 后。只在本轮试卷建的新目录内建新文件，单次，不等不重试。
 * 公开依据：（写上用到的公开文档）。观察点按发生顺序记，所有 NT 数值为十六进制。
 * 出题清单（写完删掉这一段）：
 * - 打出来的数不能跟着机器、进程变：试卷目录带进程号，名字、路径的长度要和应有的比（打 same、full），别打原数（第五十六批踩过）；
 * - IO_STATUS_BLOCK、放结果的地方先填 0xa5，才看得出写没写；
 * - 每道自己建、自己删，删不掉打 cleanup=；只在试卷目录里动；
 * - 不等、不重试、不靠时间；会卡的调用放最后。 */

static void {stem}(void)
{{
    printf("{prefix}todo\\tnew\\n");
}}
"""
    print(f"新文件 {header.relative_to(ROOT)}（架子）")
    print(f"probe.c：{last} 后面接 {stem}")
    print(f"answers.yml：later 加 {'|'.join(re.escape(one) for one in prefixes)}")
    print(f"questions/main.rs：SYNC_IN_THE_WHOLE_PROBE 加 {', '.join(prefixes)}")
    if new_groups:
        print(f"compare.awk：认得的前缀加 {', '.join(new_groups)}")
    if not write:
        print("（没写，加 --write 才写）")
        return 0
    header.write_text(skeleton, encoding="utf-8")
    probe.write_text(probe_new, encoding="utf-8")
    workflow.write_text(workflow_new, encoding="utf-8")
    questions.write_text(questions_new, encoding="utf-8")
    compare.write_text(compare_new, encoding="utf-8")
    print("写好了。题写完后：两种位宽编一遍（answers.sh build），推到 answers-probe 跑两次，再 take-answers.py")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
