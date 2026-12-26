# shellcheck shell=bash disable=SC2034,SC2154
# HandBrake 1.12.0：把一段片子转成 MP4。.NET 10 桌面运行时用微软官方的压缩包放进环境
app_drive() {
    command -v ffprobe >/dev/null || die "这台机器没有 ffprobe"
    get handbrake.zip https://github.com/HandBrake/HandBrake/releases/download/1.12.0/HandBrake-1.12.0-x86_64-Win_GUI.zip 256:435b2ade519e2229fc1cc2268c8440578b4324d7d1a9ab3caf29749719a95c9f
    get dotnet-desktop.zip https://builds.dotnet.microsoft.com/dotnet/WindowsDesktop/10.0.16/windowsdesktop-runtime-10.0.16-win-x64.zip 512:081637c3a6da892d79d44b7590bbfb5d773788999b91b56dc3a944bc292f5c52a158861b3d71f685037702604aec89e48b2d938407d44b582eb80513de361a76
    get dotnet-runtime.zip https://builds.dotnet.microsoft.com/dotnet/Runtime/10.0.16/dotnet-runtime-10.0.16-win-x64.zip 512:49d59abed15d08c1369a9b8b4441dc472ef95a915d38c0c1090d0b2d6b5fa9e430cf4e6a410629afeab54dac4b3b0d102ebcdc07ae3930f5954dcf8fe0c30858
    env_up
    unz "$A" "$DL/handbrake.zip"
    mkdir -p "$C/Program Files/dotnet"
    unz "$C/Program Files/dotnet" "$DL/dotnet-runtime.zip"
    unz "$C/Program Files/dotnet" "$DL/dotnet-desktop.zip"
    make_avi "$W/t.avi"
    local e
    e=$(find "$A" -name HandBrake.exe | head -n 1)
    start "$e"
    waitwin 90 'HandBrake' 600
    sleep 10
    step 载入片子
    do_ "click 540 387" "wait 2000"
    sleep 3
    shot 1
    do_ "click 800 671"
    type_ 'C:\w\t.avi'
    do_ "key 0D" "wait 5000"
    sleep 8
    shot 2
    step 编码
    do_ "click 750 271" "wait 8000"
    sleep 20
    shot 3
}
app_check() {
    step 核对
    local f i=0
    f=''
    while [ -z "$f" ]; do
        f=$(find "$C/users" -name '*.mp4' -size +1000c 2>/dev/null | head -n 1)
        i=$((i + 1))
        [ "$i" -lt 30 ] || die "没编出 MP4"
        sleep 1
    done
    waitfile 30 "$f" 1000
    [ "$(duration "$f")" -ge 3 ] || die "MP4 时长不对"
    pass "${f##*/} $(duration "$f") 秒"
}
