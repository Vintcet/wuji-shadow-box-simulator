use super::UpdateInfo;
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use tauri::{AppHandle, Manager};

#[cfg(windows)]
pub(super) fn is_installed(exe: &Path) -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    // This is the current-user NSIS install location, including user-selected directories.
    let Ok(key) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\wuji\武技殊影图开图模拟器")
    else {
        return false;
    };
    let Ok(dir) = key.get_value::<String, _>("") else {
        return false;
    };
    let installed = Path::new(&dir).join("wuji-shadow-box-simulator.exe");
    matches!((installed.canonicalize(), exe.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

#[cfg(not(windows))]
pub(super) fn is_installed(_: &Path) -> bool {
    false
}

fn installer_path(app: &AppHandle, version: &str) -> Result<PathBuf, String> {
    let cache = app.path().app_cache_dir().map_err(|_| "无法定位更新目录")?;
    Ok(cache
        .join("updates")
        .join(format!("wuji-setup-{version}.exe")))
}

pub(crate) fn clean_installer(app: &AppHandle) {
    if let Ok(path) = installer_path(app, env!("CARGO_PKG_VERSION")) {
        let _ = fs::remove_file(path);
    }
}

// Keep the old program beside the new one. A failed move or process launch must restore it.
fn swap_portable(
    current: &Path,
    staged: &Path,
    start: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), String> {
    let backup = current.with_extension(format!("exe.{}.wuji-bak", env!("CARGO_PKG_VERSION")));
    if backup.try_exists().map_err(|e| e.to_string())? {
        return Err(format!("请先移走已有的备份文件 {}", backup.display()));
    }
    fs::rename(current, &backup).map_err(|e| format!("无法备份绿色版，请检查目录写入权限。{e}"))?;
    if let Err(error) = fs::rename(staged, current).and_then(|_| start(current)) {
        fs::rename(&backup, current)
            .map_err(|e| format!("请从 {} 恢复原程序。{e}", backup.display()))?;
        return Err(format!("绿色版更新失败，已恢复原文件。{error}"));
    }
    Ok(())
}

pub(super) fn launch(app: &AppHandle, update: &UpdateInfo, bytes: &[u8]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| "无法定位当前程序")?;
    if update.installed != is_installed(&exe) {
        return Err("应用位置已变化，请重新检查更新。".into());
    }
    let path = if update.installed {
        installer_path(app, &update.version.to_string())?
    } else {
        exe.with_file_name(format!("wuji-{:016x}.exe", rand::random::<u64>()))
    };
    let dir = path.parent().ok_or("无法定位更新目录")?;
    fs::create_dir_all(dir).map_err(|e| format!("无法创建更新目录。{e}"))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| {
            format!(
                "无法创建更新文件，请检查目录写入权限或移走残留文件 {}。{e}",
                path.display()
            )
        })?;
    let result = (|| {
        output
            .write_all(bytes)
            .and_then(|_| output.sync_all())
            .map_err(|e| format!("写入更新失败。{e}"))?;
        drop(output);
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Allow renaming the portable executable, but no writes while verifying and launching.
            options.share_mode(if update.installed { 1 } else { 1 | 4 });
        }
        let mut file = options.open(&path).map_err(|e| e.to_string())?;
        let mut saved = Vec::new();
        (&mut file)
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut saved)
            .map_err(|e| e.to_string())?;
        update.artifact.verify(&saved)?;

        if update.installed {
            Command::new(&path)
                .current_dir(dir)
                .args(["/P", "/UPDATE", "/R"])
                .spawn()
                .map_err(|e| format!("无法启动安装程序。{e}"))?;
            Ok(())
        } else {
            swap_portable(&exe, &path, |program| {
                Command::new(program).current_dir(dir).spawn().map(|_| ())
            })
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exercise Windows executable locking in a disposable copy of this test process.
    #[cfg(windows)]
    #[test]
    #[ignore = "copies the test executable into the temporary directory"]
    fn running_portable_can_swap_and_restart() {
        let program = std::env::current_exe().unwrap();
        let name = "绿色版 更新测试.exe";
        if program.file_name().unwrap() == name {
            let staged = program.with_file_name("staged.exe");
            use std::os::windows::fs::OpenOptionsExt;
            let _verified = OpenOptions::new()
                .read(true)
                .share_mode(1 | 4)
                .open(&staged)
                .unwrap();
            swap_portable(&program, &staged, |path| {
                let status = Command::new(path).arg("--list").output()?.status;
                if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other("restart failed"))
                }
            })
            .unwrap();
            return;
        }
        let dir = std::env::temp_dir().join(format!("wuji-restart-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let current = dir.join(name);
        fs::copy(&program, &current).unwrap();
        fs::copy(&program, dir.join("staged.exe")).unwrap();
        let status = Command::new(&current)
            .args([
                "running_portable_can_swap_and_restart",
                "--ignored",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        let backup = current.with_extension(format!("exe.{}.wuji-bak", env!("CARGO_PKG_VERSION")));
        assert!(backup.is_file() && current.is_file());
        fs::remove_file(backup).unwrap();
        fs::remove_file(current).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn portable_keeps_original_name_and_recovers_on_launch_failure() {
        let dir = std::env::temp_dir().join(format!("wuji-test-{}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("自定义 文件名.exe");
        let staged = dir.join("staged.exe");
        fs::write(&exe, b"old").unwrap();
        fs::write(&staged, b"new").unwrap();
        assert!(swap_portable(&exe, &staged, |_| Err(io::Error::other("failed"))).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        fs::write(&staged, b"new").unwrap();
        swap_portable(&exe, &staged, |path| {
            assert_eq!(path, exe);
            assert_eq!(fs::read(path)?, b"new");
            Ok(())
        })
        .unwrap();
        let backup = exe.with_extension(format!("exe.{}.wuji-bak", env!("CARGO_PKG_VERSION")));
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        fs::remove_file(backup).unwrap();
        fs::remove_file(exe).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
