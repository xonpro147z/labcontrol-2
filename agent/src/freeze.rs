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

/// Thư mục tài khoản của `user`, chỉ chấp nhận tài khoản thường (không thuộc nhóm quản trị)
fn home_of(user: &str) -> Result<PathBuf> {
    if user.is_empty() || user.contains(['/', '\\', ':', '"', '\'', '$', '`']) || user.starts_with('.') {
        bail!("tên tài khoản không hợp lệ");
    }
    #[cfg(windows)]
    {
        // SID của tài khoản, và tài khoản có trong nhóm Administrators (S-1-5-32-544, tên nhóm khác nhau theo ngôn ngữ) không
        const PS: &str = r#"$ErrorActionPreference='Stop'
$sid=(New-Object Security.Principal.NTAccount($env:LC_USER)).Translate([Security.Principal.SecurityIdentifier]).Value
$g=(New-Object Security.Principal.SecurityIdentifier('S-1-5-32-544')).Translate([Security.Principal.NTAccount]).Value.Split('\')[-1]
$m=@(([ADSI]"WinNT://./$g,group").psbase.Invoke('Members') | ForEach-Object { (New-Object Security.Principal.SecurityIdentifier($_.GetType().InvokeMember('objectSid','GetProperty',$null,$_,$null),0)).Value })
"$sid|$($m -contains $sid)""#;
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", PS])
            .env("LC_USER", user).output()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let (sid, admin) = text.split_once('|').filter(|_| out.status.success())
            .ok_or_else(|| anyhow::anyhow!("không tìm thấy tài khoản {user}"))?;
        if !sid.starts_with("S-1-5-21-") {
            bail!("không đóng băng tài khoản hệ thống {user}");
        }
        if admin.eq_ignore_ascii_case("true") {
            bail!("không đóng băng tài khoản quản trị {user}");
        }
        // thư mục hồ sơ thật lấy từ ProfileList theo SID (không đoán C:\Users\<tên>)
        let k = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(format!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}"))
            .map_err(|_| anyhow::anyhow!("tài khoản {user} chưa đăng nhập lần nào (chưa có hồ sơ)"))?;
        let raw: String = k.get_value("ProfileImagePath")?;
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let p = PathBuf::from(raw.replace("%SystemDrive%", &drive));
        if !p.is_dir() || p.components().count() < 3 {
            bail!("thư mục hồ sơ {} không hợp lệ", p.display());
        }
        Ok(p)
    }
    #[cfg(not(windows))]
    {
        let passwd = std::fs::read_to_string("/etc/passwd")?;
        let f = passwd.lines().map(|l| l.split(':').collect::<Vec<_>>()).find(|f| f.len() >= 6 && f[0] == user)
            .ok_or_else(|| anyhow::anyhow!("không thấy tài khoản {user}"))?;
        if f[2] == "0" {
            bail!("không đóng băng tài khoản root");
        }
        let groups = std::process::Command::new("id").args(["-Gn", user]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        if groups.split_whitespace().any(|g| matches!(g, "sudo" | "admin" | "wheel" | "root")) {
            bail!("không đóng băng tài khoản quản trị {user} (thuộc nhóm sudo/admin)");
        }
        let home = PathBuf::from(f[5]);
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
            // chụp vào thư mục tạm; chỉ khi chép đủ mọi file mới thay bản mẫu và bật đóng băng.
            // Chụp dở (ổ đầy, file khóa, mất điện) thì giữ trạng thái "snapshot" để lần khởi động sau chụp lại,
            // tuyệt đối không dùng bản mẫu thiếu để trả về (sẽ xóa mất file của học sinh).
            let staging = tpl.with_file_name("home.new");
            let _ = std::fs::remove_dir_all(&staging);
            let errors = if !fits(&home, &staging) {
                tracing::warn!("Đóng băng: ổ đĩa không đủ chỗ để chụp bản mẫu {}", home.display());
                1
            } else {
                let _ = std::fs::create_dir_all(&staging);
                protect(tpl.parent().unwrap_or(&tpl));
                mirror(&home, &staging)
            };
            if errors == 0 && replace_dir(&staging, &tpl).is_ok() {
                f.state = "on".into();
                tracing::info!("Đóng băng: đã chụp bản mẫu {} ({:?})", home.display(), t.elapsed());
            } else {
                let _ = std::fs::remove_dir_all(&staging);
                tracing::warn!("Đóng băng: chụp bản mẫu chưa trọn vẹn ({errors} lỗi), chưa bật đóng băng; sẽ thử lại lần khởi động sau");
                return; // không ghi `boot`: lần khởi động sau thử lại
            }
        }
        "on" if tpl.is_dir() => {
            let errors = mirror(&tpl, &home);
            tracing::info!("Đóng băng: đã trả {} về bản mẫu ({errors} lỗi, {:?})", home.display(), t.elapsed());
        }
        _ => {}
    }
    f.boot = b;
    let _ = save(&f);
}

/// Đủ chỗ trống để chụp `src` vào ổ chứa `dst` không (chừa 1 GB)
fn fits(src: &Path, dst: &Path) -> bool {
    let need = dir_size(src);
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let probe = dst.ancestors().find(|p| p.exists()).unwrap_or(dst);
    let free = disks.list().iter().filter(|d| probe.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len()).map(|d| d.available_space()).unwrap_or(u64::MAX);
    free > need.saturating_add(1 << 30)
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten().map(|e| match std::fs::symlink_metadata(e.path()) {
        Ok(m) if m.is_dir() && !is_link(&m) => dir_size(&e.path()),
        Ok(m) if !is_link(&m) => m.len(),
        _ => 0,
    }).sum()
}

/// Thay thư mục `dst` bằng `src` (đổi tên, giữ bản cũ tới khi đổi xong)
fn replace_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    let old = dst.with_file_name("home.old");
    let _ = std::fs::remove_dir_all(&old);
    if dst.exists() {
        std::fs::rename(dst, &old)?;
    }
    std::fs::rename(src, dst)?;
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Bản mẫu chứa file của học sinh: chỉ quản trị viên / SYSTEM / root đọc được
fn protect(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::env::var("LABCONTROL_AGENT_DIR").is_err() {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(windows)]
    config::restrict(dir);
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

/// Làm `dst` giống hệt `src` (trừ thư mục KEEP ở mọi cấp). Lỗi từng file được ghi log, chạy tiếp; trả về số lỗi.
pub fn mirror(src: &Path, dst: &Path) -> usize {
    let mut errors = 0usize;
    let mut nested = 0usize; // lỗi trong thư mục con
    let mut log = |what: &str, p: &Path, e: std::io::Error| {
        errors += 1;
        tracing::warn!("Đóng băng: {what} {}: {e}", p.display());
    };
    if !src.is_dir() {
        return 1; // không có nguồn thì tuyệt đối không xóa gì ở đích
    }
    if let Err(e) = std::fs::create_dir_all(dst) {
        log("tạo", dst, e);
        return errors;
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
            if dm.is_dir() && !is_link(&dm) {
                remove_keeping(&d, &mut log);
            } else if let Err(e) = std::fs::remove_file(&d) {
                log("xóa", &d, e);
            }
        }
    }
    // chép thứ thiếu / khác
    let rd = match std::fs::read_dir(src) {
        Ok(rd) => rd,
        Err(e) => {
            log("đọc", src, e);
            return errors;
        }
    };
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
            nested += mirror(&s, &d);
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
    errors + nested
}

/// Xóa thư mục thừa nhưng giữ lại mọi thư mục KEEP bên trong (vd ThuMucMoi/BaiLam học sinh tạo sau khi chụp bản mẫu)
fn remove_keeping(dir: &Path, log: &mut impl FnMut(&str, &Path, std::io::Error)) {
    if !contains_keep(dir) {
        if let Err(e) = std::fs::remove_dir_all(dir) {
            log("xóa", dir, e);
        }
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if keep(&e.file_name()) {
            continue;
        }
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() && !is_link(&m) => remove_keeping(&p, log),
            Ok(_) => {
                if let Err(e) = std::fs::remove_file(&p) {
                    log("xóa", &p, e);
                }
            }
            Err(_) => {}
        }
    }
}

fn contains_keep(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| {
        keep(&e.file_name()) || std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_dir() && !is_link(&m) && contains_keep(&e.path()))
    })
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

    /// Chỉ đọc, không đụng hồ sơ: tên xấu bị từ chối; tài khoản quản trị (người chạy CI) bị từ chối.
    #[test]
    fn home_of_refuses_bad_and_admin() {
        for bad in ["", "..", "a/b", "a\\b", "x\"y", "$(id)", "`id`"] {
            assert!(home_of(bad).is_err(), "{bad}");
        }
        #[cfg(windows)]
        if std::env::var("CI").is_ok() {
            // runner GitHub chạy bằng tài khoản quản trị
            let me = std::env::var("USERNAME").unwrap();
            assert!(home_of(&me).is_err(), "tài khoản quản trị {me} phải bị từ chối");
        }
        #[cfg(unix)]
        assert!(home_of("root").is_err());
    }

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

    /// BaiLam / TuGiaoVien nằm trong thư mục cha mới tạo sau khi chụp bản mẫu vẫn được giữ, phần còn lại bị dọn
    #[test]
    fn keep_inside_new_parent() {
        let root = std::env::temp_dir().join(format!("lc-freeze2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (tpl, home) = (root.join("tpl"), root.join("home"));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(mirror(&home, &tpl), 0);
        std::fs::create_dir_all(home.join("Moi/Sau/BaiLam")).unwrap();
        std::fs::write(home.join("Moi/Sau/BaiLam/bai.sb3"), "x").unwrap();
        std::fs::create_dir_all(home.join("Moi/tuGiaoVien")).unwrap();
        std::fs::write(home.join("Moi/tuGiaoVien/de.pdf"), "x").unwrap();
        std::fs::write(home.join("Moi/rac.txt"), "r").unwrap();
        std::fs::create_dir_all(home.join("RacThuan/con")).unwrap();
        assert_eq!(mirror(&tpl, &home), 0);
        assert!(home.join("Moi/Sau/BaiLam/bai.sb3").exists());
        assert!(home.join("Moi/tuGiaoVien/de.pdf").exists());
        assert!(!home.join("Moi/rac.txt").exists());
        assert!(!home.join("RacThuan").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Quy trình khởi động: "snapshot" -> chụp trọn vẹn -> "on" -> lần sau trả về bản mẫu. Chạy trong thư mục cách ly.
    #[test]
    fn boot_snapshot_then_restore() {
        let root = std::env::temp_dir().join(format!("lc-freeze5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        std::fs::create_dir_all(home.join("Desktop")).unwrap();
        std::fs::write(home.join("Desktop/a.txt"), "mẫu").unwrap();
        std::env::set_var("LABCONTROL_AGENT_DIR", root.join("cfg"));
        save(&Freeze { user: "lc-test-khong-ton-tai".into(), home: home.display().to_string(), state: "snapshot".into(), boot: 0 }).unwrap();
        boot();
        assert_eq!(load().state, "on");
        assert!(template().join("Desktop/a.txt").exists());
        assert!(!template().with_file_name("home.new").exists());
        std::fs::write(home.join("Desktop/a.txt"), "sửa").unwrap();
        let mut f = load();
        f.boot = 0; // giả lập lần bật máy sau
        save(&f).unwrap();
        boot();
        assert_eq!(std::fs::read_to_string(home.join("Desktop/a.txt")).unwrap(), "mẫu");
        std::env::remove_var("LABCONTROL_AGENT_DIR");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Không có bản mẫu thì không xóa gì (mất bản mẫu không được làm mất dữ liệu)
    #[test]
    fn missing_template_deletes_nothing() {
        let root = std::env::temp_dir().join(format!("lc-freeze3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("a.txt"), "a").unwrap();
        assert!(mirror(&root.join("khong-co"), &home) > 0);
        assert!(home.join("a.txt").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Chụp bản mẫu lỗi (file không đọc được) thì báo lỗi để không bật đóng băng
    #[cfg(unix)]
    #[test]
    fn snapshot_error_is_counted() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe_is_root() {
            return; // root đọc được mọi file, không giả lập được lỗi quyền
        }
        let root = std::env::temp_dir().join(format!("lc-freeze4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("khoa.txt"), "x").unwrap();
        std::fs::set_permissions(home.join("khoa.txt"), std::fs::Permissions::from_mode(0o000)).unwrap();
        assert!(mirror(&home, &root.join("tpl")) > 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    fn unsafe_is_root() -> bool {
        std::process::Command::new("id").arg("-u").output().map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0").unwrap_or(false)
    }
}
