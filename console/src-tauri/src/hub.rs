//! Trung tâm của Console (máy giáo viên).
//!
//! Từ bản 3, máy giáo viên là "trạm": lắng nghe TCP 47900 và trả lời tín hiệu tìm máy UDP 47901.
//! Máy học sinh tự tìm và tự nối về, ghép lần đầu bằng **mật khẩu phòng**. Chỉ máy giáo viên cần mở tường lửa.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use lc_core::handshake::{self, Outcome, TeacherSide};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use lc_core::proto::{self, AgentInfo, Ctrl, Discover, Policy, Quiz, Status, K_CTRL, K_FILE, K_STREAM, K_THUMB, K_TILES};
use lc_core::{auth, capture, img, tls, DISCOVER_PORT, PROTO_VERSION, TEACHER_PORT};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

static LANG_EN: AtomicBool = AtomicBool::new(false);

/// Giao diện đang dùng tiếng Anh
pub fn en() -> bool {
    LANG_EN.load(Ordering::Relaxed)
}

/// Chọn câu theo ngôn ngữ giao diện: l!("tiếng Việt {x}", "English {x}", ...)
macro_rules! l {
    ($vi:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if crate::hub::en() { format!($en $(, $a)*) } else { format!($vi $(, $a)*) }
    };
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub teacher_name: String,
    /// Tên phòng: chỉ nhận máy cùng phòng (để trống = mọi máy)
    pub room: String,
    /// Mật khẩu phòng để ghép máy học sinh mới
    pub room_password: String,
    /// Cho phép ghép máy mới bằng mật khẩu phòng
    pub accept_new: bool,
    /// Chu kỳ cập nhật ảnh thu nhỏ (giây)
    pub thumb_seconds: f32,
    pub thumb_width: u32,
    pub show_fps: u32,
    pub show_quality: u8,
    /// Danh sách web hay chặn (giáo viên chọn nhanh)
    pub web_list: Vec<String>,
    /// Danh sách ứng dụng hay chặn
    pub app_list: Vec<String>,
    /// Ứng dụng hay mở trên máy học sinh (tên hoặc đường dẫn)
    pub run_list: Vec<String>,
    /// Trang web cho phép khi bật "chỉ cho phép" (danh sách trắng)
    pub allow_list: Vec<String>,
    pub dark: bool,
    /// Hiệu ứng kính trong suốt (tắt nếu máy giáo viên yếu)
    pub glass: bool,
    /// Ngôn ngữ giao diện: "vi" | "en"
    pub lang: String,
    /// Chủ đề: "light" | "dark" | "system" (trống = theo `dark`)
    pub theme_mode: String,
    /// Màu nhấn (#rrggbb)
    pub accent: String,
    /// Hình nền chuyển màu
    pub wallpaper: String,
    /// Độ mờ của lớp kính 0..100 (0 = tắt)
    pub glass_level: u8,
    /// Cỡ chữ (%)
    pub font_scale: u16,
    /// Bo góc: "compact" | "normal" | "round"
    pub radius: String,
    /// Số cột của sơ đồ phòng
    pub seat_cols: u32,
    /// Báo cho học sinh biết khi giáo viên đang xem / điều khiển màn hình
    pub view_notice: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            teacher_name: "Giáo viên".into(), room: String::new(), room_password: String::new(), accept_new: true,
            thumb_seconds: 2.0, thumb_width: 400, show_fps: 12, show_quality: 70,
            web_list: ["youtube.com", "facebook.com", "tiktok.com", "messenger.com", "zalo.me", "chatgpt.com"]
                .iter().map(|s| s.to_string()).collect(),
            app_list: ["zalo.exe", "telegram.exe", "discord.exe", "chrome.exe", "msedge.exe", "firefox.exe"]
                .iter().map(|s| s.to_string()).collect(),
            run_list: vec![],
            allow_list: ["scratch.mit.edu", "code.org", "studio.code.org"].iter().map(|s| s.to_string()).collect(),
            dark: false, glass: true, lang: "vi".into(), theme_mode: String::new(), accent: "#0a9d94".into(),
            wallpaper: "aurora".into(), glass_level: 60, font_scale: 100, radius: "normal".into(), seat_cols: 6, view_notice: true,
        }
    }
}

/// Máy đã từng nối về (lưu lại để hiện cả máy đang tắt, và vị trí trong sơ đồ phòng)
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Machine {
    pub name: String,
    pub ip: String,
    /// Vị trí trong sơ đồ phòng (cột, hàng); None = chưa xếp
    pub seat: Option<(u32, u32)>,
    pub last_seen: u64,
    /// Tên học sinh giáo viên gõ (nếu muốn khác tên đăng nhập)
    pub label: String,
    /// Địa chỉ MAC (Agent 3.5.0 trở lên báo về) để mở máy bằng Wake-on-LAN
    pub macs: Vec<String>,
    /// Cấu hình / tình trạng lần cuối máy báo về
    pub health: Option<lc_core::proto::Health>,
    /// Lần mất kết nối gần nhất (ms) và lý do: "timeout" (không trả lời) | "closed" (máy đóng kết nối) | lỗi khác
    pub last_off: u64,
    pub off_reason: String,
}

type Tx = mpsc::Sender<(u8, Arc<Vec<u8>>)>;

pub struct Student {
    pub id: String,
    pub addr: RwLock<String>,
    pub info: RwLock<AgentInfo>,
    pub online: AtomicBool,
    pub status: RwLock<Option<Status>>,
    pub tx: Mutex<Option<(u64, Tx)>>,
    pub streaming: AtomicBool,
}

#[derive(Serialize, Clone)]
pub struct StudentDto {
    pub id: String,
    pub addr: String,
    pub info: AgentInfo,
    pub state: String,
    pub status: Option<Status>,
    pub seat: Option<(u32, u32)>,
    pub label: String,
    /// Đã biết địa chỉ MAC (mở máy từ xa được)
    pub wol: bool,
    pub health: Option<lc_core::proto::Health>,
    pub last_off: u64,
    pub off_reason: String,
}

impl Student {
    fn tx(&self) -> Option<Tx> {
        self.tx.lock().unwrap().as_ref().map(|(_, t)| t.clone())
    }
}

#[derive(Serialize, Clone)]
pub struct Pending {
    pub id: String,
    pub name: String,
    pub user: String,
    pub ip: String,
    pub reason: String,
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub text: String,
    pub created: u64,
    /// số file đã thu theo máy
    #[serde(default)]
    pub collected: HashMap<String, u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct QuizResult {
    /// đáp án theo thứ tự câu gốc
    pub answers: Vec<i32>,
    /// thứ tự câu máy này thấy: câu thứ k trên máy = câu gốc order[k] (trống = không trộn)
    #[serde(default)]
    pub order: Vec<usize>,
    /// đáp án thứ j của câu thứ k trên máy = đáp án gốc opts[k][j]
    #[serde(default)]
    pub opts: Vec<Vec<usize>>,
    pub done: bool,
    pub correct: u32,
    pub user: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct QuizRun {
    pub quiz: Quiz,
    pub started: u64,
    pub running: bool,
    pub results: HashMap<String, QuizResult>,
}

/// Bản LabControl mới trên GitHub
#[derive(Serialize, Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub notes: String,
    pub newer: bool,
}

pub const REPO: &str = "xonpro147z/labcontrol-2";
/// Email tác giả (nhận góp ý, hỗ trợ)
pub const AUTHOR_EMAIL: &str = "hngo0131@gmail.com";

struct Show {
    stop: Arc<AtomicBool>,
    targets: Arc<RwLock<Vec<String>>>,
    fullscreen: bool,
    /// Chiếu màn hình máy học sinh này (None = màn hình giáo viên); khung hình nhận được đẩy vào `frames`
    source: Option<(String, std::sync::mpsc::SyncSender<Vec<u8>>)>,
}

struct Incoming {
    file: tokio::fs::File,
    path: PathBuf,
    left: u64,
}

pub struct Hub {
    app: AppHandle,
    dir: PathBuf,
    out_dir: PathBuf,
    key: auth::SigningKeyAlias,
    fp: String,
    acceptor: tokio_rustls::TlsAcceptor,
    settings: RwLock<Settings>,
    students: Mutex<HashMap<String, Arc<Student>>>,
    machines: Mutex<HashMap<String, Machine>>,
    pending: Mutex<HashMap<String, Pending>>,
    show: Mutex<Option<Show>>,
    policy: RwLock<Policy>,
    /// giới hạn riêng của từng máy (thay cho giới hạn chung của lớp)
    overrides: RwLock<HashMap<String, Policy>>,
    tasks: Mutex<Vec<Task>>,
    quiz: Mutex<Option<QuizRun>>,
    file_seq: AtomicU64,
    /// mã file đang gửi -> (đợt gửi, tên file)
    file_meta: Mutex<HashMap<u64, (u64, String)>>,
    /// file cài phần mềm đang gửi: mã file -> (mã lượt chạy lệnh, dòng lệnh cài có {file})
    installs: Mutex<HashMap<u64, (u64, String)>>,
    /// Giao diện đang ở trang Lớp học (cần ảnh thu nhỏ); trang khác thì không xin ảnh
    thumbs_on: AtomicBool,
    /// Số máy nhận file / bản cập nhật cùng lúc (gửi cho cả lớp cùng lúc làm nghẽn mạng, máy bị coi là mất kết nối)
    xfer_slots: Arc<tokio::sync::Semaphore>,
    /// thời điểm ký lệnh gần nhất (lệnh sau luôn có ts lớn hơn, Helper từ chối lệnh cũ)
    sign_ts: AtomicU64,
    conn_seq: AtomicU64,
    listen_error: RwLock<String>,
    res_dir: Option<PathBuf>,
    latest: RwLock<Option<UpdateInfo>>,
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(p: &Path) -> T {
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn write_json<T: Serialize>(p: &Path, v: &T) -> Result<()> {
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(v)?)?;
    std::fs::rename(&tmp, p)?;
    Ok(())
}

fn safe_part(s: &str) -> String {
    let c: String = s.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    let c = c.trim_matches(|c: char| c == '.' || c == ' ').to_string();
    if c.is_empty() { "_".into() } else { c.chars().take(100).collect() }
}

/// Đường dẫn tương đối an toàn (không thoát ra ngoài thư mục)
fn safe_rel(rel: &str) -> PathBuf {
    let mut p = PathBuf::new();
    for c in Path::new(&rel.replace('\\', "/")).components() {
        if let Component::Normal(s) = c {
            p.push(safe_part(&s.to_string_lossy()));
        }
    }
    if p.as_os_str().is_empty() {
        p.push("file");
    }
    p
}

impl Hub {
    pub fn new(app: AppHandle, dir: PathBuf, out_dir: PathBuf, res_dir: Option<PathBuf>) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&dir)?;
        let kp = dir.join("teacher.key");
        let key = match std::fs::read_to_string(&kp) {
            Ok(s) => auth::signing_key_from_b64(s.trim())?,
            Err(_) => {
                let k = auth::new_signing_key();
                std::fs::write(&kp, auth::signing_key_to_b64(&k)).context("Không lưu được khóa giáo viên")?;
                k
            }
        };
        let (srv, fp) = tls::server_config(&dir)?;
        let mut settings: Settings = read_json(&dir.join("settings.json"));
        if settings.room_password.is_empty() {
            // mật khẩu phòng mặc định: 6 chữ số ngẫu nhiên, giáo viên đổi được trong Cài đặt
            let n = u32::from_le_bytes(auth::random_nonce().as_bytes()[..4].try_into().unwrap()) % 900_000 + 100_000;
            settings.room_password = n.to_string();
            let _ = write_json(&dir.join("settings.json"), &settings);
        }
        LANG_EN.store(settings.lang == "en", Ordering::Relaxed);
        let machines: HashMap<String, Machine> = read_json(&dir.join("machines.json"));
        let tasks: Vec<Task> = read_json(&dir.join("tasks.json"));
        let students = machines.iter().map(|(id, m)| {
            (id.clone(), Arc::new(Student {
                id: id.clone(), addr: RwLock::new(m.ip.clone()),
                info: RwLock::new(AgentInfo { id: id.clone(), name: m.name.clone(), ..Default::default() }),
                online: AtomicBool::new(false), status: RwLock::new(None), tx: Mutex::new(None),
                streaming: AtomicBool::new(false),
            }))
        }).collect();
        Ok(Arc::new(Hub {
            app, dir, out_dir, key, fp, acceptor: tokio_rustls::TlsAcceptor::from(srv),
            settings: RwLock::new(settings), students: Mutex::new(students), machines: Mutex::new(machines),
            pending: Mutex::new(HashMap::new()), show: Mutex::new(None), policy: RwLock::new(Policy::default()), overrides: RwLock::new(HashMap::new()),
            tasks: Mutex::new(tasks), quiz: Mutex::new(None), file_seq: AtomicU64::new(1), file_meta: Mutex::new(HashMap::new()), installs: Mutex::new(HashMap::new()), thumbs_on: AtomicBool::new(true), xfer_slots: Arc::new(tokio::sync::Semaphore::new(4)), sign_ts: AtomicU64::new(0), conn_seq: AtomicU64::new(1),
            listen_error: RwLock::new(String::new()), res_dir, latest: RwLock::new(None),
        }))
    }

    pub fn teacher_code(&self) -> String {
        auth::teacher_code(&self.key)
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn set_settings(&self, s: Settings) -> Result<()> {
        if s.room_password.trim().chars().count() < 4 {
            bail!("{}", l!("Mật khẩu phòng phải có ít nhất 4 ký tự", "The room password must have at least 4 characters"));
        }
        write_json(&self.dir.join("settings.json"), &s)?;
        let lang_changed = self.settings.read().unwrap().lang != s.lang;
        LANG_EN.store(s.lang == "en", Ordering::Relaxed);
        let lang = s.lang.clone();
        *self.settings.write().unwrap() = s;
        if lang_changed {
            self.send_ctrl(&self.online_ids(), &Ctrl::SetLang { lang });
        }
        Ok(())
    }

    pub fn listen_error(&self) -> String {
        self.listen_error.read().unwrap().clone()
    }

    pub fn out_dir(&self) -> PathBuf {
        self.out_dir.clone()
    }

    fn dto(&self, s: &Student) -> StudentDto {
        let m = self.machines.lock().unwrap().get(&s.id).cloned().unwrap_or_default();
        StudentDto {
            id: s.id.clone(), addr: s.addr.read().unwrap().clone(), info: s.info.read().unwrap().clone(),
            state: if s.online.load(Ordering::Relaxed) { "online".into() } else { "offline".into() },
            status: s.status.read().unwrap().clone(), seat: m.seat, label: m.label, wol: !m.macs.is_empty(),
            health: m.health, last_off: m.last_off, off_reason: m.off_reason,
        }
    }

    pub fn students(&self) -> Vec<StudentDto> {
        let list: Vec<Arc<Student>> = self.students.lock().unwrap().values().cloned().collect();
        let mut v: Vec<StudentDto> = list.iter().map(|s| self.dto(s)).collect();
        v.sort_by(|a, b| natural(&a.info.name).cmp(&natural(&b.info.name)));
        v
    }

    pub fn pending(&self) -> Vec<Pending> {
        let mut v: Vec<Pending> = self.pending.lock().unwrap().values().cloned().collect();
        v.sort_by_key(|p| std::cmp::Reverse(p.at));
        v
    }

    pub fn showing(&self) -> bool {
        self.show.lock().unwrap().is_some()
    }

    pub fn policy(&self) -> Policy {
        self.policy.read().unwrap().clone()
    }

    pub fn overrides(&self) -> HashMap<String, Policy> {
        self.overrides.read().unwrap().clone()
    }

    /// Giới hạn đang áp dụng cho một máy: riêng (nếu có) hoặc chung của lớp
    fn effective_policy(&self, id: &str) -> Policy {
        self.overrides.read().unwrap().get(id).cloned().unwrap_or_else(|| self.policy())
    }

    pub fn tasks(&self) -> Vec<Task> {
        self.tasks.lock().unwrap().clone()
    }

    pub fn quiz(&self) -> Option<QuizRun> {
        self.quiz.lock().unwrap().clone()
    }

    fn emit_student(&self, s: &Student) {
        let _ = self.app.emit("student", self.dto(s));
    }

    fn notice(&self, text: impl Into<String>) {
        let _ = self.app.emit("notice", text.into());
    }

    fn save_machines(&self) {
        let m = self.machines.lock().unwrap().clone();
        let _ = write_json(&self.dir.join("machines.json"), &m);
    }

    pub fn start(self: Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.answer_seek().await });
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.listen().await });
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.poll().await });
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.refresh_policy().await });
        // kiểm tra bản mới trên GitHub lúc mở và mỗi 12 giờ (máy không có Internet thì bỏ qua)
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            loop {
                let _ = me.check_update().await;
                tokio::time::sleep(Duration::from_secs(12 * 3600)).await;
            }
        });
    }

    // -------------------------------------------------------------- bản mới của LabControl
    pub fn latest(&self) -> Option<UpdateInfo> {
        self.latest.read().unwrap().clone()
    }

    pub async fn check_update(&self) -> Result<UpdateInfo> {
        // Cách 1: GitHub API (có ghi chú phát hành). Cách 2 khi API bị giới hạn: trang /releases/latest
        // tự chuyển tới /releases/tag/vX.Y.Z.
        let (tag, url, notes) = tokio::task::spawn_blocking(|| -> Result<(String, String, String)> {
            let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).build();
            let api = agent.get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
                .set("User-Agent", "LabControl").set("Accept", "application/vnd.github+json").call();
            if let Ok(r) = api {
                let v: serde_json::Value = r.into_json()?;
                if let Some(tag) = v["tag_name"].as_str() {
                    return Ok((tag.to_string(), v["html_url"].as_str().unwrap_or("").to_string(),
                               v["body"].as_str().unwrap_or("").chars().take(2000).collect()));
                }
            }
            let r = agent.get(&format!("https://github.com/{REPO}/releases/latest")).set("User-Agent", "LabControl").call()
                .map_err(|e| anyhow!("{}", l!("Không kết nối được GitHub (máy chưa có Internet?): {e}", "Cannot reach GitHub (no Internet?): {e}")))?;
            let url = r.get_url().to_string();
            let tag = url.rsplit_once("/tag/").map(|(_, t)| t.to_string()).ok_or_else(|| anyhow!("{}", l!("Chưa có bản phát hành nào", "No release yet")))?;
            Ok((tag, url, String::new()))
        }).await??;
        let info = UpdateInfo {
            version: tag.trim_start_matches('v').to_string(),
            url,
            notes,
            newer: auth::version_newer(&tag, env!("CARGO_PKG_VERSION")),
        };
        *self.latest.write().unwrap() = Some(info.clone());
        let _ = self.app.emit("update", &info);
        Ok(info)
    }

    // -------------------------------------------------------------- đẩy bản cập nhật xuống máy học sinh
    /// Agent đi kèm bộ cài máy giáo viên (cùng phiên bản với Console)
    pub fn bundled_agent(&self, platform: &str) -> Option<PathBuf> {
        let name = if platform == "windows" { "windows/labcontrol-agent.exe" } else { "linux/labcontrol-agent" };
        let p = self.res_dir.as_ref()?.join("resources").join("agent").join(name);
        p.is_file().then_some(p)
    }

    pub fn bundled_platforms(&self) -> Vec<String> {
        ["windows", "linux"].iter().filter(|p| self.bundled_agent(p).is_some()).map(|p| p.to_string()).collect()
    }

    fn platform_of(info: &AgentInfo) -> String {
        if !info.platform.is_empty() {
            info.platform.clone()
        } else if info.os.to_lowercase().contains("windows") {
            "windows".into()
        } else {
            "linux".into()
        }
    }

    /// Gửi Agent mới tới các máy. `custom`: file Agent giáo viên tự chọn (thay cho bản đi kèm).
    /// Trả về số máy được gửi.
    pub fn push_update(self: &Arc<Self>, ids: &[String], custom: Option<String>) -> Result<usize> {
        let version = env!("CARGO_PKG_VERSION").to_string();
        let custom = custom.map(PathBuf::from);
        let custom_platform = custom.as_ref().map(|p| {
            if p.extension().map(|e| e.eq_ignore_ascii_case("exe")).unwrap_or(false) { "windows" } else { "linux" }.to_string()
        });
        let targets: Vec<Arc<Student>> = {
            let map = self.students.lock().unwrap();
            ids.iter().filter_map(|i| map.get(i).cloned()).filter(|s| s.online.load(Ordering::Relaxed)).collect()
        };
        let mut packs: HashMap<String, Option<(Arc<Vec<u8>>, String, String)>> = HashMap::new();
        let mut n = 0;
        let mut missing = vec![];
        let mut too_old = vec![];
        for st in targets {
            let info = st.info.read().unwrap().clone();
            if info.platform.is_empty() {
                // Agent trước 3.0.2 chưa biết nhận bản cập nhật từ xa
                too_old.push(info.name.clone());
                continue;
            }
            let plat = Self::platform_of(&info);
            if custom.is_none() && info.version == version {
                continue; // đã là bản mới
            }
            if let Some(cp) = &custom_platform {
                if *cp != plat {
                    continue;
                }
            }
            let pack = packs.entry(plat.clone()).or_insert_with(|| {
                let path = custom.clone().or_else(|| self.bundled_agent(&plat))?;
                let data = std::fs::read(path).ok()?;
                let sha = auth::sha256_hex(&data);
                let ver = if custom.is_some() { format!("{version}-tuy-chon-{}", &sha[..8]) } else { version.clone() };
                Some((Arc::new(data), sha, ver))
            }).clone();
            let Some((data, sha, ver)) = pack else {
                missing.push(info.name.clone());
                continue;
            };
            let ts = now_ms();
            let sig = auth::sign_policy(&self.key, &auth::update_message(&plat, &ver, &sha), ts);
            let id = self.file_seq.fetch_add(1, Ordering::Relaxed);
            let begin = Ctrl::UpdateBegin { id, version: ver, platform: plat, size: data.len() as u64, sha256: sha, ts, sig };
            let Some(tx) = st.tx() else { continue };
            n += 1;
            let me = self.clone();
            let name = info.name.clone();
            let slots = self.xfer_slots.clone();
            tauri::async_runtime::spawn(async move {
                let r: Result<()> = async {
                    let _slot = slots.acquire_owned().await?;
                    tx.send((K_CTRL, Arc::new(proto::ctrl_bytes(&begin)))).await?;
                    for chunk in data.chunks(64 * 1024) {
                        let mut c = Vec::with_capacity(chunk.len() + 8);
                        c.extend_from_slice(&id.to_be_bytes());
                        c.extend_from_slice(chunk);
                        send_bulk(&tx, c).await?;
                    }
                    tx.send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::UpdateEnd { id })))).await?;
                    Ok(())
                }.await;
                if let Err(e) = r {
                    me.notice(l!("{name}: không gửi được bản cập nhật ({e:#})", "{name}: could not send the update ({e:#})"));
                }
            });
        }
        if !too_old.is_empty() {
            let msg = l!("{} máy dùng bản cũ hơn 3.0.2 ({}) chưa nhận được cập nhật từ xa: hãy cài lại bằng tay một lần.",
                         "{} computers run a version older than 3.0.2 ({}) and cannot update remotely: reinstall them by hand once.",
                         too_old.len(), too_old.join(", "));
            if n == 0 && missing.is_empty() {
                bail!("{msg}");
            }
            self.notice(msg);
        }
        if !missing.is_empty() && n == 0 {
            bail!("{}", l!("Không có file Agent cho máy: {}. Hãy chọn file Agent bằng “Dùng file khác…”.", "No Agent file for: {}. Choose one with “Use another Agent file…”.", missing.join(", ")));
        }
        if !missing.is_empty() {
            self.notice(l!("Thiếu file Agent cho: {}", "Missing Agent file for: {}", missing.join(", ")));
        }
        Ok(n)
    }

    // -------------------------------------------------------------- trả lời máy học sinh đang tìm
    async fn answer_seek(self: Arc<Self>) {
        let sock = match tokio::net::UdpSocket::bind(("0.0.0.0", DISCOVER_PORT)).await {
            Ok(s) => s,
            Err(e) => {
                let msg = l!("Không mở được cổng UDP {DISCOVER_PORT} ({e}). Có thể đang mở hai Console?",
                             "Cannot open UDP port {DISCOVER_PORT} ({e}). Is LabControl already running?");
                *self.listen_error.write().unwrap() = msg.clone();
                self.notice(msg);
                return;
            }
        };
        let mut buf = [0u8; 2048];
        loop {
            let Ok((n, from)) = sock.recv_from(&mut buf).await else { continue };
            let Ok(d) = serde_json::from_slice::<Discover>(&buf[..n]) else { continue };
            if d.kind != "seek" || d.lc != PROTO_VERSION {
                continue;
            }
            let s = self.settings();
            let (mine, theirs) = (lc_core::norm_room(&s.room), lc_core::norm_room(&d.room));
            if !mine.is_empty() && !theirs.is_empty() && mine != theirs {
                continue; // máy của phòng khác
            }
            let r = Discover { lc: PROTO_VERSION, kind: "here".into(), room: s.room.trim().into(), port: TEACHER_PORT,
                               teacher: self.teacher_code(), name: s.teacher_name.clone() };
            let _ = sock.send_to(&serde_json::to_vec(&r).unwrap_or_default(), from).await;
        }
    }

    // -------------------------------------------------------------- nhận kết nối
    async fn listen(self: Arc<Self>) {
        let l = match tokio::net::TcpListener::bind(("0.0.0.0", TEACHER_PORT)).await {
            Ok(l) => l,
            Err(e) => {
                let msg = l!("Không mở được cổng {TEACHER_PORT} ({e}). Có thể đang mở hai Console?",
                             "Cannot open port {TEACHER_PORT} ({e}). Is LabControl already running?");
                *self.listen_error.write().unwrap() = msg.clone();
                self.notice(msg);
                return;
            }
        };
        loop {
            let Ok((tcp, addr)) = l.accept().await else { continue };
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = me.session(tcp, addr).await {
                    eprintln!("phiên {addr}: {e:#}");
                }
            });
        }
    }

    async fn session(self: &Arc<Self>, tcp: tokio::net::TcpStream, addr: SocketAddr) -> Result<()> {
        tcp.set_nodelay(true)?;
        let tls = tokio::time::timeout(Duration::from_secs(10), self.acceptor.accept(tcp)).await??;
        let (mut rd, mut wr) = tokio::io::split(tls);
        let s = self.settings();
        let side = TeacherSide {
            key: &self.key, name: &s.teacher_name, room: s.room.trim(), fp: &self.fp,
            password: if s.accept_new { Some(s.room_password.as_str()) } else { None },
        };
        let (info, outcome) = match handshake::teacher(&mut rd, &mut wr, &side).await {
            Ok(x) => x,
            Err(e) => {
                // máy của phòng khác (bản Agent cũ vẫn thử nối) thì không đưa vào danh sách "Chưa ghép"
                let other_room = e.info.as_ref().map(|i| {
                    let (a, b) = (lc_core::norm_room(&i.room), lc_core::norm_room(&s.room));
                    !a.is_empty() && a != b
                }).unwrap_or(false);
                if let Some(i) = e.info.filter(|_| !other_room) {
                    let reason = if e.reason.contains("chưa ghép") && !s.accept_new {
                        l!("máy chưa ghép (đang tắt nhận máy mới)", "not paired (new computers are not accepted)")
                    } else if en() && e.reason.contains("sai mật khẩu") {
                        "wrong room password".to_string()
                    } else if en() && e.reason.contains("chưa có mật khẩu") {
                        "the student computer has no room password".to_string()
                    } else if en() && e.reason.contains("chưa đặt mật khẩu") {
                        "this teacher computer has no room password".to_string()
                    } else {
                        e.reason.clone()
                    };
                    let p = Pending { id: i.id.clone(), name: i.name, user: i.user, ip: addr.ip().to_string(), reason, at: now_ms() };
                    self.pending.lock().unwrap().insert(i.id, p.clone());
                    let _ = self.app.emit("pending", self.pending());
                }
                bail!("{}", e.reason);
            }
        };
        if self.pending.lock().unwrap().remove(&info.id).is_some() {
            let _ = self.app.emit("pending", self.pending());
        }
        if outcome == Outcome::Paired {
            self.notice(l!("Đã ghép máy {} bằng mật khẩu phòng", "Paired {} with the room password", info.name));
        }
        let id = info.id.clone();
        {
            let mut m = self.machines.lock().unwrap();
            let e = m.entry(id.clone()).or_default();
            e.name = info.name.clone();
            e.ip = addr.ip().to_string();
            e.last_seen = now_ms();
            if !info.macs.is_empty() {
                e.macs = info.macs.clone();
            }
        }
        self.save_machines();
        let st = {
            let mut map = self.students.lock().unwrap();
            map.entry(id.clone()).or_insert_with(|| Arc::new(Student {
                id: id.clone(), addr: RwLock::new(String::new()), info: RwLock::new(AgentInfo::default()),
                online: AtomicBool::new(false), status: RwLock::new(None), tx: Mutex::new(None),
                streaming: AtomicBool::new(false),
            })).clone()
        };
        *st.info.write().unwrap() = info;
        *st.addr.write().unwrap() = addr.ip().to_string();
        let (tx, mut rx) = mpsc::channel::<(u8, Arc<Vec<u8>>)>(48);
        let conn = self.conn_seq.fetch_add(1, Ordering::Relaxed);
        *st.tx.lock().unwrap() = Some((conn, tx.clone())); // phiên cũ (nếu còn) mất kênh gửi và tự đóng
        st.online.store(true, Ordering::Relaxed);
        st.streaming.store(false, Ordering::Relaxed);
        self.emit_student(&st);

        // máy vừa vào lớp: áp dụng trạng thái hiện tại của lớp
        let _ = tx.try_send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::GetHealth))));
        let _ = tx.try_send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::SetLang { lang: self.settings().lang }))));
        // máy đang được chiếu cho cả lớp vừa nối lại: xin hình lại
        if self.show.lock().unwrap().as_ref().and_then(|s| s.source.as_ref()).is_some_and(|(id, _)| *id == st.id) {
            let _ = tx.try_send((K_CTRL, Arc::new(proto::ctrl_bytes(&self.relay_stream()))));
            st.streaming.store(true, Ordering::Relaxed);
        }
        let show = self.show.lock().unwrap().as_ref().map(|s| (s.fullscreen, s.targets.read().unwrap().contains(&st.id)));
        if let Some((fs, true)) = show {
            let _ = tx.try_send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::ShowStart { fullscreen: fs }))));
        }
        // luôn gửi chính sách hiện tại (kể cả "không giới hạn"), để máy còn giữ giới hạn cũ
        // từ lần Console trước được bỏ ngay
        let pol = self.effective_policy(&st.id);
        let _ = tx.try_send((K_CTRL, Arc::new(proto::ctrl_bytes(&self.signed_policy(&pol)))));
        if let Some(q) = self.quiz.lock().unwrap().as_ref().filter(|q| q.running && q.results.contains_key(&st.id)) {
            if !q.results[&st.id].done {
                let _ = tx.try_send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::QuizStart { quiz: personal(&q.quiz, &q.results[&st.id]) }))));
            }
        }

        let writer = tokio::spawn(async move {
            while let Some((k, d)) = rx.recv().await {
                if proto::write_frame(&mut wr, k, &d).await.is_err() {
                    break;
                }
                if rx.is_empty() && wr.flush().await.is_err() {
                    break;
                }
            }
        });

        let mut incoming: HashMap<u64, (String, Incoming)> = HashMap::new();
        let res: Result<()> = async {
            loop {
                let (k, d) = match tokio::time::timeout(Duration::from_secs(45), proto::read_frame(&mut rd)).await {
                    Ok(r) => r?,
                    Err(_) => bail!("{}", l!("máy học sinh không trả lời", "the student computer stopped responding")),
                };
                if st.tx.lock().unwrap().as_ref().map(|(c, _)| *c) != Some(conn) {
                    return Ok(()); // đã có phiên mới thay thế
                }
                match k {
                    K_THUMB => {
                        let _ = self.app.emit("thumb", json!({"id": st.id, "jpeg": B64.encode(&d)}));
                    }
                    K_STREAM => {
                        if let Some((_, tx)) = self.show.lock().unwrap().as_ref().and_then(|s| s.source.as_ref()).filter(|(id, _)| *id == st.id) {
                            let _ = tx.try_send(d.clone()); // máy chiếu chậm thì bỏ khung
                        }
                        let _ = self.app.emit("frame", json!({"id": st.id, "jpeg": B64.encode(&d)}));
                    }
                    K_FILE if d.len() >= 8 => {
                        let fid = u64::from_be_bytes(d[..8].try_into().unwrap());
                        let mut finished = None;
                        if let Some((task, f)) = incoming.get_mut(&fid) {
                            let data = &d[8..];
                            let n = (data.len() as u64).min(f.left) as usize;
                            f.file.write_all(&data[..n]).await?;
                            f.left -= n as u64;
                            if f.left == 0 {
                                finished = Some(task.clone());
                            }
                        }
                        if let Some(task) = finished {
                            if let Some((_, mut f)) = incoming.remove(&fid) {
                                f.file.flush().await?;
                                self.collected(&task, &st, &f.path);
                            }
                        }
                    }
                    K_CTRL => match proto::parse_ctrl(&d).unwrap_or(Ctrl::Pong) {
                        Ctrl::Status { status } => {
                            *st.status.write().unwrap() = Some(status.clone());
                            let _ = self.app.emit("status", json!({"id": st.id, "status": status}));
                        }
                        Ctrl::FileDone { id, ok, path, error } => {
                            if self.install_ready(&st, id, ok, &path, &error) {
                                continue;
                            }
                            let (batch, name) = self.file_meta.lock().unwrap().remove(&id).unwrap_or((0, path.clone()));
                            let _ = self.app.emit("file_done", json!({"batch": batch, "student": st.id, "name": name, "ok": ok,
                                                                       "path": path, "error": error}));
                        }
                        Ctrl::Health { health } => {
                            if let Some(m) = self.machines.lock().unwrap().get_mut(&st.id) {
                                m.health = Some(health);
                            }
                            self.emit_student(&st);
                        }
                        Ctrl::Software { items } => {
                            let _ = self.app.emit("software", json!({"id": st.id, "items": items}));
                        }
                        Ctrl::ExecResult { id, ok, code, output } => {
                            let _ = self.app.emit("exec_result", json!({"id": id, "student": st.id, "ok": ok, "code": code, "output": output}));
                        }
                        Ctrl::Notice { text } => {
                            let name = st.info.read().unwrap().name.clone();
                            self.notice(format!("{name}: {text}"));
                        }
                        Ctrl::CollectFile { task, id: fid, name, size } => {
                            let path = self.collect_path(&task, &st, &name);
                            if let Some(p) = path.parent() {
                                tokio::fs::create_dir_all(p).await?;
                            }
                            let file = tokio::fs::File::create(&path).await?;
                            if size == 0 {
                                drop(file);
                                self.collected(&task, &st, &path);
                            } else {
                                incoming.insert(fid, (task, Incoming { file, path, left: size }));
                            }
                        }
                        Ctrl::CollectEnd { task, files, error } => {
                            let name = st.info.read().unwrap().name.clone();
                            let _ = self.app.emit("collect", json!({"task": task, "student": st.id, "name": name,
                                                                     "done": true, "files": files, "error": error}));
                        }
                        Ctrl::QuizAnswer { id, answers, user, done } => self.quiz_answer(&st, &id, answers, user, done),
                        Ctrl::UpdateDone { ok, version, error } => {
                            let name = st.info.read().unwrap().name.clone();
                            if ok {
                                let _ = self.app.emit("info", l!("{name}: đã cập nhật lên {version}, đang khởi động lại", "{name}: updated to {version}, restarting"));
                            } else {
                                self.notice(l!("{name}: cập nhật thất bại – {error}", "{name}: update failed – {error}"));
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        .await;
        writer.abort();
        // chỉ đánh dấu ngoại tuyến nếu đây vẫn là phiên mới nhất của máy
        let mine = {
            let mut t = st.tx.lock().unwrap();
            if t.as_ref().map(|(c, _)| *c) == Some(conn) {
                *t = None;
                true
            } else {
                false
            }
        };
        if mine {
            st.online.store(false, Ordering::Relaxed);
            st.streaming.store(false, Ordering::Relaxed);
            let reason = match &res {
                Ok(()) => "closed".to_string(),
                Err(e) if e.to_string().contains(&l!("máy học sinh không trả lời", "the student computer stopped responding")) => "timeout".into(),
                Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::UnexpectedEof) => "closed".into(),
                Err(e) => format!("{e:#}"),
            };
            if let Some(m) = self.machines.lock().unwrap().get_mut(&st.id) {
                m.last_off = now_ms();
                m.off_reason = reason;
            }
            self.save_machines();
            self.emit_student(&st);
        }
        res
    }

    // -------------------------------------------------------------- cập nhật ảnh thu nhỏ định kỳ
    async fn poll(self: Arc<Self>) {
        let mut health_at = Instant::now();
        loop {
            if health_at.elapsed() > Duration::from_secs(60) {
                health_at = Instant::now();
                self.send_ctrl(&self.online_ids(), &Ctrl::GetHealth);
            }
            let s = self.settings();
            let list: Vec<Arc<Student>> = self.students.lock().unwrap().values().cloned().collect();
            let thumb = Arc::new(proto::ctrl_bytes(&Ctrl::GetThumb { width: s.thumb_width.clamp(160, 800), quality: 55 }));
            let status = Arc::new(proto::ctrl_bytes(&Ctrl::GetStatus));
            for st in list {
                if let Some(tx) = st.tx() {
                    if self.thumbs_on.load(Ordering::Relaxed) && !st.streaming.load(Ordering::Relaxed) {
                        let _ = tx.try_send((K_CTRL, thumb.clone()));
                    }
                    let _ = tx.try_send((K_CTRL, status.clone()));
                }
            }
            tokio::time::sleep(Duration::from_secs_f32(s.thumb_seconds.clamp(0.5, 30.0))).await;
        }
    }

    // -------------------------------------------------------------- lệnh
    /// Mở máy học sinh bằng Wake-on-LAN. Trả về số máy đã gửi lệnh.
    pub fn wake(&self, ids: &[String]) -> Result<usize> {
        let targets: Vec<(String, String, Vec<String>)> = {
            let m = self.machines.lock().unwrap();
            ids.iter().filter_map(|i| m.get(i).map(|x| (x.name.clone(), x.ip.clone(), x.macs.clone()))).collect()
        };
        let sock = std::net::UdpSocket::bind(("0.0.0.0", 0))?;
        sock.set_broadcast(true)?;
        let (mut n, mut unknown) = (0, vec![]);
        for (name, ip, macs) in targets {
            let pkts: Vec<Vec<u8>> = macs.iter().filter_map(|m| proto::wol_packet(m)).collect();
            if pkts.is_empty() {
                unknown.push(name);
                continue;
            }
            // gửi tới cả mạng (255.255.255.255) và địa chỉ broadcast của lớp mạng máy đó (x.y.z.255), cổng 9 và 7
            let mut dests = vec!["255.255.255.255".to_string()];
            if let Ok(std::net::IpAddr::V4(v4)) = ip.parse::<std::net::IpAddr>() {
                let o = v4.octets();
                dests.push(format!("{}.{}.{}.255", o[0], o[1], o[2]));
            }
            for p in &pkts {
                for d in &dests {
                    for port in [9u16, 7] {
                        let _ = sock.send_to(p, (d.as_str(), port));
                    }
                }
            }
            n += 1;
        }
        if n == 0 && !unknown.is_empty() {
            bail!("{}", l!("Chưa biết địa chỉ MAC của: {}. Máy cần bật và vào lớp một lần với LabControl 3.5.0 trở lên.",
                           "MAC address unknown for: {}. The computer must join the class once with LabControl 3.5.0 or newer.", unknown.join(", ")));
        }
        if !unknown.is_empty() {
            self.notice(l!("Chưa biết địa chỉ MAC của: {}", "MAC address unknown for: {}", unknown.join(", ")));
        }
        Ok(n)
    }

    pub fn online_ids(&self) -> Vec<String> {
        self.students.lock().unwrap().values().filter(|s| s.online.load(Ordering::Relaxed)).map(|s| s.id.clone()).collect()
    }

    pub fn send_ctrl(&self, ids: &[String], c: &Ctrl) -> usize {
        let data = Arc::new(proto::ctrl_bytes(c));
        let map = self.students.lock().unwrap();
        let mut n = 0;
        // máy đang được chiếu cho cả lớp: đóng cửa sổ xem không được tắt luồng hình
        let relay_src = matches!(c, Ctrl::StreamStop).then(|| self.show.lock().unwrap().as_ref().and_then(|s| s.source.as_ref().map(|x| x.0.clone()))).flatten();
        for id in ids {
            if relay_src.as_ref() == Some(id) {
                continue;
            }
            if let Some(st) = map.get(id) {
                match c {
                    Ctrl::StreamStart { .. } => st.streaming.store(true, Ordering::Relaxed),
                    Ctrl::StreamStop => st.streaming.store(false, Ordering::Relaxed),
                    _ => {}
                }
                if let Some(tx) = st.tx() {
                    if tx.try_send((K_CTRL, data.clone())).is_ok() {
                        n += 1;
                    }
                }
            }
        }
        n
    }

    pub fn remove(&self, id: &str) {
        let s = self.students.lock().unwrap().remove(id);
        if let Some(s) = s {
            *s.tx.lock().unwrap() = None;
        }
        self.machines.lock().unwrap().remove(id);
        self.save_machines();
        let _ = self.app.emit("student_removed", id.to_string());
    }

    pub fn dismiss_pending(&self, id: &str) {
        self.pending.lock().unwrap().remove(id);
        let _ = self.app.emit("pending", self.pending());
    }

    pub fn set_seat(&self, id: &str, seat: Option<(u32, u32)>) {
        {
            let mut m = self.machines.lock().unwrap();
            // ghế đã có máy khác thì đổi chỗ hai máy
            if let Some(seat) = seat {
                let old = m.get(id).and_then(|x| x.seat);
                let other = m.iter().find(|(k, v)| k.as_str() != id && v.seat == Some(seat)).map(|(k, _)| k.clone());
                if let Some(o) = other {
                    if let Some(x) = m.get_mut(&o) {
                        x.seat = old;
                    }
                }
            }
            m.entry(id.to_string()).or_default().seat = seat;
        }
        self.save_machines();
        let list: Vec<Arc<Student>> = self.students.lock().unwrap().values().cloned().collect();
        for s in list {
            self.emit_student(&s);
        }
    }

    /// Xếp tự động các máy chưa có ghế theo tên
    pub fn auto_seats(&self, cols: u32) {
        let order: Vec<String> = self.students().into_iter().map(|s| s.id).collect();
        {
            let mut m = self.machines.lock().unwrap();
            for (i, id) in order.iter().enumerate() {
                let c = cols.max(1);
                m.entry(id.clone()).or_default().seat = Some((i as u32 % c, i as u32 / c));
            }
        }
        self.save_machines();
        let list: Vec<Arc<Student>> = self.students.lock().unwrap().values().cloned().collect();
        for s in list {
            self.emit_student(&s);
        }
    }

    pub fn set_label(&self, id: &str, label: &str) {
        self.machines.lock().unwrap().entry(id.to_string()).or_default().label = label.trim().chars().take(60).collect();
        self.save_machines();
        if let Some(s) = self.students.lock().unwrap().get(id).cloned() {
            self.emit_student(&s);
        }
    }

    // -------------------------------------------------------------- giới hạn (chặn web, ứng dụng, chế độ thi)
    /// ts tăng dần cho các lệnh ký (Helper từ chối lệnh có ts không lớn hơn lệnh trước)
    fn next_ts(&self) -> u64 {
        let now = now_ms();
        let prev = self.sign_ts.fetch_max(now, Ordering::SeqCst);
        if prev >= now { self.sign_ts.fetch_add(1, Ordering::SeqCst) + 1 } else { now }
    }

    /// Chạy lệnh trên các máy. Trả về mã lượt để giao diện gom kết quả.
    pub fn exec(&self, ids: &[String], cmd: &str, admin: bool) -> Result<u64> {
        let cmd = cmd.trim();
        if cmd.is_empty() {
            bail!("{}", l!("Chưa nhập lệnh", "No command entered"));
        }
        let id = self.file_seq.fetch_add(1, Ordering::Relaxed);
        let ts = self.next_ts();
        let sig = if admin { auth::sign_policy(&self.key, &auth::exec_message(cmd), ts) } else { String::new() };
        if self.send_ctrl(ids, &Ctrl::Exec { id, cmd: cmd.into(), admin, ts, sig }) == 0 {
            bail!("{}", l!("Không có máy nào đang trực tuyến trong các máy đã chọn", "None of the selected computers is online"));
        }
        Ok(id)
    }

    /// Gửi file cài đặt rồi chạy `tpl` (có "{file}" là đường dẫn file trên máy học sinh) bằng quyền quản trị
    pub fn install(self: &Arc<Self>, ids: Vec<String>, path: String, tpl: String) -> Result<u64> {
        let p = PathBuf::from(&path);
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).ok_or_else(|| anyhow!("{}", l!("File không hợp lệ", "Invalid file")))?;
        if !tpl.contains("{file}") {
            bail!("{}", l!("Lệnh cài cần có {{file}} (chỗ đặt đường dẫn file cài)", "The install command needs {{file}} (the installer path)"));
        }
        let targets: Vec<Arc<Student>> = {
            let map = self.students.lock().unwrap();
            ids.iter().filter_map(|i| map.get(i).cloned()).filter(|s| s.online.load(Ordering::Relaxed)).collect()
        };
        if targets.is_empty() {
            bail!("{}", l!("Không có máy nào đang trực tuyến trong các máy đã chọn", "None of the selected computers is online"));
        }
        let batch = self.file_seq.fetch_add(1, Ordering::Relaxed);
        for st in targets {
            let fid = self.file_seq.fetch_add(1, Ordering::Relaxed);
            self.installs.lock().unwrap().insert(fid, (batch, tpl.clone()));
            let (me, p, name) = (self.clone(), p.clone(), name.clone());
            tauri::async_runtime::spawn(async move {
                if let Err(e) = me.send_one(&st, &p, &format!("CaiDat/{name}"), fid).await {
                    me.installs.lock().unwrap().remove(&fid);
                    let _ = me.app.emit("exec_result", json!({"id": batch, "student": st.id, "ok": false, "code": -1,
                                                               "output": l!("Không gửi được file cài: {e:#}", "Cannot send the installer: {e:#}")}));
                }
            });
        }
        Ok(batch)
    }

    /// File cài đã tới máy học sinh: chạy lệnh cài
    fn install_ready(&self, st: &Student, fid: u64, ok: bool, path: &str, error: &str) -> bool {
        let Some((batch, tpl)) = self.installs.lock().unwrap().remove(&fid) else { return false };
        if !ok {
            let _ = self.app.emit("exec_result", json!({"id": batch, "student": st.id, "ok": false, "code": -1, "output": error}));
            return true;
        }
        let quoted = if Self::platform_of(&st.info.read().unwrap()) == "windows" { format!("\"{path}\"") } else { format!("'{}'", path.replace('\'', "'\\''")) };
        let cmd = tpl.replace("{file}", &quoted);
        let ts = self.next_ts();
        let sig = auth::sign_policy(&self.key, &auth::exec_message(&cmd), ts);
        self.send_ctrl(&[st.id.clone()], &Ctrl::Exec { id: batch, cmd, admin: true, ts, sig });
        true
    }

    pub fn set_thumbs(&self, on: bool) {
        self.thumbs_on.store(on, Ordering::Relaxed);
    }

    pub fn get_software(&self, id: &str) -> usize {
        self.send_ctrl(&[id.to_string()], &Ctrl::GetSoftware)
    }

    pub fn refresh_health(&self) -> usize {
        self.send_ctrl(&self.online_ids(), &Ctrl::GetHealth)
    }

    /// Gỡ phần mềm `name` trên các máy (mỗi máy tự tìm lệnh gỡ của mình). Trả về mã lượt.
    pub fn uninstall(&self, ids: &[String], name: &str) -> Result<u64> {
        let id = self.file_seq.fetch_add(1, Ordering::Relaxed);
        let mut n = 0;
        for sid in ids {
            let ts = self.next_ts();
            let sig = auth::sign_policy(&self.key, &auth::uninstall_message(name), ts);
            n += self.send_ctrl(&[sid.clone()], &Ctrl::Uninstall { id, name: name.into(), ts, sig });
        }
        if n == 0 {
            bail!("{}", l!("Không có máy nào đang trực tuyến trong các máy đã chọn", "None of the selected computers is online"));
        }
        Ok(id)
    }

    /// Đóng băng / mở băng tài khoản học sinh đang đăng nhập trên các máy. Trả về số máy đã gửi.
    pub fn freeze(&self, ids: &[String], on: bool) -> Result<usize> {
        let list: Vec<(String, String)> = {
            let map = self.students.lock().unwrap();
            ids.iter().filter_map(|i| map.get(i)).filter(|s| s.online.load(Ordering::Relaxed)).map(|s| {
                let user = s.status.read().unwrap().as_ref().map(|x| x.user.clone()).filter(|u| !u.is_empty())
                    .unwrap_or_else(|| s.info.read().unwrap().user.clone());
                (s.id.clone(), user)
            }).collect()
        };
        let mut n = 0;
        for (id, user) in list.into_iter().filter(|(_, u)| !u.is_empty()) {
            let ts = self.next_ts();
            let sig = auth::sign_policy(&self.key, &auth::freeze_message(on, &user), ts);
            n += self.send_ctrl(&[id], &Ctrl::Freeze { on, user, ts, sig });
        }
        if n == 0 {
            bail!("{}", l!("Không có máy nào đang trực tuyến có học sinh đăng nhập", "No online computer has a signed-in student"));
        }
        Ok(n)
    }

    fn signed_policy(&self, p: &Policy) -> Ctrl {
        let ts = now_ms();
        let sig = auth::sign_policy(&self.key, &serde_json::to_string(p).unwrap_or_default(), ts);
        Ctrl::SetPolicy { policy: p.clone(), ts, sig }
    }

    fn emit_policy(&self) {
        let _ = self.app.emit("policy", json!({"policy": self.policy(), "overrides": self.overrides()}));
    }

    /// Đặt giới hạn. `ids` = None: cho cả lớp (xóa mọi giới hạn riêng); Some: chỉ các máy này (giới hạn riêng).
    pub fn set_policy(&self, p: Policy, ids: Option<Vec<String>>) -> usize {
        let targets = match ids {
            None => {
                *self.policy.write().unwrap() = p.clone();
                self.overrides.write().unwrap().clear();
                self.online_ids()
            }
            Some(ids) => {
                let mut o = self.overrides.write().unwrap();
                for id in &ids {
                    o.insert(id.clone(), p.clone());
                }
                ids
            }
        };
        self.emit_policy();
        self.send_ctrl(&targets, &self.signed_policy(&p))
    }

    /// Bỏ giới hạn riêng: các máy này dùng lại giới hạn chung của lớp
    pub fn clear_override(&self, ids: Vec<String>) -> usize {
        {
            let mut o = self.overrides.write().unwrap();
            for id in &ids {
                o.remove(id);
            }
        }
        self.emit_policy();
        let p = self.policy();
        self.send_ctrl(&ids, &self.signed_policy(&p))
    }

    /// Máy học sinh tự bỏ giới hạn sau 3 phút không nhận lại (phòng khi Console bị tắt ngang),
    /// nên Console gửi lại mỗi phút.
    async fn refresh_policy(self: Arc<Self>) {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            for id in self.online_ids() {
                let p = self.effective_policy(&id);
                if p != Policy::default() {
                    self.send_ctrl(&[id], &self.signed_policy(&p));
                }
            }
        }
    }

    /// Đẩy mật khẩu phòng mới xuống các máy đang nối (máy đã ghép vẫn dùng được, máy mới phải dùng mật khẩu mới)
    pub fn push_password(&self) -> usize {
        let pw = self.settings().room_password;
        let ts = now_ms();
        let sig = auth::sign_policy(&self.key, &format!("password:{pw}"), ts);
        self.send_ctrl(&self.online_ids(), &Ctrl::SetPairPassword { password: pw, ts, sig })
    }

    // -------------------------------------------------------------- bài tập
    pub fn assign(&self, ids: &[String], title: &str, text: &str) -> Result<Task> {
        let title = title.trim();
        if title.is_empty() {
            bail!("{}", l!("Hãy đặt tên bài tập", "Please give the assignment a title"));
        }
        let t = Task { id: format!("bt{}", now_ms()), title: title.into(), text: text.into(), created: now_ms(), collected: HashMap::new() };
        {
            let mut ts = self.tasks.lock().unwrap();
            ts.insert(0, t.clone());
            ts.truncate(100);
            let _ = write_json(&self.dir.join("tasks.json"), &*ts);
        }
        self.send_ctrl(ids, &Ctrl::Assign { task: t.id.clone(), title: t.title.clone(), text: t.text.clone() });
        let _ = self.app.emit("tasks", self.tasks());
        Ok(t)
    }

    pub fn collect(&self, ids: &[String], task: &str) -> Result<usize> {
        let t = {
            let mut ts = self.tasks.lock().unwrap();
            let t = ts.iter_mut().find(|t| t.id == task).ok_or_else(|| anyhow!("{}", l!("Không thấy bài tập", "Assignment not found")))?;
            for id in ids {
                t.collected.remove(id); // thu lại thì đếm lại từ đầu (file cũ bị ghi đè)
            }
            let t = t.clone();
            let _ = write_json(&self.dir.join("tasks.json"), &*ts);
            t
        };
        let _ = self.app.emit("tasks", self.tasks());
        std::fs::create_dir_all(self.task_dir(&t))?;
        Ok(self.send_ctrl(ids, &Ctrl::Collect { task: t.id, title: t.title }))
    }

    pub fn delete_task(&self, task: &str) {
        let mut ts = self.tasks.lock().unwrap();
        ts.retain(|t| t.id != task);
        let _ = write_json(&self.dir.join("tasks.json"), &*ts);
        drop(ts);
        let _ = self.app.emit("tasks", self.tasks());
    }

    pub fn task_dir_by_id(&self, task: &str) -> Option<PathBuf> {
        self.tasks.lock().unwrap().iter().find(|t| t.id == task).map(|t| self.task_dir(t))
    }

    fn task_dir(&self, t: &Task) -> PathBuf {
        self.out_dir.join("BaiNop").join(safe_part(&t.title))
    }

    fn collect_path(&self, task: &str, st: &Student, rel: &str) -> PathBuf {
        let base = self.tasks.lock().unwrap().iter().find(|t| t.id == task).map(|t| self.task_dir(t))
            .unwrap_or_else(|| self.out_dir.join("BaiNop").join(safe_part(task)));
        let info = st.info.read().unwrap().clone();
        let label = self.machines.lock().unwrap().get(&st.id).map(|m| m.label.clone()).unwrap_or_default();
        let who = if !label.is_empty() { format!("{} - {label}", info.name) }
                  else if info.user.is_empty() { info.name } else { format!("{} - {}", info.name, info.user) };
        base.join(safe_part(&who)).join(safe_rel(rel))
    }

    fn collected(&self, task: &str, st: &Student, path: &Path) {
        let n = {
            let mut ts = self.tasks.lock().unwrap();
            let Some(t) = ts.iter_mut().find(|t| t.id == task) else { return };
            let c = t.collected.entry(st.id.clone()).or_insert(0);
            *c += 1;
            let n = *c;
            let _ = write_json(&self.dir.join("tasks.json"), &*ts);
            n
        };
        let name = st.info.read().unwrap().name.clone();
        let _ = self.app.emit("collect", json!({"task": task, "student": st.id, "name": name, "done": false,
                                                 "files": n, "path": path.display().to_string()}));
    }

    // -------------------------------------------------------------- trắc nghiệm
    pub fn quiz_start(&self, ids: &[String], mut quiz: Quiz) -> Result<usize> {
        if quiz.questions.is_empty() {
            bail!("{}", l!("Bài trắc nghiệm chưa có câu hỏi", "The quiz has no questions"));
        }
        for (i, q) in quiz.questions.iter().enumerate() {
            if q.q.trim().is_empty() || q.options.len() < 2 {
                bail!("{}", l!("Câu {} cần nội dung và ít nhất 2 đáp án", "Question {} needs text and at least 2 answers", i + 1));
            }
            if q.answer.is_none_or(|a| a >= q.options.len()) {
                bail!("{}", l!("Câu {} chưa chọn đáp án đúng", "Question {} has no correct answer", i + 1));
            }
        }
        quiz.id = format!("tn{}", now_ms());
        // máy trực tuyến + máy vừa rớt mạng (< 2 phút): máy rớt nhận đề ngay khi nối lại
        let recent: std::collections::HashSet<String> = self.machines.lock().unwrap().iter()
            .filter(|(_, m)| m.last_off > 0 && now_ms().saturating_sub(m.last_off) < 120_000).map(|(id, _)| id.clone()).collect();
        let map = self.students.lock().unwrap();
        let mut seed = now_ms();
        let results = ids.iter().filter_map(|id| map.get(id)).filter(|s| s.online.load(Ordering::Relaxed) || recent.contains(&s.id)).map(|s| {
            let i = s.info.read().unwrap();
            let n = quiz.questions.len();
            let mut order: Vec<usize> = (0..n).collect();
            if quiz.shuffle_q {
                shuffle(&mut order, &mut seed);
            }
            let opts = if quiz.shuffle_a {
                order.iter().map(|&q| { let mut o: Vec<usize> = (0..quiz.questions[q].options.len()).collect(); shuffle(&mut o, &mut seed); o }).collect()
            } else {
                vec![]
            };
            if !quiz.shuffle_q && !quiz.shuffle_a {
                order.clear();
            }
            (s.id.clone(), QuizResult { answers: vec![-1; n], order, opts, name: i.name.clone(), user: i.user.clone(), ..Default::default() })
        }).collect::<HashMap<_, _>>();
        drop(map);
        if results.is_empty() {
            bail!("{}", l!("Không có máy nào đang trực tuyến trong các máy đã chọn", "None of the selected computers is online"));
        }
        let run = QuizRun { quiz: quiz.clone(), started: now_ms(), running: true, results };
        *self.quiz.lock().unwrap() = Some(run.clone());
        let _ = self.app.emit("quiz", &run);
        // mỗi máy một đề (đã trộn theo hoán vị riêng)
        Ok(run.results.iter().map(|(id, r)| self.send_ctrl(&[id.clone()], &Ctrl::QuizStart { quiz: personal(&quiz, r) })).sum())
    }

    pub fn quiz_stop(&self) {
        let ids = {
            let mut q = self.quiz.lock().unwrap();
            let Some(q) = q.as_mut() else { return };
            q.running = false;
            let _ = self.app.emit("quiz", &*q);
            let _ = self.save_quiz(q);
            (q.quiz.id.clone(), q.results.keys().cloned().collect::<Vec<_>>())
        };
        self.send_ctrl(&ids.1, &Ctrl::QuizStop { id: ids.0 });
    }

    fn quiz_answer(&self, st: &Student, id: &str, answers: Vec<i32>, user: String, done: bool) {
        let mut q = self.quiz.lock().unwrap();
        let Some(run) = q.as_mut().filter(|q| q.quiz.id == id) else { return };
        let answers = match run.results.get(&st.id) {
            Some(r) => unshuffle(r, &answers, run.quiz.questions.len()),
            None => answers,
        };
        let correct = run.quiz.questions.iter().zip(&answers)
            .filter(|(q, a)| q.answer.map(|x| x as i32) == Some(**a)).count() as u32;
        let r = run.results.entry(st.id.clone()).or_default();
        if r.done {
            return; // đã nộp thì không sửa được
        }
        r.answers = answers;
        r.done = done;
        r.correct = correct;
        if !user.is_empty() {
            r.user = user;
        }
        r.name = st.info.read().unwrap().name.clone();
        let _ = self.app.emit("quiz", &*run);
        if done {
            let _ = self.save_quiz(run);
        }
    }

    fn save_quiz(&self, q: &QuizRun) -> Result<()> {
        let d = self.out_dir.join("TracNghiem");
        std::fs::create_dir_all(&d)?;
        let name = format!("{} - {}.csv", safe_part(&q.quiz.title), q.quiz.id);
        std::fs::write(d.join(name), quiz_csv(q))?;
        Ok(())
    }

    pub fn quiz_csv_path(&self) -> Option<PathBuf> {
        let q = self.quiz.lock().unwrap().clone()?;
        let _ = self.save_quiz(&q);
        Some(self.out_dir.join("TracNghiem").join(format!("{} - {}.csv", safe_part(&q.quiz.title), q.quiz.id)))
    }

    // -------------------------------------------------------------- gửi file
    /// Gửi file và/hoặc cả thư mục (giữ cấu trúc thư mục con) tới các máy đang trực tuyến.
    /// Mỗi máy nhận lần lượt từng file; các máy nhận song song.
    pub fn send_files(self: &Arc<Self>, ids: Vec<String>, paths: Vec<String>) -> Result<SendBatch> {
        let files = expand_paths(&paths)?;
        if files.is_empty() {
            bail!("{}", l!("Thư mục trống, không có file nào để gửi", "The folder is empty, nothing to send"));
        }
        let targets: Vec<Arc<Student>> = {
            let map = self.students.lock().unwrap();
            ids.iter().filter_map(|i| map.get(i).cloned()).filter(|s| s.online.load(Ordering::Relaxed)).collect()
        };
        if targets.is_empty() {
            bail!("{}", l!("Không có máy nào đang trực tuyến trong các máy đã chọn", "None of the selected computers is online"));
        }
        let batch = self.file_seq.fetch_add(1, Ordering::Relaxed);
        let bytes: u64 = files.iter().map(|f| f.2).sum();
        let out = SendBatch { batch, files: files.len(), machines: targets.len(), total: files.len() * targets.len(), bytes };
        let files = Arc::new(files);
        for st in targets {
            let me = self.clone();
            let files = files.clone();
            tauri::async_runtime::spawn(async move {
                for (path, name, _) in files.iter() {
                    let fid = me.file_seq.fetch_add(1, Ordering::Relaxed);
                    me.file_meta.lock().unwrap().insert(fid, (batch, name.clone()));
                    if let Err(e) = me.send_one(&st, path, name, fid).await {
                        me.file_meta.lock().unwrap().remove(&fid);
                        let _ = me.app.emit("file_done", json!({"batch": batch, "student": st.id, "name": name, "ok": false,
                                                                 "error": format!("{e:#}")}));
                    }
                }
            });
        }
        Ok(out)
    }

    async fn send_one(&self, st: &Student, p: &Path, name: &str, fid: u64) -> Result<()> {
        let _slot = self.xfer_slots.clone().acquire_owned().await?;
        let tx = st.tx().ok_or_else(|| anyhow!("{}", l!("máy đã mất kết nối", "the computer disconnected")))?;
        let mut f = tokio::fs::File::open(p).await.map_err(|e| anyhow!("{}", l!("không mở được file: {e}", "cannot open the file: {e}")))?;
        let size = f.metadata().await?.len();
        tx.send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::FileBegin { id: fid, name: name.to_string(), size })))).await?;
        // đoạn 64 KB: hàng đợi mỗi máy giữ tối đa ~3 MB, gửi cho cả lớp không tốn nhiều RAM
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            let mut chunk = Vec::with_capacity(n + 8);
            chunk.extend_from_slice(&fid.to_be_bytes());
            chunk.extend_from_slice(&buf[..n]);
            send_bulk(&tx, chunk).await.map_err(|_| anyhow!("{}", l!("máy đã mất kết nối", "the computer disconnected")))?;
        }
        tx.send((K_CTRL, Arc::new(proto::ctrl_bytes(&Ctrl::FileEnd { id: fid })))).await.map_err(|_| anyhow!("{}", l!("máy đã mất kết nối", "the computer disconnected")))?;
        Ok(())
    }

    // -------------------------------------------------------------- trình chiếu màn hình giáo viên
    fn relay_stream(&self) -> Ctrl {
        let s = self.settings();
        Ctrl::StreamStart { width: 1600, fps: s.show_fps.clamp(2, 20), quality: 70, notice: s.view_notice }
    }

    /// Chiếu màn hình máy học sinh `source` cho các máy `ids` (máy nguồn không tự chiếu cho mình)
    pub fn start_relay(self: &Arc<Self>, source: String, ids: Vec<String>, fullscreen: bool) -> Result<()> {
        let online = self.students.lock().unwrap().get(&source).is_some_and(|s| s.online.load(Ordering::Relaxed));
        if !online {
            bail!("{}", l!("Máy này đang ngoại tuyến", "This computer is offline"));
        }
        let ids: Vec<String> = ids.into_iter().filter(|i| *i != source).collect();
        self.start_show_from(ids, fullscreen, Some(source))
    }

    pub fn start_show(self: &Arc<Self>, ids: Vec<String>, fullscreen: bool) -> Result<()> {
        self.start_show_from(ids, fullscreen, None)
    }

    fn start_show_from(self: &Arc<Self>, ids: Vec<String>, fullscreen: bool, source: Option<String>) -> Result<()> {
        self.stop_show();
        let stop = Arc::new(AtomicBool::new(false));
        let targets = Arc::new(RwLock::new(ids.clone()));
        let (ftx, frx) = std::sync::mpsc::sync_channel::<Vec<u8>>(2);
        let src = source.clone().map(|id| (id, ftx));
        *self.show.lock().unwrap() = Some(Show { stop: stop.clone(), targets: targets.clone(), fullscreen, source: src });
        if let Some(id) = &source {
            self.send_ctrl(&[id.clone()], &self.relay_stream());
        }
        self.send_ctrl(&ids, &Ctrl::ShowStart { fullscreen });
        let me = self.clone();
        let s = self.settings();
        let frames = source.is_some().then_some(frx);
        std::thread::spawn(move || {
            if let Err(e) = me.show_loop(stop, targets, frames, s.show_fps.clamp(2, 30), s.show_quality.clamp(30, 90)) {
                me.notice(l!("Trình chiếu dừng: {e:#}", "Presentation stopped: {e:#}"));
                me.stop_show();
            }
        });
        let _ = self.app.emit("show", true);
        Ok(())
    }

    pub fn stop_show(&self) {
        let cur = self.show.lock().unwrap().take(); // nhả khóa trước khi gửi lệnh (send_ctrl cũng đọc `show`)
        if let Some(s) = cur {
            s.stop.store(true, Ordering::Relaxed);
            let ids = s.targets.read().unwrap().clone();
            self.send_ctrl(&ids, &Ctrl::ShowStop);
            if let Some((id, _)) = s.source {
                self.send_ctrl(&[id], &Ctrl::StreamStop);
            }
            let _ = self.app.emit("show", false);
        }
    }

    /// `frames`: khung JPEG từ máy học sinh đang được chiếu; None = chụp màn hình giáo viên
    fn show_loop(&self, stop: Arc<AtomicBool>, targets: Arc<RwLock<Vec<String>>>, frames: Option<std::sync::mpsc::Receiver<Vec<u8>>>,
                 fps: u32, quality: u8) -> Result<()> {
        let mut cap = if frames.is_none() { Some(capture::Capturer::new()?) } else { None };
        let mut enc = img::TileEncoder::new();
        let period = Duration::from_millis(1000 / fps as u64);
        let mut last_key = Instant::now() - Duration::from_secs(60);
        while !stop.load(Ordering::Relaxed) {
            let t0 = Instant::now();
            let f = match (&mut cap, &frames) {
                (Some(c), _) => c.capture()?,
                (None, Some(rx)) => {
                    let Ok(jpg) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
                    let Ok((width, height, mut px)) = img::decode_rgba(&jpg) else { continue };
                    px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2)); // RGBA -> BGRA
                    capture::Frame { width, height, bgra: px }
                }
                _ => unreachable!(),
            };
            let f = if f.width > 1920 { img::downscale(&f, 1920) } else { f };
            // khung đầy đủ mỗi 2 giây để máy vào sau / máy bị rớt gói vẫn có hình đúng
            let key = last_key.elapsed() > Duration::from_secs(2);
            if key {
                last_key = Instant::now();
            }
            if let Some(pkt) = enc.encode(&f, key, quality)? {
                let pkt = Arc::new(pkt);
                let ids = targets.read().unwrap().clone();
                let map = self.students.lock().unwrap();
                for id in ids {
                    if let Some(tx) = map.get(&id).and_then(|s| s.tx()) {
                        let _ = tx.try_send((K_TILES, pkt.clone())); // máy chậm thì bỏ khung, chờ khung đầy đủ kế tiếp
                    }
                }
            }
            let el = t0.elapsed();
            if el < period {
                std::thread::sleep(period - el);
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct SendBatch {
    pub batch: u64,
    pub files: usize,
    pub machines: usize,
    pub total: usize,
    pub bytes: u64,
}

const MAX_SEND_FILES: usize = 2000;
const MAX_SEND_BYTES: u64 = 4 << 30;

/// Danh sách (đường dẫn, tên gửi đi, kích thước). Thư mục được duyệt đệ quy, tên gửi đi giữ
/// tên thư mục gốc: "BaiTap/hinh/a.png".
fn expand_paths(paths: &[String]) -> Result<Vec<(PathBuf, String, u64)>> {
    let mut out = Vec::new();
    let mut total = 0u64;
    for p in paths {
        let p = PathBuf::from(p);
        let meta = std::fs::metadata(&p).map_err(|e| anyhow!("{}", l!("Không đọc được {}: {e}", "Cannot read {}: {e}", p.display())))?;
        let base = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
        if meta.is_file() {
            total += meta.len();
            out.push((p, base, meta.len()));
            continue;
        }
        let mut stack = vec![(p.clone(), base, 0usize)];
        while let Some((dir, rel, depth)) = stack.pop() {
            let mut entries: Vec<_> = std::fs::read_dir(&dir)?.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().to_string();
                let Ok(ft) = e.file_type() else { continue };
                let child_rel = format!("{rel}/{name}");
                if ft.is_dir() && depth < 8 {
                    stack.push((e.path(), child_rel, depth + 1));
                } else if ft.is_file() {
                    let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                    total += size;
                    out.push((e.path(), child_rel, size));
                }
                if out.len() > MAX_SEND_FILES {
                    bail!("{}", l!("Quá nhiều file (tối đa {MAX_SEND_FILES} file một lần)", "Too many files (at most {MAX_SEND_FILES} at once)"));
                }
            }
        }
    }
    if total > MAX_SEND_BYTES {
        bail!("{}", l!("Dung lượng quá lớn (tối đa 4 GB một lần)", "Too large (at most 4 GB at once)"));
    }
    Ok(out)
}

/// Bỏ đáp án trước khi gửi đề xuống máy học sinh
/// Gửi một gói dữ liệu file, chỉ khi hàng đợi của máy còn trống nhiều: lệnh hỏi trạng thái / ảnh thu nhỏ luôn
/// chen được vào, máy học sinh vẫn trả lời đều nên không bị coi là mất kết nối khi đang nhận file lớn.
async fn send_bulk(tx: &Tx, chunk: Vec<u8>) -> Result<()> {
    while tx.capacity() < 40 {
        if tx.is_closed() {
            bail!("mất kết nối");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tx.send((K_FILE, Arc::new(chunk))).await.map_err(|_| anyhow!("mất kết nối"))
}

/// Đề riêng của một máy: trộn theo hoán vị đã lưu, bỏ đáp án
fn personal(q: &Quiz, r: &QuizResult) -> Quiz {
    let mut out = strip(q);
    if !r.order.is_empty() {
        out.questions = r.order.iter().enumerate().map(|(k, &qi)| {
            let mut x = out.questions[qi].clone();
            if let Some(o) = r.opts.get(k) {
                x.options = o.iter().map(|&j| q.questions[qi].options[j].clone()).collect();
            }
            x
        }).collect();
    }
    out
}

/// Đáp án máy gửi (theo thứ tự trên máy) -> theo thứ tự câu và đáp án gốc
fn unshuffle(r: &QuizResult, answers: &[i32], n: usize) -> Vec<i32> {
    if r.order.is_empty() {
        return answers.to_vec();
    }
    let mut out = vec![-1; n];
    for (k, &a) in answers.iter().enumerate() {
        let Some(&qi) = r.order.get(k) else { continue };
        out[qi] = match r.opts.get(k) {
            Some(o) if a >= 0 => o.get(a as usize).map(|&j| j as i32).unwrap_or(-1),
            _ => a,
        };
    }
    out
}

/// Trộn ngẫu nhiên (xorshift, đủ cho xáo đề; không dùng cho bảo mật)
fn shuffle(v: &mut [usize], seed: &mut u64) {
    for i in (1..v.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        v.swap(i, (*seed % (i as u64 + 1)) as usize);
    }
}

fn strip(q: &Quiz) -> Quiz {
    let mut q = q.clone();
    for x in &mut q.questions {
        x.answer = None;
    }
    q
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

pub fn quiz_csv(q: &QuizRun) -> String {
    let n = q.quiz.questions.len();
    let mut out = String::from(if en() { "\u{feff}Computer,Student,Handed in,Correct,Score (out of 10)" }
                               else { "\u{feff}Máy,Học sinh,Đã nộp,Số câu đúng,Điểm (thang 10)" });
    for i in 0..n {
        out.push_str(&format!(",{} {}", if en() { "Q" } else { "Câu" }, i + 1));
    }
    out.push('\n');
    let mut rows: Vec<&QuizResult> = q.results.values().collect();
    rows.sort_by(|a, b| natural(&a.name).cmp(&natural(&b.name)));
    for r in rows {
        let score = if n > 0 { r.correct as f32 * 10.0 / n as f32 } else { 0.0 };
        out.push_str(&format!("{},{},{},{},{:.2}", csv_cell(&r.name), csv_cell(&r.user), if r.done { l!("Có", "Yes") } else { l!("Chưa", "No") }, r.correct, score));
        for a in &r.answers {
            out.push(',');
            if *a >= 0 {
                out.push((b'A' + *a as u8) as char);
            }
        }
        out.push('\n');
    }
    out.push_str(if en() { "Answer key,,,," } else { "Đáp án,,,," });
    for x in &q.quiz.questions {
        out.push(',');
        if let Some(a) = x.answer {
            out.push((b'A' + a as u8) as char);
        }
    }
    out.push('\n');
    out
}

fn natural(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut txt = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !txt.is_empty() {
                out.push((1, 0, std::mem::take(&mut txt).to_lowercase()));
            }
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((0, num.parse().unwrap_or(0), String::new()));
                num.clear();
            }
            txt.push(c);
        }
    }
    if !num.is_empty() {
        out.push((0, num.parse().unwrap_or(0), String::new()));
    }
    if !txt.is_empty() {
        out.push((1, 0, txt.to_lowercase()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiz_shuffle_roundtrip() {
        let q = Quiz { questions: (0..5).map(|i| lc_core::proto::QuizQuestion { q: format!("c{i}"), options: vec!["a".into(), "b".into(), "c".into()],
                                                                                  answer: Some(i % 3), ..Default::default() }).collect(),
                       shuffle_q: true, shuffle_a: true, ..Default::default() };
        let mut seed = 12345u64;
        let mut order: Vec<usize> = (0..5).collect();
        shuffle(&mut order, &mut seed);
        let opts: Vec<Vec<usize>> = order.iter().map(|_| { let mut o = vec![0, 1, 2]; shuffle(&mut o, &mut seed); o }).collect();
        let r = QuizResult { order, opts, ..Default::default() };
        let p = personal(&q, &r);
        assert!(p.questions.iter().all(|x| x.answer.is_none()));
        // học sinh chọn đúng hết trên đề đã trộn
        let shown: Vec<i32> = p.questions.iter().enumerate().map(|(k, x)| {
            let qi = r.order[k];
            x.options.iter().position(|o| *o == q.questions[qi].options[q.questions[qi].answer.unwrap()]).unwrap() as i32
        }).collect();
        let back = unshuffle(&r, &shown, 5);
        assert_eq!(back, q.questions.iter().map(|x| x.answer.unwrap() as i32).collect::<Vec<_>>());
    }
    #[test]
    fn expand_folder() {
        let d = std::env::temp_dir().join(format!("lc-exp-{}", std::process::id()));
        std::fs::create_dir_all(d.join("BaiTap/hinh")).unwrap();
        std::fs::write(d.join("BaiTap/de.txt"), b"de").unwrap();
        std::fs::write(d.join("BaiTap/hinh/a.png"), b"png").unwrap();
        std::fs::write(d.join("le.txt"), b"x").unwrap();
        let v = expand_paths(&[d.join("BaiTap").display().to_string(), d.join("le.txt").display().to_string()]).unwrap();
        let mut names: Vec<_> = v.iter().map(|x| x.1.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["BaiTap/de.txt", "BaiTap/hinh/a.png", "le.txt"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rel_paths_stay_inside() {
        assert_eq!(safe_rel("../../etc/passwd"), PathBuf::from("etc").join("passwd"));
        assert_eq!(safe_rel("/abs/x.txt"), PathBuf::from("abs").join("x.txt"));
        assert_eq!(safe_rel("a\\b.py"), PathBuf::from("a").join("b.py"));
        assert_eq!(safe_rel(".."), PathBuf::from("file"));
    }
}
