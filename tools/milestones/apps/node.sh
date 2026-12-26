# shellcheck shell=bash disable=SC2034,SC2154
# Node.js 26.15.1：跑脚本，npm 列版本
app_drive() {
    get node.zip https://nodejs.org/dist/v26.15.1/node-v26.15.1-win-x64.zip 256:d2547f11d5f9b9d227c73ae32ce7c47ea9acfdf1fe77421268909c5e0c37de1e
    env_up
    unz "$A" "$DL/node.zip"
    local n=("$A"/node-*)
    step 做
    cli 90 "${n[0]}/node.exe" -e "require('fs').writeFileSync('C:/w/a.txt','ok '+[1,2,3].reduce((x,y)=>x+y))" || die 脚本失败
    cli 180 "${n[0]}/node.exe" "$(win "${n[0]}")\\node_modules\\npm\\bin\\npm-cli.js" view lodash versions --json --no-update-notifier || die "npm 失败"
    cp "$work/run" "$W/versions.json"
}
app_check() {
    step 核对
    waitfile 10 "$W/a.txt"
    [ "$(cat "$W/a.txt")" = "ok 6" ] || die "脚本写的不对"
    waitfile 10 "$W/versions.json" 100
    grep -q '"4.17.21"' "$W/versions.json" || die "版本单里没有 4.17.21"
    pass "脚本写出 ok 6，npm 列出版本单"
}
