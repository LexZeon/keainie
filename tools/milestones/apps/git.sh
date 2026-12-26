# shellcheck shell=bash disable=SC2034,SC2154
# Git for Windows 2.56.1.2（便携版）：bash 里建库、提交、clone
app_drive() {
    get git.7z.exe https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/PortableGit-2.56.1.2-64-bit.7z.exe 256:61c3b2828a05e801c8b0f70abfd6df3d8af8c25dfd117d96aadb28f6f326f391
    env_up
    z7 "$A" "$DL/git.7z.exe"
    printf 'set -e\ncd /c/w\ngit init -q src\ncd src\necho hi > a.txt\ngit add a.txt\ngit -c user.name=t -c user.email=t@example.invalid commit -qm one\ncd ..\ngit clone -q src dst\ngit -C dst log --format=%%s > log.txt\n' >"$W/t.sh"
    step 在bash里做
    cli 200 "$A/bin/bash.exe" --login 'C:\w\t.sh' || die "bash 退出 $?"
}
app_check() {
    step 核对
    waitfile 10 "$W/log.txt"
    [ "$(cat "$W/log.txt")" = one ] && [ "$(tr -d '\r' <"$W/dst/a.txt")" = hi ] || die "clone 出来的不对"
    pass "bash 里建库、提交、clone"
}
