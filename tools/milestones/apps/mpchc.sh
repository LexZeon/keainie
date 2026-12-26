# shellcheck shell=bash disable=SC2034,SC2154
# MPC-HC 2.8.7：放一段片子（纯橙色的 H.264 MP4，隔 2 秒截两张、两张都数得到橙色才算在放）
# 没压缩的 RGB AVI 在它缺省的渲染器里是黑的（另记待办），这里用平常的 MP4
app_drive() {
    command -v ffmpeg >/dev/null || die "这台机器没有 ffmpeg"
    get mpchc.zip https://github.com/clsid2/mpc-hc/releases/download/2.8.7/MPC-HC.2.8.7.x64.zip 256:4b4cc555caefa144e051f0f2a76bad4e54175c522354fcba62834536fc33dbcb
    env_up
    unz "$A" "$DL/mpchc.zip"
    ffmpeg -v error -f lavfi -i color=c=0xF07814:s=640x360:r=25:d=100 -c:v libx264 -pix_fmt yuv420p "$W/t.mp4" || die "造不出片子"
    local e
    e=$(find "$A" -name mpc-hc64.exe | head -n 1)
    start "$e" 'C:\w\t.mp4' /play
    waitwin 90 'MediaPlayerClassicW' 300
    sleep 8
    # 更新框在才点：没有框时点到的是画面，会暂停
    if st windows | grep -a -q '#32770'; then
        step 不查更新
        do_ "click 1002 583"
        sleep 5
    fi
    step 截两张
    shot 1
    sleep 2
    shot 2
}
app_check() {
    step 核对
    local a b
    a=$(pixels "$OUT/1.png" "$orange")
    b=$(pixels "$OUT/2.png" "$orange")
    [ "$a" -gt 5000 ] && [ "$b" -gt 5000 ] || die "画面里没有片子（两张的橙色像素 ${a}、${b}）"
    pass "片子在放（两张的橙色像素 ${a}、${b}）"
}
