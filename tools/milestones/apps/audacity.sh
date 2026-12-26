# shellcheck shell=bash disable=SC2034,SC2154
# Audacity 4.0.2：生成一段音、导出 WAV。菜单那两下的坐标要等菜单弹对地方以后再核一遍
app_drive() {
    command -v ffprobe >/dev/null || die "这台机器没有 ffprobe"
    get audacity.7z https://github.com/audacity/audacity/releases/download/Audacity-4.0.2/audacity-win-4.0.2-x86_64.7z 256:6f375602254672b4f0db959e8b1e6fd46a97462aeab85b7ff21e1e9d9a54c5b3
    env_up
    z7 "$A" "$DL/audacity.7z"
    local e
    e=$(find "$A" -iname 'audacity*.exe' | head -n 1)
    start "$e"
    waitwin 120 'Audacity' 600
    sleep 10
    step 生成一段音
    do_ "click 296 14" "wait 2000"
    sleep 2
    shot 1
    do_ "key 28" "key 0D" "wait 3000"
    key 0D
    sleep 3
    shot 2
    step 导出WAV
    do_ "key 11 down" "key 10 down" "key 45" "key 10 up" "key 11 up" "wait 3000"
    shot 3
    chord 11 41
    type_ 'C:\w\out.wav'
    key 0D
    sleep 3
}
app_check() {
    step 核对
    waitfile 20 "$W/out.wav" 10000
    local d
    d=$(duration "$W/out.wav")
    [ "$d" -ge 1 ] || die "WAV 时长 $d 秒"
    pass "out.wav $d 秒"
}
