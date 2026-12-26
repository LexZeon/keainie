# shellcheck shell=bash disable=SC2034,SC2154
# WinSCP 6.7.2（32 位便携版）：建文件夹、本机拷一份
app_drive() {
    get winscp32.zip https://winscp.net/download/WinSCP-6.7.2-Portable.zip/download 256:003abeb70e01674b3b817e0df748f5d431950cdc05c69f93908fa6ad5a716fd9
    env_up
    unz "$A" "$DL/winscp32.zip"
    local u
    u=$(find "$C/users" -maxdepth 2 -name Documents ! -path '*Public*' | head -n 1)
    [ -n "$u" ] || die "没有文档文件夹"
    echo 'copy me' >"$u/aaa.txt"
    DOCS=$u
    start "$A/WinSCP.exe"
    waitwin 90 'Login' 300
    sleep 3
    step 关掉登录框
    do_ "click 758 540" "wait 1500"
    sleep 2
    step 建文件夹
    do_ "key 76" "wait 1500"
    type_ sweepdir
    key 0D
    sleep 3
    shot 1
    step 拷一份
    # 右边进 sweepdir，左边点中 aaa.txt，F5 拷过去（本机到本机）
    do_ "double 610 262" "wait 1500"
    sleep 2
    do_ "click 72 278" "key 74" "wait 1500"
    shot 2
    key 0D
    sleep 3
    shot 3
}
app_check() {
    step 核对
    [ -d "$DOCS/sweepdir" ] || die "文件夹没建出来"
    cmp -s "$DOCS/sweepdir/aaa.txt" "$DOCS/aaa.txt" || die "没拷出那一份"
    cp "$DOCS/sweepdir/aaa.txt" "$OUT/copied.txt"
    pass "建了文件夹、拷出一份内容一样的文件"
}
