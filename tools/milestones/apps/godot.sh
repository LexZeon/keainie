# shellcheck shell=bash disable=SC2034,SC2154
# Godot 4.8：建项目、进编辑器、跑起来
app_drive() {
    get godot.zip https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_win64.exe.zip 256:a7e86c1dcbf8a1846f5f26c3d35a2bdd222459b5fc74c52f13f4422941e38001
    env_up
    unz "$A" "$DL/godot.zip"
    start "$A/Godot_v4.8-stable_win64.exe" --audio-driver Dummy --project-manager
    waitwin 90 'Project Manager' 600
    sleep 8
    step 建项目
    do_ "click 661 569" "wait 3000"
    sleep 3
    do_ "click 848 762"
    sleep 9
    step 进编辑器
    waitwin 90 'New Game Project - Godot' 600
    sleep 15
    step 建场景并存
    do_ "click 153 181" "wait 3000"
    chord 11 53
    sleep 3
    key 0D
    sleep 5
    shot 1
    step 跑起来
    key 74
    sleep 5
    shot 2
    key 0D
    waitwin 60 'DEBUG' 300
    sleep 5
    shot 3
}
app_check() {
    step 核对
    local p s
    p=$(find "$C/users" -name project.godot | head -n 1)
    [ -n "$p" ] || die "没有 project.godot"
    s=$(find "${p%/*}" -maxdepth 1 -name '*.tscn' | head -n 1)
    [ -n "$s" ] || die "场景没存出来"
    cp "$p" "$s" "$OUT/"
    grep -q 'run/main_scene' "$p" || die "项目没设主场景，没跑起来"
    pass "建了项目和场景，跑起来开出游戏窗口"
}
