# shellcheck shell=bash disable=SC2034,SC2154
# KeePassXC 2.8.0：建库、存一条、关掉再开。库用密钥文件、不设主密码（不往任何框里输密码），
# 建库用它自带的 keepassxc-cli，存条目和重开在界面里做
app_drive() {
    get keepassxc.zip https://github.com/keepassxreboot/keepassxc/releases/download/2.8.0/KeePassXC-2.8.0-x64.zip 256:48ff4f088e9ce70e241da1270e5081528dba77c38b17dae4aa6690ffc50fc828
    env_up
    unz "$A" "$DL/keepassxc.zip"
    local d=("$A"/KeePassXC-*)
    CLI=${d[0]}/keepassxc-cli.exe
    step 建库
    cli 90 "$CLI" db-create --set-key-file 'C:\w\k.keyx' 'C:\w\db.kdbx' || die "db-create 失败"
    start "${d[0]}/KeePassXC.exe" --keyfile 'C:\w\k.keyx' 'C:\w\db.kdbx'
    # 头一回开先问查不查更新：点 No
    waitwin 90 '^window' 300
    sleep 5
    step 开库
    do_ "click 1131 558"
    sleep 3
    waitwin 60 'KeePassXC' 500
    sleep 5
    key 0D
    sleep 5
    shot 1
    step 存一条
    chord 11 4E
    sleep 2
    type_ m12entry
    key 0D
    sleep 2
    chord 11 53
    sleep 3
    shot 2
    step 关掉再开
    # Ctrl+Q 关掉后台子没有人回话，不当错
    st "key 11 down" >/dev/null
    st "key 51" >/dev/null
    st "key 11 up" >/dev/null
    sleep 5
    start "${d[0]}/KeePassXC.exe" --keyfile 'C:\w\k.keyx' 'C:\w\db.kdbx'
    waitwin 90 'KeePassXC' 500
    sleep 8
    key 0D
    sleep 5
    shot 3
}
app_check() {
    step 核对
    cli 90 "$CLI" ls --no-password -k 'C:\w\k.keyx' 'C:\w\db.kdbx' || die "库打不开"
    grep -q m12entry "$work/run" || die "库里没有那一条"
    waitfile 10 "$W/db.kdbx"
    pass "建库、存一条、关掉再开都在（截图 3.png）"
}
