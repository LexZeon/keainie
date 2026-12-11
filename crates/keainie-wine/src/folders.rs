//! 新环境的用户文件夹不链到 Mac 上的真实文件夹（ADR 0040）。
//!
//! Wine 第一次建「文稿」「下载」「音乐」「图片」「视频」时，把它们做成指向 Mac 上同名文件夹的符号链接，
//! CrossOver 还在桌面文件夹里放一个指向 Mac 桌面的「My Mac Desktop」。这样游戏的存档、截图会写进用户的
//! Mac 文稿（比如 `~/Documents/My Games`），删掉环境也还留着，Windows 程序也能随手翻用户的文稿。
//! 建好环境后把这些链接换成环境里的空文件夹。Wine 只在文件夹不存在时才建链接，换掉以后不会再建回来。

use std::path::{Path, PathBuf};

/// 把 `drive_c/users/*/` 下指向环境外面的符号链接换成空文件夹，删掉这些文件夹里一层指向外面的链接
/// （桌面里的「My Mac Desktop」）。只动链接本身，不碰链接指向的 Mac 文件夹。返回动过的路径。
pub fn unlink_host_folders(prefix: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    let Ok(users) = std::fs::read_dir(prefix.join("drive_c/users")) else { return Ok(changed) };
    for user in users.flatten() {
        let user = user.path();
        if !is_real_dir(&user) {
            continue;
        }
        for entry in std::fs::read_dir(&user)?.flatten() {
            let path = entry.path();
            if points_outside(&path, prefix) {
                std::fs::remove_file(&path)?;
                std::fs::create_dir(&path)?;
                changed.push(path);
            } else if is_real_dir(&path) {
                for inner in std::fs::read_dir(&path)?.flatten() {
                    let inner = inner.path();
                    if points_outside(&inner, prefix) {
                        std::fs::remove_file(&inner)?;
                        changed.push(inner);
                    }
                }
            }
        }
    }
    changed.sort();
    Ok(changed)
}

fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

/// 是指向环境外面的符号链接（Wine 建的都是绝对路径）。
fn points_outside(path: &Path, prefix: &Path) -> bool {
    let is_link = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    is_link && std::fs::read_link(path).is_ok_and(|t| t.is_absolute() && !t.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn host_links_become_folders_and_targets_stay() {
        let root = std::env::temp_dir().join(format!("keainie-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mac = root.join("mac");
        let prefix = root.join("env/prefix");
        let user = prefix.join("drive_c/users/user");
        for d in ["Documents", "Desktop"] {
            std::fs::create_dir_all(mac.join(d)).unwrap();
        }
        std::fs::write(mac.join("Documents/keep.txt"), "mine").unwrap();
        std::fs::create_dir_all(user.join("Desktop")).unwrap();
        std::fs::create_dir_all(user.join("AppData")).unwrap();
        std::fs::create_dir_all(prefix.join("drive_c/users/Public/Documents")).unwrap();
        symlink(mac.join("Documents"), user.join("Documents")).unwrap();
        symlink(mac.join("Desktop"), user.join("Desktop/My Mac Desktop")).unwrap();
        // 指向环境里面的、相对路径的链接不动
        symlink(user.join("AppData"), user.join("Inside")).unwrap();
        symlink("AppData", user.join("Relative")).unwrap();

        let changed = unlink_host_folders(&prefix).unwrap();
        assert_eq!(changed, vec![user.join("Desktop/My Mac Desktop"), user.join("Documents")]);
        assert!(is_real_dir(&user.join("Documents")));
        assert_eq!(std::fs::read_dir(user.join("Documents")).unwrap().count(), 0);
        assert!(!user.join("Desktop/My Mac Desktop").exists());
        // Mac 上的文件一个都没动
        assert_eq!(std::fs::read_to_string(mac.join("Documents/keep.txt")).unwrap(), "mine");
        assert!(mac.join("Desktop").is_dir());
        assert!(std::fs::symlink_metadata(user.join("Inside")).unwrap().file_type().is_symlink());
        assert!(std::fs::symlink_metadata(user.join("Relative")).unwrap().file_type().is_symlink());
        // 再跑一次没有改动
        assert!(unlink_host_folders(&prefix).unwrap().is_empty());
        // 没有 users 文件夹（还没初始化）：什么都不做
        assert!(unlink_host_folders(&root.join("none")).unwrap().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
