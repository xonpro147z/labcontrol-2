//! LabControl Agent 3 – chạy trên máy học sinh.
//!
//! Từ bản 3, máy học sinh **tự tìm và tự nối về máy giáo viên** trong mạng LAN,
//! ghép lần đầu bằng **mật khẩu phòng**. Máy học sinh không mở cổng nào.
//!
//! Gồm hai phần:
//!  - Agent: chạy trong phiên đăng nhập của học sinh (chụp màn hình, điều khiển, màn hình khóa...).
//!  - Helper: dịch vụ quyền cao (giữ mật khẩu phòng, chặn web). Học sinh không tắt được.
//!
//! Khi giáo viên xem hoặc điều khiển, máy học sinh luôn hiện chỉ báo màu đỏ.
//! Agent không ghi phím và không lưu ảnh màn hình.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod audio;
mod config;
mod freeze;
mod health;
mod helper;
#[macro_use]
mod i18n;
mod input;
mod link;
mod policy;
mod session;
mod sys;
mod tasks;
mod ui;
mod uiman;
mod webfilter;

use std::sync::Arc;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lc_core::proto::Ctrl;

#[derive(Parser)]
#[command(name = "labcontrol-agent", version,
          about = "LabControl Agent – phần mềm tự do theo giấy phép AGPL-3.0-or-later, không kèm bảo đảm.")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Chạy Agent (mặc định; được gọi tự động khi học sinh đăng nhập)
    Run,
    /// Cài cho máy học sinh (cần quyền quản trị). Mật khẩu phòng đặt trong Console > Cài đặt.
    Install {
        /// Mật khẩu phòng (giống trên máy giáo viên)
        #[arg(long)]
        password: String,
        /// Tên phòng (để trống nếu trong mạng chỉ có một phòng máy)
        #[arg(long, default_value = "")]
        room: String,
        /// Tên hiển thị của máy (mặc định: tên máy tính)
        #[arg(long, default_value = "")]
        name: String,
        /// Địa chỉ IP máy giáo viên, khi mạng chặn tự tìm máy (có thể ghi nhiều, cách nhau dấu phẩy)
        #[arg(long, default_value = "")]
        teacher_ip: String,
    },
    /// Đổi mật khẩu phòng trên máy này (cần quyền quản trị)
    SetPassword { password: String },
    /// Quên các máy giáo viên đã ghép (lần sau phải ghép lại bằng mật khẩu phòng)
    Forget,
    /// Gỡ Agent và Helper (giữ lại cấu hình)
    Uninstall,
    /// Xem cấu hình
    Status,
    /// Chạy Helper ở tiền cảnh (systemd gọi lệnh này trên Linux)
    Helper,
    #[command(hide = true)]
    HelperService,
    /// systemd gọi trước khi chạy Helper: trả tài khoản học sinh về bản mẫu (đóng băng)
    #[command(hide = true)]
    FreezeBoot,
    #[command(hide = true)]
    Ui {
        mode: String,
        #[arg(long, default_value = "")]
        text: String,
        #[arg(long)]
        fullscreen: bool,
    },
}

fn attach_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

fn main() {
    let cli = Cli::parse();
    if !matches!(cli.cmd, None | Some(Cmd::Run) | Some(Cmd::Ui { .. }) | Some(Cmd::HelperService) | Some(Cmd::FreezeBoot)) {
        attach_console();
    }
    if let Err(e) = real_main(cli) {
        eprintln!("Lỗi: {e:#}");
        tracing::error!("{e:#}");
        std::process::exit(1);
    }
}

fn real_main(cli: Cli) -> Result<()> {
    i18n::init();
    match cli.cmd.unwrap_or(Cmd::Run) {
        Cmd::Ui { mode, text, fullscreen } => {
            lc_core::capture::init_dpi();
            ui::run(&mode, &text, fullscreen)
        }
        Cmd::Run => run(),
        Cmd::Helper => {
            init_log("labcontrol-helper.log");
            tokio::runtime::Runtime::new()?.block_on(helper::serve())
        }
        Cmd::FreezeBoot => {
            init_log("labcontrol-helper.log");
            freeze::boot();
            Ok(())
        }
        Cmd::HelperService => {
            init_log("labcontrol-helper.log");
            #[cfg(windows)]
            {
                helper::service::run()
            }
            #[cfg(not(windows))]
            {
                tokio::runtime::Runtime::new()?.block_on(helper::serve())
            }
        }
        Cmd::Install { password, room, name, teacher_ip } => install(&password, &room, &name, &teacher_ip),
        Cmd::SetPassword { password } => {
            let mut c = config::load().unwrap_or_default();
            c.password = lc_core::pair::normalize(&password);
            config::save(&c)?;
            println!("Đã đổi mật khẩu phòng. Các máy giáo viên đã ghép vẫn dùng được.");
            Ok(())
        }
        Cmd::Forget => {
            let mut c = config::load()?;
            c.teachers.clear();
            config::save(&c)?;
            println!("Đã quên mọi máy giáo viên. Máy giáo viên sẽ ghép lại bằng mật khẩu phòng.");
            Ok(())
        }
        Cmd::Uninstall => uninstall(),
        Cmd::Status => {
            let c = config::load()?;
            println!("Tên máy:          {}", config::display_name(&c.name));
            println!("Phòng:            {}", if c.room.is_empty() { "(không đặt)" } else { &c.room });
            println!("Mật khẩu phòng:   {}", if c.password.is_empty() { "chưa đặt" } else { "đã đặt" });
            println!("Giáo viên đã ghép: {}", c.teachers.len());
            if !c.teacher_hosts.is_empty() {
                println!("IP máy giáo viên: {}", c.teacher_hosts.join(", "));
            }
            println!("Phiên bản:        {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
    }
}

fn init_log(file: &str) {
    let filter = tracing_subscriber::EnvFilter::try_from_env("LABCONTROL_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let path = std::env::temp_dir().join(file);
    match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        Ok(f) => tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(std::sync::Mutex::new(f)).init(),
        Err(_) => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
}

fn run() -> Result<()> {
    init_log("labcontrol-agent.log");
    lc_core::capture::init_dpi();
    health::start();
    let id = std::env::var("LABCONTROL_ID").unwrap_or_else(|_| config::hostname().to_lowercase());
    let (outbox, _) = tokio::sync::broadcast::channel::<Ctrl>(64);
    let ob = outbox.clone();
    let ui = uiman::UiMan::new(Arc::new(move |id, answers, done| {
        let _ = ob.send(Ctrl::QuizAnswer { id, answers, user: sys::username(), done });
    }));
    ui.start_watchdog();
    let guard = policy::Guard::default();
    let ob = outbox.clone();
    guard.start(move |name| {
        let _ = ob.send(Ctrl::Notice { text: l!("Đã chặn {name}", "Blocked {name}") });
    });
    let ob = outbox.clone();
    guard.start_audio(move |e| {
        let _ = ob.send(Ctrl::Notice { text: l!("Không tắt được tiếng: {e}", "Cannot mute: {e}") });
    });
    // chính sách hết hạn thì tắt dải "đang thi"
    {
        let (g, u) = (guard.clone(), ui.clone());
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            if u.exam() && !g.current().exam {
                u.set_exam(false);
            }
        });
    }
    let shared = Arc::new(session::Shared { id, input: input::Input::start(), ui, guard, outbox });
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(link::run(shared))
}

// ------------------------------------------------------------------ cài đặt
fn install(password: &str, room: &str, name: &str, teacher_ip: &str) -> Result<()> {
    let password = lc_core::pair::normalize(password);
    if password.chars().count() < 4 {
        anyhow::bail!("Mật khẩu phòng phải có ít nhất 4 ký tự");
    }
    let mut c = config::load().unwrap_or_default();
    c.password = password;
    c.room = room.trim().into();
    if !name.is_empty() {
        c.name = name.into();
    }
    let ips: Vec<String> = teacher_ip.split([',', ';', ' ']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    if !ips.is_empty() {
        c.teacher_hosts = ips;
    }
    config::save(&c)?;
    let exe = copy_self()?;
    install_helper(&exe)?;
    autostart(&exe)?;
    println!("Đã cài LabControl ({}).", exe.display());
    println!("Máy sẽ tự nối về máy giáo viên có cùng mật khẩu phòng sau khi học sinh đăng nhập.");
    println!("Hãy đăng xuất rồi đăng nhập lại (hoặc khởi động lại máy).");
    Ok(())
}

#[cfg(windows)]
fn install_helper(exe: &std::path::Path) -> Result<()> {
    // bản 2 mở cổng trên máy học sinh; bản 3 không cần nữa
    let _ = std::process::Command::new("netsh")
        .args(["advfirewall", "firewall", "delete", "rule", "name=LabControl Agent"]).output();
    helper::service::install(exe)
}

/// Helper chạy trước màn hình đăng nhập để đóng băng kịp trả tài khoản về bản mẫu
#[cfg(not(windows))]
const UNIT_HEAD: &str = "[Unit]\nDescription=LabControl Helper\nAfter=network.target\nBefore=display-manager.service\n\n[Service]\n";
#[cfg(not(windows))]
const UNIT_PATH: &str = "/etc/systemd/system/labcontrol-helper.service";

/// Máy cài từ bản cũ: thêm bước đóng băng vào dịch vụ (có hiệu lực từ lần khởi động sau)
#[cfg(not(windows))]
pub fn upgrade_unit() {
    let Ok(cur) = std::fs::read_to_string(UNIT_PATH) else { return };
    if cur.contains("freeze-boot") {
        return;
    }
    let Some(exe) = cur.lines().find_map(|l| l.strip_prefix("ExecStart=")).and_then(|l| l.strip_suffix(" helper")) else { return };
    let unit = format!("{UNIT_HEAD}ExecStartPre=-{exe} freeze-boot\nExecStart={exe} helper\nRestart=always\nRestartSec=3\n\n[Install]\nWantedBy=multi-user.target\n");
    if std::fs::write(UNIT_PATH, unit).is_ok() {
        let _ = std::process::Command::new("systemctl").arg("daemon-reload").status();
    }
}

#[cfg(not(windows))]
fn install_helper(exe: &std::path::Path) -> Result<()> {
    let unit = format!(
        "{UNIT_HEAD}ExecStartPre=-{0} freeze-boot\nExecStart={0} helper\nRestart=always\nRestartSec=3\n\n[Install]\nWantedBy=multi-user.target\n",
        exe.display()
    );
    std::fs::write(UNIT_PATH, unit).context("Cần chạy bằng sudo")?;
    let _ = std::process::Command::new("systemctl").arg("daemon-reload").status();
    let _ = std::process::Command::new("systemctl").args(["enable", "--now", "labcontrol-helper"]).status();
    let _ = std::process::Command::new("systemctl").args(["restart", "labcontrol-helper"]).status();
    Ok(())
}

/// Khởi động lại Agent bằng bản vừa cài (sau khi cập nhật).
pub fn restart(ui: &uiman::UiMan) {
    ui.shutdown();
    health::clean_exit();
    let exe = config::install_path();
    let exe = if exe.exists() { exe } else { std::env::current_exe().unwrap_or(exe) };
    let mut c = std::process::Command::new(&exe);
    c.arg("run");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    if let Err(e) = c.spawn() {
        tracing::error!("Không chạy được bản mới {}: {e}", exe.display());
    }
    std::process::exit(0);
}

fn copy_self() -> Result<std::path::PathBuf> {
    let me = std::env::current_exe()?;
    let dest = config::install_path();
    if me == dest {
        return Ok(dest);
    }
    config::install_binary(&me)
}

#[cfg(windows)]
fn autostart(exe: &std::path::Path) -> Result<()> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
    let k = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", KEY_SET_VALUE)
        .context("Cần chạy bằng quyền quản trị (Run as administrator)")?;
    k.set_value("LabControlAgent", &format!("\"{}\" run", exe.display()))?;
    Ok(())
}

#[cfg(not(windows))]
fn autostart(exe: &std::path::Path) -> Result<()> {
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName=LabControl Agent\nExec={} run\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    std::fs::create_dir_all("/etc/xdg/autostart")?;
    std::fs::write("/etc/xdg/autostart/labcontrol-agent.desktop", desktop).context("Cần chạy bằng sudo")?;
    Ok(())
}

fn uninstall() -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
        if let Ok(k) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", KEY_SET_VALUE) {
            let _ = k.delete_value("LabControlAgent");
        }
        let _ = helper::service::uninstall();
    }
    #[cfg(not(windows))]
    {
        let _ = std::fs::remove_file("/etc/xdg/autostart/labcontrol-agent.desktop");
        let _ = std::process::Command::new("systemctl").args(["disable", "--now", "labcontrol-helper"]).status();
        let _ = std::fs::remove_file("/etc/systemd/system/labcontrol-helper.service");
    }
    let _ = helper::apply_hosts(&[]);
    println!("Đã gỡ LabControl. Agent dừng ở lần đăng nhập sau. Có thể xóa {} nếu muốn.", config::install_path().display());
    Ok(())
}
