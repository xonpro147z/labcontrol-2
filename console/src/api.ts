import { tr } from "./i18n";
/** Cầu nối tới phần Rust của Console (Tauri). */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useSyncExternalStore } from "react";

export interface AgentInfo {
  id: string; name: string; os: string; user: string; version: string; room: string; screen_w: number; screen_h: number; platform?: string;
}
export interface Status {
  user: string; app: string; title: string; locked: boolean; showing: boolean; viewed: boolean;
  exam: boolean; web_blocked: boolean; tools_blocked: boolean; helper: boolean; muted?: boolean;
  /** đóng băng tài khoản: "" | "on" | "snapshot" (chờ khởi động lại) */
  freeze?: string;
}
export interface Student {
  id: string; addr: string; info: AgentInfo; state: "online" | "offline"; status: Status | null;
  seat: [number, number] | null; label: string;
  /** đã biết địa chỉ MAC: mở máy từ xa được */
  wol?: boolean;
  health?: Health | null;
  /** lần mất kết nối gần nhất (ms) và lý do: "timeout" | "closed" | lỗi khác */
  last_off?: number;
  off_reason?: string;
}
export interface Health {
  cpu: string; cores: number; ram_total: number; ram_used: number; disk_total: number; disk_free: number;
  boot_time: number; last_exit: string; last_exit_at: number; at: number;
}
export interface Software { name: string; version: string }
export interface Pending { id: string; name: string; user: string; ip: string; reason: string; at: number }
export interface Settings {
  teacher_name: string; room: string; room_password: string; accept_new: boolean;
  thumb_seconds: number; thumb_width: number; show_fps: number; show_quality: number;
  web_list: string[]; app_list: string[]; run_list: string[]; allow_list: string[]; dark: boolean; glass: boolean; seat_cols: number; view_notice?: boolean;
  lang: string; theme_mode: string; accent: string; wallpaper: string; glass_level: number; font_scale: number; radius: string;
}
export interface Policy { block_web: string[]; block_tools: boolean; block_apps: string[]; exam: boolean; mute?: boolean; allow_web?: string[] }
export const NO_POLICY: Policy = { block_web: [], block_tools: false, block_apps: [], exam: false, mute: false, allow_web: [] };
export interface Task { id: string; title: string; text: string; created: number; collected: Record<string, number> }
export interface QuizQuestion { q: string; options: string[]; answer?: number | null; image?: string }
export interface Quiz { id: string; title: string; minutes: number; questions: QuizQuestion[]; shuffle_q?: boolean; shuffle_a?: boolean }
export interface QuizResult { answers: number[]; done: boolean; correct: number; user: string; name: string }
export interface QuizRun { quiz: Quiz; started: number; running: boolean; results: Record<string, QuizResult> }

export type Ctrl =
  | { t: "lock"; message: string } | { t: "unlock" } | { t: "message"; text: string } | { t: "open_url"; url: string }
  | { t: "power"; action: "shutdown" | "restart" | "logoff" } | { t: "close_app"; name: string } | { t: "run_app"; cmd: string }
  | { t: "stream_start"; width: number; fps: number; quality: number } | { t: "stream_stop" };

export type InputEv =
  | { t: "mouse_move"; x: number; y: number } | { t: "mouse_button"; button: string; down: boolean }
  | { t: "wheel"; dx: number; dy: number } | { t: "key"; key: string; code: string; down: boolean } | { t: "text"; text: string };

export interface SendBatch { batch: number; files: number; machines: number; total: number; bytes: number }
export interface Transfer extends SendBatch { label: string; done: number; failed: number; errors: { student: string; name: string; error: string }[]; started: number }
export interface UpdateInfo { version: string; url: string; notes: string; newer: boolean }

interface AppState {
  teacher_code: string; settings: Settings; students: Student[]; pending: Pending[]; showing: boolean; policy: Policy; overrides: Record<string, Policy>;
  tasks: Task[]; quiz: QuizRun | null; listen_error: string; out_dir: string; addresses: string[]; version: string;
  update: UpdateInfo | null; bundled: string[];
}

export const api = {
  getState: () => invoke<AppState>("get_state"),
  setSettings: (settings: Settings) => invoke("set_settings", { settings }),
  pushPassword: () => invoke<number>("push_password"),
  remove: (id: string) => invoke("remove_student", { id }),
  dismissPending: (id: string) => invoke("dismiss_pending", { id }),
  setSeat: (id: string, seat: [number, number] | null) => invoke("set_seat", { id, seat }),
  autoSeats: (cols: number) => invoke("auto_seats", { cols }),
  setLabel: (id: string, label: string) => invoke("set_label", { id, label }),
  setThumbs: (on: boolean) => invoke("set_thumbs", { on }),
  wake: (ids: string[]) => invoke<number>("wake", { ids }),
  exec: (ids: string[], cmd: string, admin: boolean) => invoke<number>("exec", { ids, cmd, admin }),
  install: (ids: string[], path: string, tpl: string) => invoke<number>("install", { ids, path, tpl }),
  freeze: (ids: string[], on: boolean) => invoke<number>("freeze", { ids, on }),
  send: (ids: string[], msg: Ctrl) => invoke<number>("send_ctrl", { ids, msg }),
  input: (id: string, ev: InputEv) => invoke("input", { id, ev }),
  setPolicy: (policy: Policy, ids: string[] | null = null) => invoke<number>("set_policy", { policy, ids }),
  clearOverride: (ids: string[]) => invoke<number>("clear_override", { ids }),
  sendFiles: async (ids: string[], paths: string[]) => {
    const b = await invoke<SendBatch>("send_files", { ids, paths });
    const label = paths.length === 1 ? paths[0].split(/[\\/]/).pop()! : tr("{0} mục", paths.length);
    set({ transfers: [...snap.transfers, { ...b, label, done: 0, failed: 0, errors: [], started: Date.now() }] });
    const early = earlyDone.get(b.batch) ?? [];
    earlyDone.delete(b.batch);
    early.forEach((p) => applyDone(snap.transfers.length - 1, p));
    return b;
  },
  startShow: (ids: string[], fullscreen: boolean) => invoke("start_show", { ids, fullscreen }),
  startRelay: (source: string, ids: string[], fullscreen: boolean) => invoke("start_relay", { source, ids, fullscreen }),
  getSoftware: (id: string) => invoke<number>("get_software", { id }),
  refreshHealth: () => invoke<number>("refresh_health"),
  uninstall: (ids: string[], name: string) => invoke<number>("uninstall", { ids, name }),
  stopShow: () => invoke("stop_show"),
  assign: (ids: string[], title: string, text: string) => invoke<Task>("assign", { ids, title, text }),
  collect: (ids: string[], task: string) => invoke<number>("collect", { ids, task }),
  deleteTask: (task: string) => invoke("delete_task", { task }),
  openTaskDir: (task: string) => invoke("open_task_dir", { task }),
  quizStart: (ids: string[], quiz: Quiz) => invoke<number>("quiz_start", { ids, quiz }),
  quizStop: () => invoke("quiz_stop"),
  openQuizCsv: () => invoke("open_quiz_csv"),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  pushUpdate: (ids: string[], file: string | null) => invoke<number>("push_update", { ids, file }),
  openRelease: (url: string) => invoke("open_release", { url }),
  openFeedbackMail: (subject: string, body: string) => invoke("open_feedback_mail", { subject, body }),
};

// ------------------------------------------------------------------ kho dữ liệu dùng chung
export interface LogItem { t: number; text: string; kind: "info" | "warn" }
interface Snap {
  students: Map<string, Student>;
  thumbs: Map<string, string>;
  pending: Pending[];
  showing: boolean;
  policy: Policy;
  overrides: Record<string, Policy>;
  tasks: Task[];
  quiz: QuizRun | null;
  teacherCode: string;
  settings: Settings | null;
  listenError: string;
  outDir: string;
  addresses: string[];
  version: string;
  update: UpdateInfo | null;
  bundled: string[];
  log: LogItem[];
  transfers: Transfer[];
  /** task -> student -> {files, done, error} */
  collects: Record<string, Record<string, { files: number; done: boolean; error?: string }>>;
  v: number;
}

let snap: Snap = {
  students: new Map(), thumbs: new Map(), pending: [], showing: false, policy: NO_POLICY, overrides: {}, tasks: [], quiz: null,
  teacherCode: "", settings: null, listenError: "", outDir: "", addresses: [], version: "", update: null, bundled: [], log: [], transfers: [], collects: {}, v: 0,
};
const subs = new Set<() => void>();
function set(p: Partial<Snap>) {
  snap = { ...snap, ...p, v: snap.v + 1 };
  subs.forEach((f) => f());
}
export function useStore() {
  return useSyncExternalStore((f) => { subs.add(f); return () => { subs.delete(f); }; }, () => snap);
}
export function getStore() { return snap; }

export function log(text: string, kind: "info" | "warn" = "info") {
  set({ log: [{ t: Date.now(), text, kind }, ...snap.log].slice(0, 500) });
}

type FrameListener = (id: string, url: string) => void;
const frameListeners = new Set<FrameListener>();
export function onFrame(f: FrameListener) { frameListeners.add(f); return () => { frameListeners.delete(f); }; }

const softwareListeners = new Set<(id: string, items: Software[]) => void>();
export function onSoftware(f: (id: string, items: Software[]) => void) { softwareListeners.add(f); return () => { softwareListeners.delete(f); }; }

export interface ExecResult { id: number; student: string; ok: boolean; code: number; output: string }
const execListeners = new Set<(r: ExecResult) => void>();
/** Kết quả đã nhận theo lượt chạy: lệnh nhanh có thể xong trước khi cửa sổ kết quả kịp mở */
const execSeen = new Map<number, { at: number; list: ExecResult[] }>();
const EXEC_KEEP = 50, EXEC_TTL = 30 * 60_000;
export function execResults(id: number) { return execSeen.get(id)?.list ?? []; }
export function onExecResult(f: (r: ExecResult) => void) { execListeners.add(f); return () => { execListeners.delete(f); }; }

export function dismissTransfer(batch: number) {
  set({ transfers: snap.transfers.filter((t) => t.batch !== batch) });
}

export const notices = new Set<(t: string) => void>();
export const infos = new Set<(t: string) => void>();

let listening = false;
/** Đăng ký sự kiện (một lần) rồi tải trạng thái. Lỗi thì gỡ sự kiện đã đăng ký và ném lỗi để giao diện cho thử lại. */
export async function startStore() {
  if (listening) return reload();
  const uns: (() => void)[] = [];
  const on = async <T,>(ev: string, f: (e: { payload: T }) => void) => { uns.push(await listen<T>(ev, f)); };
  try {
    await registerAll(on);
    listening = true;
  } catch (e) { uns.forEach((u) => u()); throw e; }
  await reload();
}

type FileDone = { batch: number; student: string; name: string; ok: boolean; error: string };
const earlyDone = new Map<number, FileDone[]>();
function applyDone(i: number, p: FileDone) {
    const t = { ...snap.transfers[i] };
    if (p.ok) t.done++;
    else {
      t.failed++;
      const who = snap.students.get(p.student)?.info.name ?? p.student;
      t.errors = [...t.errors, { student: who, name: p.name, error: p.error }].slice(-50);
      log(tr("Gửi {0} tới {1} thất bại: {2}", p.name, who, p.error), "warn");
    }
    const list = [...snap.transfers]; list[i] = t;
    if (t.done + t.failed >= t.total) log(tr("Đã gửi “{0}” tới {1} máy: {2}/{3} file thành công", t.label, t.machines, t.done, t.total));
    set({ transfers: list });
}

async function registerAll(on: <T>(ev: string, f: (e: { payload: T }) => void) => Promise<void>) {
  await on<Student>("student", (e) => {
    const m = new Map(snap.students);
    const old = m.get(e.payload.id);
    if (old && old.state !== e.payload.state) log(`${e.payload.info.name} ${e.payload.state === "online" ? tr("đã vào lớp") : tr("đã thoát")}`);
    m.set(e.payload.id, e.payload); set({ students: m });
  });
  await on<string>("student_removed", (e) => {
    const m = new Map(snap.students); m.delete(e.payload);
    const t = new Map(snap.thumbs); t.delete(e.payload);
    set({ students: m, thumbs: t });
  });
  let thumbBatch: Map<string, string> | null = null;
  await on<{ id: string; jpeg: string }>("thumb", (e) => {
    if (!thumbBatch) {
      thumbBatch = new Map();
      setTimeout(() => { const t = new Map(snap.thumbs); thumbBatch!.forEach((v, k) => t.set(k, v)); thumbBatch = null; set({ thumbs: t }); }, 200);
    }
    thumbBatch.set(e.payload.id, `data:image/jpeg;base64,${e.payload.jpeg}`);
  });
  await on<{ id: string; status: Status }>("status", (e) => {
    const s = snap.students.get(e.payload.id);
    if (!s) return;
    const m = new Map(snap.students); m.set(s.id, { ...s, status: e.payload.status }); set({ students: m });
  });
  await on<{ id: string; jpeg: string }>("frame", (e) => {
    const url = `data:image/jpeg;base64,${e.payload.jpeg}`;
    frameListeners.forEach((f) => f(e.payload.id, url));
  });
  await on<{ batch: number; student: string; name: string; ok: boolean; error: string }>("file_done", (e) => {
    const p = e.payload;
    const i = snap.transfers.findIndex((t) => t.batch === p.batch);
    if (i < 0) { earlyDone.set(p.batch, [...(earlyDone.get(p.batch) ?? []), p]); return; } // lượt gửi chưa kịp ghi
    applyDone(i, p);
  });
  await on<{ id: string; items: Software[] }>("software", (e) => softwareListeners.forEach((f) => f(e.payload.id, e.payload.items)));
  await on<ExecResult>("exec_result", (e) => {
    const r = e.payload;
    if (!r.ok) log(`${snap.students.get(r.student)?.info.name ?? r.student}: ${tr("lệnh lỗi (mã {0})", r.code)} ${r.output.slice(-200)}`, "warn");
    const now = Date.now();
    execSeen.set(r.id, { at: now, list: [...(execSeen.get(r.id)?.list ?? []), r].slice(-500) });
    for (const [k, v] of execSeen) if (now - v.at > EXEC_TTL) execSeen.delete(k);
    while (execSeen.size > EXEC_KEEP) execSeen.delete(execSeen.keys().next().value!);
    execListeners.forEach((f) => f(r));
  });
  await on<string>("notice", (e) => { log(e.payload, "warn"); notices.forEach((f) => f(e.payload)); });
  await on<boolean>("show", (e) => set({ showing: e.payload }));
  await on<string>("info", (e) => { log(e.payload); infos.forEach((f) => f(e.payload)); });
  await on<UpdateInfo>("update", (e) => set({ update: e.payload }));
  await on<Pending[]>("pending", (e) => set({ pending: e.payload }));
  await on<{ policy: Policy; overrides: Record<string, Policy> }>("policy", (e) => set({ policy: e.payload.policy, overrides: e.payload.overrides }));
  await on<Task[]>("tasks", (e) => set({ tasks: e.payload }));
  await on<QuizRun>("quiz", (e) => set({ quiz: e.payload }));
  await on<{ task: string; student: string; name: string; done: boolean; files: number; error?: string }>("collect", (e) => {
    const p = e.payload;
    const c = { ...snap.collects, [p.task]: { ...(snap.collects[p.task] || {}), [p.student]: { files: p.files, done: p.done, error: p.error } } };
    if (p.done) log(p.error ? tr("{0}: không nộp được bài ({1})", p.name, p.error) : tr("{0} đã nộp {1} file", p.name, p.files), p.error ? "warn" : "info");
    set({ collects: c });
  });
}

export async function reload() {
  const s = await api.getState();
  set({
    students: new Map(s.students.map((x) => [x.id, x])), pending: s.pending, showing: s.showing, policy: s.policy, overrides: s.overrides ?? {},
    tasks: s.tasks, quiz: s.quiz, teacherCode: s.teacher_code, settings: s.settings, listenError: s.listen_error,
    outDir: s.out_dir, addresses: s.addresses, version: s.version, update: s.update, bundled: s.bundled,
  });
}

export function setSettingsLocal(s: Settings) { set({ settings: s }); }

export function clearCollect(task: string) {
  const c = { ...snap.collects };
  delete c[task];
  set({ collects: c });
}

/** Bản LabControl trên máy học sinh có mới bằng `min` không ("3.6.0") */
export function atLeast(v: string, min: string) {
  const p = (x: string) => x.split(/[.-]/).map((n) => parseInt(n) || 0);
  const [a, b] = [p(v || "0"), p(min)];
  for (let i = 0; i < 3; i++) if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  return true;
}

export function displayName(s: Student) {
  return s.label || s.info.name;
}
