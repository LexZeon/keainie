# shellcheck shell=bash disable=SC2034,SC2154
# MPC-HC 2.8.7：放一段片子（纯橙色的 AVI，截图里数橙色像素）
app_drive() {
    get mpchc.zip https://github.com/clsid2/mpc-hc/releases/download/2.8.7/MPC-HC.2.8.7.x64.zip 256:4b4cc555caefa144e051f0f2a76bad4e54175c522354fcba62834536fc33dbcb
    env_up
    unz "$A" "$DL/mpchc.zip"
    make_avi "$W/t.avi"
    local e
    e=$(find "$A" -name mpc-hc64.exe | head -n 1)
    start "$e" 'C:\w\t.avi' /play
    waitwin 90 'MediaPlayerClassicW' 300
    sleep 8
    step 不查更新
    do_ "click 1002 583" "wait 3000"
    sleep 5
    shot 1
}
app_check() {
    step 核对
    local n
    n=$(pixels "$OUT/1.png" "$orange")
    [ "$n" -gt 5000 ] || die "画面里没有片子（橙色像素 $n）"
    pass "片子在放（橙色像素 $n）"
}
