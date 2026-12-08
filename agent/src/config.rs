//! Cấu hình máy học sinh (chỉ quản trị viên/SYSTEM đọc-ghi được, vì có mật khẩu phòng).
//!
//! Agent chạy dưới tài khoản học sinh nên KHÔNG đọc trực tiếp file này: nó hỏi Helper (dịch vụ quyền cao)
//! qua cổng nội bộ 127.0.0.1. Khi chạy thử không có Helper, Agent đọc file trực tiếp nếu có quyền.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Config {
    /// Mật khẩu phòng dùng để ghép máy với máy giáo viên (rỗng = không ghép máy mới)
    #[serde(default)]
    pub password: String,
    /// Tên phòng: chỉ nối tới máy giáo viên cùng phòng (rỗng = mọi máy giáo viên)
    #[serde(default)]
    pub room: String,
    /// Tên hiển thị của máy; rỗng = tên máy tính
    #[serde(default)]
    pub name: String,
    /// Mã giáo viên (khóa công khai) đã ghép thành công
    #[serde(default)]
    pub teachers: Vec<String>,
    /// Địa chỉ máy giáo viên cố định (khi mạng chặn tìm máy tự động)
    #[serde(default)]
    pub teacher_hosts: Vec<String>,
}

/// Phần thông tin công khai Helper trả cho Agent (không có mật khẩu).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PublicConfig {
    pub room: String,
    pub name: String,
    pub teachers: Vec<String>,
    pub teacher_hosts: Vec<String>,
    pub has_password: bool,
}

impl Config {
    pub fn public(&self) -> PublicConfig {
        PublicConfig { room: self.room.clone(), name: self.name.clone(), teachers: self.teachers.clone(),
                       teacher_hosts: self.teacher_hosts.clone(), has_password: !self.password.is_empty() }
    }
}

pub fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("LABCONTROL_AGENT_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into())).join("LabControl")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/etc/labcontrol")
    }
}

pub fn path() -> PathBuf {
    dir().join("agent.json")
}

pub fn load() -> Result<Config> {
    let p = path();
    let s = std::fs::read_to_string(&p).with_context(|| format!("Không đọc được {}", p.display()))?;
    Ok(serde_json::from_str(&s)?)
}

pub fn save(c: &Config) -> Result<()> {
    std::fs::create_dir_all(dir()).context("Không tạo được thư mục cấu hình (cần quyền quản trị)")?;
    let p = path();
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(c)?).context("Không ghi được cấu hình (cần quyền quản trị)")?;
    restrict(&tmp);
    std::fs::rename(&tmp, &p)?;
    restrict(&p);
    Ok(())
}

/// Chỉ quản trị viên và SYSTEM/root đọc được (file có mật khẩu phòng).
pub fn restrict(p: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::env::var("LABCONTROL_AGENT_DIR").is_err() {
            let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // thư mục: quyền được kế thừa xuống file bên trong; file: không dùng (OI)(CI)
        let inh = if p.is_dir() { "(OI)(CI)" } else { "" };
        match std::process::Command::new("icacls").arg(p)
            .args(["/inheritance:r", "/grant:r", &format!("*S-1-5-18:{inh}F"), &format!("*S-1-5-32-544:{inh}F")])
            .creation_flags(0x0800_0000).output() {
            Ok(o) if o.status.success() => {}
            Ok(o) => tracing::error!("Không đặt được quyền cho {} (icacls mã {:?}): {}", p.display(), o.status.code(),
                                     String::from_utf8_lossy(&o.stdout).trim()),
            Err(e) => tracing::error!("Không chạy được icacls cho {}: {e}", p.display()),
        }
    }
}

pub fn display_name(name: &str) -> String {
    if !name.trim().is_empty() {
        return name.trim().to_string();
    }
    hostname()
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .unwrap_or_else(|_| "may-hoc-sinh".into())
}

/// Nơi cài Agent (cũng là chương trình của Helper).
pub fn install_path() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into()))
            .join("LabControl").join("labcontrol-agent.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/usr/local/bin/labcontrol-agent")
    }
}

/// Chép chương trình `src` vào nơi cài. Bản đang chạy được đổi tên trước
/// (Windows không cho ghi đè file đang chạy nhưng cho đổi tên).
pub fn install_binary(src: &std::path::Path) -> Result<PathBuf> {
    install_binary_to(src, &install_path())
}

/// Cài `src` vào `dest`: kiểm tra mã băm sau khi chép, lỗi ở bất kỳ bước nào thì trả lại đúng bản cũ.
pub fn install_binary_to(src: &std::path::Path, dest: &std::path::Path) -> Result<PathBuf> {
    let want = lc_core::auth::sha256_hex(&std::fs::read(src).context("Không đọc được bản cập nhật")?);
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d).context("Không tạo được thư mục cài đặt (cần quyền quản trị)")?;
    }
    // đổi tên bản cũ; tên dự phòng nếu .old còn bị khóa (bản cập nhật trước vẫn đang chạy)
    let mut backup: Option<PathBuf> = None;
    if dest.exists() {
        let mut old = dest.with_extension("old");
        if old.exists() && std::fs::remove_file(&old).is_err() {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            old = dest.with_extension(format!("old{t}"));
        }
        std::fs::rename(dest, &old).context("Không đổi tên được bản cũ")?;
        backup = Some(old);
    }
    let restore = |why: String| -> anyhow::Error {
        let _ = std::fs::remove_file(dest); // bản chép dở
        if let Some(b) = &backup {
            if let Err(e) = std::fs::rename(b, dest) {
                return anyhow::anyhow!("{why}. KHÔNG trả lại được bản cũ từ {}: {e}", b.display());
            }
        }
        anyhow::anyhow!("{why}. Đã trả lại bản cũ")
    };
    if let Err(e) = std::fs::copy(src, dest) {
        return Err(restore(format!("Không chép được Agent vào thư mục cài đặt (cần quyền quản trị): {e}")));
    }
    match std::fs::read(dest) {
        Ok(d) if lc_core::auth::sha256_hex(&d) == want => {}
        _ => return Err(restore("Bản vừa chép bị hỏng (mã băm không khớp)".into())),
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755));
    }
    Ok(dest.to_path_buf())
}

#[cfg(test)]
mod install_tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lc-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn installs_and_keeps_backup() {
        let d = dir("ok");
        let (src, dest) = (d.join("new.bin"), d.join("bin/agent.exe"));
        std::fs::write(&src, "ban moi").unwrap();
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, "ban cu").unwrap();
        install_binary_to(&src, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "ban moi");
        assert_eq!(std::fs::read_to_string(dest.with_extension("old")).unwrap(), "ban cu");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Chép thất bại (nguồn là thư mục) thì bản cũ phải còn nguyên ở đúng chỗ
    #[test]
    fn failed_copy_restores_old() {
        let d = dir("fail");
        let dest = d.join("agent.exe");
        std::fs::write(&dest, "ban cu").unwrap();
        let src = d.join("khong-co.bin");
        assert!(install_binary_to(&src, &dest).is_err());
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "ban cu");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Bản .old trước đó còn bị khóa (Windows: bản cập nhật trước vẫn đang chạy): sao lưu sang tên khác, không mất bản cũ
    #[test]
    fn locked_old_uses_other_backup_name() {
        let d = dir("old");
        let dest = d.join("agent.exe");
        std::fs::write(&dest, "ban cu").unwrap();
        std::fs::create_dir_all(dest.with_extension("old").join("x")).unwrap(); // remove_file thất bại như file đang khóa
        let src = d.join("new.bin");
        std::fs::write(&src, "ban moi").unwrap();
        install_binary_to(&src, &dest).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "ban moi");
        let backups: Vec<String> = std::fs::read_dir(&d).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("agent.old") && e.path().is_file())
            .map(|e| std::fs::read_to_string(e.path()).unwrap()).collect();
        assert_eq!(backups, vec!["ban cu"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
