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
    step 走完上手页
    # 一共 5 页，右下角同一个位置是 Continue 或 Skip（第 4 页要登录，Skip）；不填邮箱、不登录
    local i
    for i in 1 2 3 4 5; do
        do_ "click 1160 734"
        sleep 2
    done
    shot 0
    step 生成一段音
    do_ "click 296 14"
    sleep 3
    shot 1
    # 菜单里的 Tone
    do_ "click 290 210"
    sleep 4
    shot 1b
    do_ "click 1000 702"
    sleep 4
    shot 2
    step 导出WAV
    do_ "key 11 down" "key 10 down" "key 45" "key 10 up" "key 11 up" "wait 3000"
    shot 3
    # 问往哪导：选本机（不上传）
    do_ "click 1064 704"
    sleep 5
    shot 4
    # 导出框缺省就是 WAV、存到文档下的 Audacity 文件夹：点 Export
    do_ "click 1148 780"
    sleep 6
    shot 5
}
app_check() {
    step 核对
    local f
    f=$(find "$C/users" -name '*.wav' -size +10000c | head -n 1)
    [ -n "$f" ] || die "没导出 WAV"
    waitfile 20 "$f" 10000
    local d
    d=$(duration "$f")
    [ "$d" -ge 1 ] || die "WAV 时长 $d 秒"
    pass "${f##*/} $d 秒"
}
