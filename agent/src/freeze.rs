//! Đóng băng mức 1: mỗi lần máy khởi động, tài khoản học sinh được trả về đúng như bản mẫu
//! (hình nền, biểu tượng, cài đặt, file linh tinh...). Thư mục bài làm (BaiLam, TuGiaoVien) được giữ nguyên.
//!
//! Helper (root / SYSTEM) làm việc này lúc khởi động, trước khi học sinh đăng nhập:
//!  - trạng thái "snapshot": chép thư mục tài khoản thành bản mẫu rồi chuyển sang "on"
//!  - trạng thái "on": chép bản mẫu đè lại thư mục tài khoản (chỉ file khác nhau), xóa file thừa

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use crate::config;

/// Thư mục không bao giờ bị xóa hay ghi đè (ở bất kỳ cấp nào trong thư mục tài khoản)
const KEEP: [&str; 2] = ["BaiLam", "TuGiaoVien"];

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Freeze {
    pub user: String,
    pub home: String,
    /// "" | "snapshot" | "on"
    pub state: String,
    /// lần khởi động đã xử lý (để không làm hai lần trong một lần bật máy)
    pub boot: u64,
}

fn state_path() -> PathBuf {
    config::dir().join("freeze.json")
}

fn template() -> PathBuf {
    config::dir().join("freeze").join("home")
}

pub fn load() -> Freeze {
    std::fs::read(state_path()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

fn save(f: &Freeze) -> Result<()> {
    std::fs::create_dir_all(config::dir())?;
    std::fs::write(state_path(), serde_json::to_vec_pretty(f)?)?;
    config::restrict(&state_path());
    Ok(())
}

/// Thư mục tài khoản của `user`, chỉ chấp nhận tài khoản thường (không phải root / Administrator)
fn home_of(user: &str) -> Result<PathBuf> {
    if user.is_empty() || user.contains(['/', '\\', ':']) || user.starts_with('.') {
        bail!("tên tài khoản không hợp lệ");
    }
    #[cfg(windows)]
    {
        let bad = ["administrator", "admin", "public", "default", "default user", "all users"];
        if bad.contains(&user.to_lowercase().as_str()) {
            bail!("không đóng băng tài khoản {user}");
        }
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let p = PathBuf::from(format!("{drive}\\Users\\{user}"));
        if !p.is_dir() {
            bail!("không thấy thư mục {}", p.display());
        }
        Ok(p)
    }
    #[cfg(not(windows))]
    {
        if user == "root" {
            bail!("không đóng băng tài khoản root");
        }
        let passwd = std::fs::read_to_string("/etc/passwd")?;
        let home = passwd.lines().map(|l| l.split(':').collect::<Vec<_>>())
            .find(|f| f.len() >= 6 && f[0] == user).map(|f| PathBuf::from(f[5]))
            .ok_or_else(|| anyhow::anyhow!("không thấy tài khoản {user}"))?;
        if !home.starts_with("/home/") || home.components().count() < 3 || !home.is_dir() {
            bail!("thư mục tài khoản {} không hợp lệ", home.display());
        }
        Ok(home)
    }
}

/// Giáo viên bật / tắt đóng băng. Có hiệu lực từ lần khởi động sau.
pub fn set(on: bool, user: &str) -> Result<Freeze> {
    let mut f = load();
    if on {
        let home = home_of(user)?;
        f = Freeze { user: user.into(), home: home.display().to_string(), state: "snapshot".into(), boot: f.boot };
    } else {
        f.state.clear();
    }
    save(&f)?;
    Ok(f)
}

fn boot_id() -> u64 {
    sysinfo::System::boot_time() / 60
}

/// Học sinh đang đăng nhập (có tiến trình chạy dưới tài khoản đó) thì không đụng tới thư mục
fn user_active(f: &Freeze) -> bool {
    #[cfg(windows)]
    {
        // hồ sơ đang dùng thì NTUSER.DAT bị khóa
        let dat = Path::new(&f.home).join("NTUSER.DAT");
        dat.exists() && std::fs::OpenOptions::new().write(true).open(&dat).is_err()
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("pgrep").args(["-u", &f.user]).output().map(|o| o.status.success()).unwrap_or(false)
    }
}

/// Chạy lúc Helper khởi động (một lần mỗi lần bật máy)
pub fn boot() {
    let mut f = load();
    let b = boot_id();
    if f.state.is_empty() || f.boot == b {
        return;
    }
    if user_active(&f) {
        tracing::warn!("Đóng băng: {} đang đăng nhập, bỏ qua lần này", f.user);
        return;
    }
    let (home, tpl) = (PathBuf::from(&f.home), template());
    let t = std::time::Instant::now();
    match f.state.as_str() {
        "snapshot" => {
            let _ = std::fs::create_dir_all(&tpl);
            mirror(&home, &tpl);
            f.state = "on".into();
            tracing::info!("Đóng băng: đã chụp bản mẫu {} ({:?})", home.display(), t.elapsed());
        }
        "on" if tpl.is_dir() => {
            mirror(&tpl, &home);
            tracing::info!("Đóng băng: đã trả {} về bản mẫu ({:?})", home.display(), t.elapsed());
        }
        _ => {}
    }
    f.boot = b;
    let _ = save(&f);
}

fn keep(name: &std::ffi::OsStr) -> bool {
    KEEP.iter().any(|k| name.eq_ignore_ascii_case(k))
}

#[cfg(windows)]
fn is_link(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_type().is_symlink() || m.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT (junction)
}
#[cfg(not(windows))]
fn is_link(m: &std::fs::Metadata) -> bool {
    m.file_type().is_symlink()
}

/// Làm `dst` giống hệt `src` (trừ thư mục KEEP). Lỗi từng file được ghi log rồi bỏ qua.
pub fn mirror(src: &Path, dst: &Path) {
    let log = |what: &str, p: &Path, e: std::io::Error| tracing::warn!("Đóng băng: {what} {}: {e}", p.display());
    if !src.is_dir() {
        return; // không có nguồn thì tuyệt đối không xóa gì ở đích
    }
    if let Err(e) = std::fs::create_dir_all(dst) {
        return log("tạo", dst, e);
    }
    copy_owner(src, dst);
    // xóa thứ thừa
    if let Ok(rd) = std::fs::read_dir(dst) {
        for e in rd.flatten() {
            let (name, d) = (e.file_name(), e.path());
            if keep(&name) {
                continue;
            }
            let Ok(dm) = std::fs::symlink_metadata(&d) else { continue };
            let s = src.join(&name);
            let sm = std::fs::symlink_metadata(&s).ok();
            let same_kind = sm.as_ref().is_some_and(|sm| sm.is_dir() == dm.is_dir() && is_link(sm) == is_link(&dm));
            if same_kind {
                continue;
            }
            if cfg!(windows) && is_link(&dm) {
                continue; // junction Windows tự tạo (Application Data...): để nguyên
            }
            let r = if dm.is_dir() && !is_link(&dm) { std::fs::remove_dir_all(&d) } else { std::fs::remove_file(&d) };
            if let Err(e) = r {
                log("xóa", &d, e);
            }
        }
    }
    // chép thứ thiếu / khác
    let Ok(rd) = std::fs::read_dir(src) else { return };
    for e in rd.flatten() {
        let (name, s) = (e.file_name(), e.path());
        if keep(&name) {
            continue;
        }
        let d = dst.join(&name);
        let Ok(sm) = std::fs::symlink_metadata(&s) else { continue };
        if is_link(&sm) {
            #[cfg(unix)]
            if let Ok(target) = std::fs::read_link(&s) {
                if std::fs::read_link(&d).ok() != Some(target.clone()) {
                    let _ = std::fs::remove_file(&d);
                    if let Err(e) = std::os::unix::fs::symlink(&target, &d) {
                        log("tạo liên kết", &d, e);
                    }
                    copy_owner(&s, &d);
                }
            }
            continue;
        }
        if sm.is_dir() {
            mirror(&s, &d);
            continue;
        }
        let dm = std::fs::symlink_metadata(&d).ok();
        let same = dm.is_some_and(|dm| dm.len() == sm.len() && dm.modified().ok() == sm.modified().ok());
        if same {
            continue;
        }
        match std::fs::copy(&s, &d) {
            Ok(_) => {
                if let (Ok(t), Ok(f)) = (sm.modified(), std::fs::OpenOptions::new().write(true).open(&d)) {
                    let _ = f.set_modified(t);
                }
                copy_owner(&s, &d);
            }
            Err(e) => log("chép", &d, e),
        }
    }
}

/// Giữ đúng chủ sở hữu (Linux): Helper chạy root, file chép ra phải vẫn thuộc về học sinh
fn copy_owner(src: &Path, dst: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = std::fs::symlink_metadata(src) {
            let _ = std::os::unix::fs::lchown(dst, Some(m.uid()), Some(m.gid()));
        }
    }
    #[cfg(not(unix))]
    let _ = (src, dst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_restores_and_keeps_work() {
        let root = std::env::temp_dir().join(format!("lc-freeze-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (tpl, home) = (root.join("tpl"), root.join("home"));
        std::fs::create_dir_all(home.join("Desktop/BaiLam")).unwrap();
        std::fs::write(home.join("Desktop/a.txt"), "mẫu").unwrap();
        std::fs::write(home.join(".config"), "x").unwrap();
        mirror(&home, &tpl); // chụp bản mẫu
        // học sinh làm bừa
        std::fs::write(home.join("Desktop/a.txt"), "bị sửa!").unwrap();
        std::fs::write(home.join("Desktop/rac.txt"), "rác").unwrap();
        std::fs::create_dir_all(home.join("thu muc rac/con")).unwrap();
        std::fs::remove_file(home.join(".config")).unwrap();
        std::fs::write(home.join("Desktop/BaiLam/bai1.sb3"), "bài làm").unwrap();
        mirror(&tpl, &home); // khởi động lại
        assert_eq!(std::fs::read_to_string(home.join("Desktop/a.txt")).unwrap(), "mẫu");
        assert!(!home.join("Desktop/rac.txt").exists());
        assert!(!home.join("thu muc rac").exists());
        assert!(home.join(".config").exists());
        assert_eq!(std::fs::read_to_string(home.join("Desktop/BaiLam/bai1.sb3")).unwrap(), "bài làm");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
