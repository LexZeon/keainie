# shellcheck shell=bash disable=SC2034,SC2154
# OBS Studio 33.0.3：录五秒屏、放得出来（用 ffprobe 打开核对）。停录和确认框那几下要等主窗口出得来以后再核一遍
app_drive() {
    command -v ffprobe >/dev/null || die "这台机器没有 ffprobe"
    get obs.zip https://github.com/obsproject/obs-studio/releases/download/33.0.3/OBS-Studio-33.0.3-Windows-x64.zip 256:18a68c325adbda6f6082d5281021a8d1e35a6432842800618e8690b71925c107
    env_up
    unz "$A" "$DL/obs.zip"
    : >"$A/portable_mode.txt"
    start "$A/bin/64bit/obs64.exe" --portable --multi --disable-updater --disable-shutdown-check --startrecording
    # 头一扇是「在 Wine 里跑」的提示框：点 Launch Anyway
    waitwin 90 '^window' 300
    sleep 5
    step 过Wine提示
    do_ "click 1052 581"
    step 主窗口
    sleep 20
    st windows
    shot 1
    step 关掉向导
    do_ "click 840 666"
    sleep 3
    step 加屏幕源
    do_ "click 24 939"
    sleep 3
    do_ "click 216 405"
    sleep 3
    shot 2
    do_ "key 0D"
    sleep 3
    step 选屏幕
    # Display 下拉框里选第一块屏，OK
    do_ "click 680 552"
    sleep 2
    do_ "key 28" "key 0D"
    sleep 2
    shot 2b
    do_ "click 880 760"
    sleep 3
    step 录
    do_ "click 1182 819"
    sleep 9
    shot 3
    do_ "click 1182 819"
    sleep 6
    shot 4
}
app_check() {
    step 核对
    local f
    f=$(find "$C/users" \( -name '*.mp4' -o -name '*.mkv' \) 2>/dev/null | head -n 1)
    [ -n "$f" ] || die "没有录像文件"
    waitfile 30 "$f" 1000
    [ "$(duration "$f")" -ge 5 ] || die "录像时长 $(duration "$f") 秒"
    # 录到的得是屏幕：抽一帧，数台子桌面那种蓝
    ffmpeg -v error -y -ss 4 -i "$f" -frames:v 1 "$OUT/frame.png" || die "录像放不出来"
    local n
    n=$(pixels "$OUT/frame.png" 'b>r+60 and 90<g<135')
    [ "$n" -gt 20000 ] || die "录像里没有屏幕画面（桌面蓝像素 ${n}，录了 $(duration "$f") 秒）"
    pass "录像 $(duration "$f") 秒"
}
