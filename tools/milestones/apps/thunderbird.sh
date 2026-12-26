# shellcheck shell=bash disable=SC2034,SC2154
# Thunderbird 153.9.0esr：账户向导走到要登录那步。targets.md 记的是「只到登录，不算过」：走到了也记不过
app_drive() {
    get thunderbird.exe https://archive.mozilla.org/pub/thunderbird/releases/153.9.0esr/win64/en-US/Thunderbird%20Setup%20153.9.0esr.exe 256:ac273a2a27882c42ab1692620fd975c4544c3d5184a0ff838961bd4b7f72b70f
    env_up
    z7 "$A" "$DL/thunderbird.exe"
    start "$A/core/thunderbird.exe" -no-remote
    waitwin 120 'Thunderbird|Mozilla' 600
    sleep 12
    step 账户向导
    type_ 'Test 123'
    sleep 3
    shot 1
}
app_check() {
    die "停在登录页（账户向导画出来、打得进字，看 1.png；不登录）"
}
