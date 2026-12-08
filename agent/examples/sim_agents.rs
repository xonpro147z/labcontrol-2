//! Công cụ kiểm thử tải: giả lập N máy học sinh trong một tiến trình, nói đúng giao thức thật.
//!
//!   cargo run --release --example sim_agents -- <địa chỉ giáo viên:cổng> <số máy> <mật khẩu phòng> [phòng] [flap_giây]
//!
//! Mỗi máy: ghép bằng mật khẩu phòng (lần đầu), sau đó nối lại bằng chế độ "key"; trả lời trạng thái,
//! ảnh thu nhỏ, sức khỏe, Ping, Exec, thu bài, trắc nghiệm; nhận file và tính SHA-256.
//! flap_giây > 0: mỗi kết nối tự ngắt sau flap..2*flap giây (giả lập mạng chập chờn).
//! Thống kê in ra stdout mỗi 10 giây; mỗi file nhận xong in dòng "FILE <máy> <tên> <byte> <sha256>".
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use lc_core::proto::{self, AgentInfo, Ctrl, Health, Status, K_CTRL, K_FILE, K_THUMB, K_TILES};
use lc_core::{auth, img, pair, tls, PROTO_VERSION};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

#[derive(Default)]
struct Stats {
    online: AtomicU64,
    connects: AtomicU64,
    drops: AtomicU64,
    ctrl: AtomicU64,
    thumbs: AtomicU64,
    tiles: AtomicU64,
    tile_bytes: AtomicU64,
    file_bytes: AtomicU64,
    files_ok: AtomicU64,
    files_bad: AtomicU64,
}

fn rnd(max: u64) -> u64 {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos() as u64;
    (n.wrapping_mul(6364136223846793005) >> 33) % max.max(1)
}

#[tokio::main]
async fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        bail!("cách dùng: sim_agents <giáo viên:cổng> <số máy> <mật khẩu> [phòng] [flap_giây]");
    }
    let addr: std::net::SocketAddr = a[1].parse()?;
    let n: usize = a[2].parse()?;
    let pw = a[3].clone();
    let room = a.get(4).cloned().unwrap_or_default();
    let flap: u64 = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(0);

    // ảnh thu nhỏ dựng sẵn (320x180, có sọc để JPEG không quá nhỏ)
    let (w, h) = (320u32, 180u32);
    let px: Vec<u8> = (0..w * h).flat_map(|i| { let v = ((i % w) * 255 / w) as u8; [v, 255 - v, (i / w) as u8, 255] }).collect();
    let thumb = Arc::new(img::jpeg_raw(w, h, &px, 60)?);

    let st = Arc::new(Stats::default());
    for i in 0..n {
        let (st, pw, room, thumb) = (st.clone(), pw.clone(), room.clone(), thumb.clone());
        tokio::spawn(async move {
            let id = format!("sim{i:03}");
            let mut paired = false;
            loop {
                let t0 = Instant::now();
                let r = run(addr, &id, &room, &pw, &mut paired, &st, &thumb, flap).await;
                if let Err(e) = &r {
                    if t0.elapsed() > Duration::from_secs(3) {
                        eprintln!("{id}: {e:#}");
                    }
                }
                tokio::time::sleep(Duration::from_millis(500 + rnd(1500))).await;
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let t0 = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        println!("STAT t={}s online={} connects={} drops={} ctrl={} thumbs={} tiles={} tileMB={:.1} fileMB={:.1} files_ok={} files_bad={}",
                 t0.elapsed().as_secs(), st.online.load(Relaxed), st.connects.load(Relaxed), st.drops.load(Relaxed),
                 st.ctrl.load(Relaxed), st.thumbs.load(Relaxed), st.tiles.load(Relaxed),
                 st.tile_bytes.load(Relaxed) as f64 / 1e6, st.file_bytes.load(Relaxed) as f64 / 1e6,
                 st.files_ok.load(Relaxed), st.files_bad.load(Relaxed));
    }
}

async fn next<R: tokio::io::AsyncRead + Unpin>(rd: &mut R) -> Result<Ctrl> {
    let (k, d) = tokio::time::timeout(Duration::from_secs(20), proto::read_frame(rd)).await.map_err(|_| anyhow!("hết giờ"))??;
    if k != K_CTRL {
        bail!("gói lạ khi bắt tay");
    }
    proto::parse_ctrl(&d)
}

#[allow(clippy::too_many_arguments)]
async fn run(addr: std::net::SocketAddr, id: &str, room: &str, pw: &str, paired: &mut bool, st: &Arc<Stats>,
             thumb: &Arc<Vec<u8>>, flap: u64) -> Result<()> {
    let tcp = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr)).await??;
    tcp.set_nodelay(true)?;
    let (cc, seen) = tls::client_config();
    let name = tokio_rustls::rustls::pki_types::ServerName::try_from("labcontrol-teacher")?.to_owned();
    let s = tokio_rustls::TlsConnector::from(cc).connect(name, tcp).await?;
    let fp = seen.lock().unwrap().clone().ok_or_else(|| anyhow!("không có chứng chỉ"))?;
    let (mut rd, mut wr) = tokio::io::split(s);

    let Ctrl::TeacherHello { proto: p, teacher, .. } = next(&mut rd).await? else { bail!("không phải TeacherHello") };
    if p != PROTO_VERSION {
        bail!("giao thức {p}");
    }
    let nonce = auth::random_nonce();
    let info = AgentInfo { id: id.into(), name: id.to_uppercase(), os: "Sim".into(), user: "hs".into(), version: env!("CARGO_PKG_VERSION").into(),
                           room: room.into(), screen_w: 1920, screen_h: 1080, platform: "linux".into(), macs: vec![] };
    let mode = if *paired { "key" } else { "pair" };
    proto::write_ctrl(&mut wr, &Ctrl::AgentHello { info, nonce: nonce.clone(), mode: mode.into() }).await?;
    match next(&mut rd).await? {
        Ctrl::Auth { sig } if auth::verify(std::slice::from_ref(&teacher), &teacher, &sig, &nonce, &fp) => {}
        _ => bail!("chữ ký sai"),
    }
    if !*paired {
        let (pp, msg) = pair::start(pw);
        proto::write_ctrl(&mut wr, &Ctrl::PairStart { msg }).await?;
        let Ctrl::PairReply { msg: peer, confirm } = next(&mut rd).await? else { bail!("không có PairReply") };
        let key = pp.finish(&peer)?;
        if !pair::check(&key, "teacher", &fp, &teacher, &confirm) {
            bail!("sai mật khẩu");
        }
        proto::write_ctrl(&mut wr, &Ctrl::PairConfirm { confirm: pair::confirm(&key, "agent", &fp, &teacher) }).await?;
    }
    let Ctrl::AuthOk = next(&mut rd).await? else { bail!("không có AuthOk") };
    *paired = true;
    st.connects.fetch_add(1, Relaxed);
    st.online.fetch_add(1, Relaxed);

    // một luồng ghi duy nhất, như Agent thật
    let (tx, mut rx) = mpsc::channel::<(u8, Vec<u8>)>(64);
    let writer = tokio::spawn(async move {
        while let Some((k, d)) = rx.recv().await {
            if proto::write_frame(&mut wr, k, &d).await.is_err() {
                break;
            }
        }
    });
    let ctl = |c: &Ctrl| (K_CTRL, proto::ctrl_bytes(c));
    let deadline = (flap > 0).then(|| Instant::now() + Duration::from_secs(flap + rnd(flap)));
    let mut files: HashMap<u64, (String, u64, u64, Sha256)> = HashMap::new();

    let res: Result<()> = async {
        loop {
            if deadline.is_some_and(|d| Instant::now() > d) {
                bail!("flap");
            }
            let (k, d) = tokio::time::timeout(Duration::from_secs(60), proto::read_frame(&mut rd)).await.map_err(|_| anyhow!("im lặng"))??;
            match k {
                K_TILES => {
                    st.tiles.fetch_add(1, Relaxed);
                    st.tile_bytes.fetch_add(d.len() as u64, Relaxed);
                }
                K_FILE if d.len() >= 8 => {
                    let fid = u64::from_be_bytes(d[..8].try_into().unwrap());
                    if let Some(f) = files.get_mut(&fid) {
                        f.2 += (d.len() - 8) as u64;
                        f.3.update(&d[8..]);
                        st.file_bytes.fetch_add((d.len() - 8) as u64, Relaxed);
                    }
                }
                K_CTRL => {
                    st.ctrl.fetch_add(1, Relaxed);
                    let Ok(c) = proto::parse_ctrl(&d) else { continue };
                    match c {
                        Ctrl::Ping => tx.send(ctl(&Ctrl::Pong)).await?,
                        Ctrl::GetStatus => tx.send(ctl(&Ctrl::Status { status: Status { user: "hs".into(), app: "sim".into(), helper: true, ..Default::default() } })).await?,
                        Ctrl::GetThumb { .. } => {
                            st.thumbs.fetch_add(1, Relaxed);
                            let _ = tx.try_send((K_THUMB, thumb.to_vec()));
                        }
                        Ctrl::GetHealth => tx.send(ctl(&Ctrl::Health { health: Health { cpu: "Sim CPU".into(), cores: 4, ram_total: 4 << 30, ram_used: 2 << 30,
                                                                                         disk_total: 100 << 30, disk_free: 50 << 30, ..Default::default() } })).await?,
                        Ctrl::GetSoftware => tx.send(ctl(&Ctrl::Software { items: vec![] })).await?,
                        Ctrl::Exec { id: eid, .. } => tx.send(ctl(&Ctrl::ExecResult { id: eid, ok: true, code: 0, output: format!("{id} ok") })).await?,
                        Ctrl::Collect { task, .. } => tx.send(ctl(&Ctrl::CollectEnd { task, files: 0, error: String::new() })).await?,
                        Ctrl::QuizStart { quiz } => {
                            let ans = vec![0; quiz.questions.len()];
                            tx.send(ctl(&Ctrl::QuizAnswer { id: quiz.id, answers: ans, user: id.into(), done: true })).await?;
                        }
                        Ctrl::FileBegin { id: fid, name, size } => { files.insert(fid, (name, size, 0, Sha256::new())); }
                        Ctrl::FileEnd { id: fid } => {
                            if let Some((name, size, got, h)) = files.remove(&fid) {
                                let ok = got == size;
                                let sha = format!("{:x}", h.finalize());
                                println!("FILE {id} {name} {got}/{size} {sha}");
                                if ok { st.files_ok.fetch_add(1, Relaxed) } else { st.files_bad.fetch_add(1, Relaxed) };
                                tx.send(ctl(&Ctrl::FileDone { id: fid, ok, path: format!("/sim/{name}"),
                                                             error: if ok { String::new() } else { "thiếu dữ liệu".into() } })).await?;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    .await;
    st.online.fetch_sub(1, Relaxed);
    st.drops.fetch_add(1, Relaxed);
    writer.abort();
    res
}
