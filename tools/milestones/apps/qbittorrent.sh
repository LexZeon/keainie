# shellcheck shell=bash disable=SC2034,SC2154
# qBittorrent 5.3.2：下一个公开的种子。头一次开有 Legal Notice 同意框，不点：停在那里
app_drive() {
    get qbittorrent.exe https://sourceforge.net/projects/qbittorrent/files/qbittorrent-win32/qbittorrent-5.3.2/qbittorrent_5.3.2_x64_setup.exe/download 256:be11da32eeaedba833c0c05a01f763f0528c41afd020addfdf0f5c9b8d2f0984
    env_up
    z7 "$A" "$DL/qbittorrent.exe"
    start "$A/qbittorrent.exe"
    waitwin 90 'Legal|qBittorrent' 200
    sleep 5
    shot 1
}
app_check() {
    die "停在许可页（Legal Notice，看 1.png；不点同意）"
}
