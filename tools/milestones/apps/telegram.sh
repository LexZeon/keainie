# shellcheck shell=bash disable=SC2034,SC2154
# Telegram 便携版 7.5.4：引导页走到要登录那步。targets.md 记的是「只到登录，不算过」：走到了也记不过
app_drive() {
    get telegram.zip https://github.com/telegramdesktop/tdesktop/releases/download/v7.5.4/td-portable-win-x64-7.5.4.zip 256:38e9883b491f1c7f3f5396e952c7fa5688ecd5c8e92945f9e28f7a34c853b274
    env_up
    unz "$A" "$DL/telegram.zip"
    start "$A/Telegram/Telegram.exe"
    waitwin 90 'Telegram|Qt' 300
    sleep 10
    step 引导页
    shot 0
    do_ "click $((WX + WW / 2)) $((WY + WH * 78 / 100))" "wait 3000"
    sleep 4
    shot 1
}
app_check() {
    die "停在登录页（看 1.png；不登录）"
}
