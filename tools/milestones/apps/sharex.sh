# shellcheck shell=bash disable=SC2034,SC2154
# ShareX 22.5.0 便携版：截一张图、存盘
app_drive() {
    get sharex.zip https://github.com/ShareX/ShareX/releases/download/v22.5.0/ShareX-22.5.0-portable-x64.zip 256:52c398b3fc544c5ee37530f6272f52913aec0ea1dc7666ee50de2ab78bf0df4e
    env_up
    unz "$A" "$DL/sharex.zip"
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
    pass "截出 $(pngsize "$f") 的图"
}
