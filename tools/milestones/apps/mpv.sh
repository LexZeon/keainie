# shellcheck shell=bash disable=SC2034,SC2154
# mpv 0.42.0：放一段片子。不出声（--ao=null）
app_drive() {
    get mpv.zip https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-x86_64-pc-windows-msvc.zip 256:8dd69cbab079086765fa5d873c09513b2834b85d146c1301718a757e8c0595ef
    env_up
    unz "$A" "$DL/mpv.zip"
    make_avi "$W/t.avi"
    local e
    e=$(find "$A" -name mpv.exe | head -n 1)
    start "$e" --ao=null --force-window --loop-file=inf 'C:\w\t.avi'
    waitwin 60 'mpv' 200
    sleep 5
    shot 1
}
app_check() {
    step 核对
    local n
    n=$(pixels "$OUT/1.png" "$orange")
    [ "$n" -gt 5000 ] || die "画面里没有片子（橙色像素 ${n}）"
    pass "片子在放（橙色像素 ${n}）"
}
