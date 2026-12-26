# shellcheck shell=bash disable=SC2034,SC2154
# OBS Studio 33.0.3：录五秒屏、放得出来（用 ffprobe 打开核对）。停录和确认框那几下要等主窗口出得来以后再核一遍
app_drive() {
    command -v ffprobe >/dev/null || die "这台机器没有 ffprobe"
    get obs.zip https://github.com/obsproject/obs-studio/releases/download/33.0.3/OBS-Studio-33.0.3-Windows-x64.zip 256:18a68c325adbda6f6082d5281021a8d1e35a6432842800618e8690b71925c107
    env_up
    unz "$A" "$DL/obs.zip"
    : >"$A/portable_mode.txt"
    start "$A/bin/64bit/obs64.exe" --portable --multi --disable-updater --disable-shutdown-check --startrecording
    waitwin 90 'OBS' 300
    sleep 8
    step 过Wine提示
    do_ "click 1052 581" "wait 6000"
    sleep 12
    shot 1
    step 停录
    do_ "key 12 down" "key 73" "key 12 up" "wait 2000"
    key 0D
    sleep 6
    shot 2
}
app_check() {
    step 核对
    local f
    f=$(find "$C/users" \( -name '*.mp4' -o -name '*.mkv' \) 2>/dev/null | head -n 1)
    [ -n "$f" ] || die "没有录像文件"
    waitfile 30 "$f" 1000
    [ "$(duration "$f")" -ge 5 ] || die "录像时长 $(duration "$f") 秒"
    pass "录像 $(duration "$f") 秒"
}
