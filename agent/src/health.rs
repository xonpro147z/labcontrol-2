//! Cấu hình, tình trạng máy và danh sách phần mềm (trang Quản lý máy của giáo viên).

use std::path::PathBuf;
use std::sync::OnceLock;

use lc_core::proto::{Health, Software};
use sysinfo::{Disks, System};

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// File đánh dấu "Agent đang chạy": còn lại lúc khởi động nghĩa là lần trước Agent không thoát êm
fn marker() -> PathBuf {
    std::env::temp_dir().join("labcontrol-agent.running")
}

static LAST_EXIT: OnceLock<(String, u64)> = OnceLock::new();

/// Gọi một lần khi Agent khởi động
pub fn start() {
    let prev = std::fs::metadata(marker()).and_then(|m| m.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let r = match prev {
        // máy khởi động sau lần cuối Agent còn chạy: máy bị tắt / khởi động lại (không thấy Agent thoát êm)
        Some(t) if System::boot_time() > t => ("power".to_string(), t),
        Some(t) => ("crash".to_string(), t),
        None => (String::new(), 0),
    };
    let _ = LAST_EXIT.set(r);
    touch();
    // cập nhật dấu mỗi phút để biết gần đúng lúc dừng
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        touch();
    });
}

fn touch() {
    let _ = std::fs::write(marker(), now().to_string());
}

/// Agent thoát êm (cập nhật, gỡ cài đặt)
pub fn clean_exit() {
    let _ = std::fs::remove_file(marker());
}

pub fn collect() -> Health {
    let mut sys = System::new();
    sys.refresh_memory();
    sys.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
    let cpu = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
    let disks = Disks::new_with_refreshed_list();
    #[cfg(windows)]
    let root = PathBuf::from(format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())));
    #[cfg(not(windows))]
    let root = PathBuf::from("/");
    let disk = disks.list().iter().find(|d| d.mount_point() == root);
    let (last_exit, last_exit_at) = LAST_EXIT.get().cloned().unwrap_or_default();
    Health {
        cpu, cores: sys.cpus().len() as u32,
        ram_total: sys.total_memory(), ram_used: sys.used_memory(),
        disk_total: disk.map(|d| d.total_space()).unwrap_or(0), disk_free: disk.map(|d| d.available_space()).unwrap_or(0),
        boot_time: System::boot_time(), last_exit, last_exit_at, at: now(),
    }
}

/// Phần mềm đã cài: (tên, phiên bản, lệnh gỡ im lặng)
#[cfg(windows)]
pub fn programs() -> Vec<(Software, String)> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let mut out: Vec<(Software, String)> = vec![];
    let roots = [(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
                 (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
                 (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall")];
    for (hive, path) in roots {
        let Ok(k) = RegKey::predef(hive).open_subkey(path) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(e) = k.open_subkey(&sub) else { continue };
            let name: String = e.get_value("DisplayName").unwrap_or_default();
            let system: u32 = e.get_value("SystemComponent").unwrap_or(0);
            let parent: String = e.get_value("ParentKeyName").unwrap_or_default();
            if name.trim().is_empty() || system == 1 || !parent.is_empty() || out.iter().any(|(s, _)| s.name == name) {
                continue;
            }
            let version: String = e.get_value("DisplayVersion").unwrap_or_default();
            let quiet: String = e.get_value("QuietUninstallString").unwrap_or_default();
            let msi: u32 = e.get_value("WindowsInstaller").unwrap_or(0);
            let plain: String = e.get_value("UninstallString").unwrap_or_default();
            let cmd = if !quiet.is_empty() {
                quiet
            } else if msi == 1 && sub.starts_with('{') {
                format!("msiexec /x {sub} /qn /norestart")
            } else if plain.to_lowercase().contains("unins0") {
                format!("{plain} /VERYSILENT /SUPPRESSMSGBOXES /NORESTART") // Inno Setup
            } else if !plain.is_empty() {
                format!("{plain} /S") // shortcut: đoán NSIS; bộ gỡ khác có thể hiện hộp thoại và hết giờ, khi đó gỡ bằng tay
            } else {
                String::new()
            };
            out.push((Software { name, version }, cmd));
        }
    }
    out.sort_by(|a, b| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()));
    out
}

/// Linux: các gói cài chủ động (apt-mark showmanual), gỡ bằng apt-get remove
#[cfg(not(windows))]
pub fn programs() -> Vec<(Software, String)> {
    let run = |a: &[&str]| std::process::Command::new(a[0]).args(&a[1..]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    let manual: std::collections::HashSet<String> = run(&["apt-mark", "showmanual"]).lines().map(|l| l.trim().to_string()).collect();
    let mut out: Vec<(Software, String)> = run(&["dpkg-query", "-W", "-f", "${Package}\t${Version}\n"]).lines().filter_map(|l| {
        let (n, v) = l.split_once('\t')?;
        manual.contains(n).then(|| (Software { name: n.into(), version: v.into() }, format!("apt-get remove -y {n}")))
    }).collect();
    out.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    out
}

/// Lệnh gỡ phần mềm tên `name` (đúng tên trong danh sách)
pub fn uninstall_cmd(name: &str) -> Option<String> {
    programs().into_iter().find(|(s, _)| s.name == name).map(|(_, c)| c).filter(|c| !c.is_empty())
}

#[cfg(test)]
mod tests {
    #[test]
    fn collect_has_memory() {
        let h = super::collect();
        assert!(h.ram_total > 0 && h.boot_time > 0);
    }
}
