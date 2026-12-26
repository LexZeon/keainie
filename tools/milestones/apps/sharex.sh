# shellcheck shell=bash disable=SC2034,SC2154
# ShareX 22.5.0 便携版：截一张图、存盘
app_drive() {
    get sharex.zip https://github.com/ShareX/ShareX/releases/download/v22.5.0/ShareX-22.5.0-portable-x64.zip 256:52c398b3fc544c5ee37530f6272f52913aec0ea1dc7666ee50de2ab78bf0df4e
    env_up
    unz "$A" "$DL/sharex.zip"
    # 旁边开着的另一个程序：它的白底、它里面的字要在图里
    start "$C/windows/notepad.exe"
    waitwin 60 'Notepad'
    do_ "move 0 0"
    type_ 'another program'
    NX=$WX NY=$WY NW=$WW NH=$WH
    start "$A/ShareX.exe"
    waitwin 120 'ShareX' 300
    sleep 12
    step 过欢迎页
    do_ "click 1216 927" "wait 5000"
    sleep 7
    step 整屏截图
    do_ "click 622 245" "wait 2000"
    sleep 4
    do_ "click 829 251" "wait 4000"
    sleep 6
    shot 1
}
app_check() {
    step 核对
    local f
    f=$(find "$C" -path '*Screenshots*' -name '*.png' | head -n 1)
    [ -n "$f" ] || die "没存出截图"
    waitfile 10 "$f" 1000
    [ "$(pngsize "$f")" = 1920x1080 ] || die "截图大小 $(pngsize "$f")"
    # 记事本靠右下的一角（左边、上边可能给 ShareX 自己盖住）
    local white
    white=$(pixels "$f" 'r>250 and g>250 and b>250' $((NX + NW * 3 / 4)) $((NY + NH * 3 / 4)) $((NX + NW - 30)) $((NY + NH - 30)))
    [ "$white" -gt 2000 ] || die "图里没有旁边开着的记事本（白点 ${white}）"
    pass "截出 $(pngsize "$f") 的图，旁边开着的记事本也在里面"
}
