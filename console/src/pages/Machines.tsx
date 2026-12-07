import { tr } from "../i18n";
import { memo, useCallback, useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, CheckCircle2, PackageMinus, PackagePlus, RefreshCw, Search, Server, Terminal } from "lucide-react";
import { api, atLeast, displayName, onSoftware, useStore, type Health, type Software, type Student } from "../api";
import { Empty, Modal, dateTime, errText, toast } from "../components/ui";
import { ExecDialog, ExecResults, InstallDialog } from "./Classroom";

const GB = 1024 ** 3;
const gb = (b: number) => `${(b / GB).toFixed(b < 10 * GB ? 1 : 0)} GB`;

type Diag = { level: "err" | "warn" | "ok"; text: string };

/** Cảnh báo tình trạng máy, và lý do có thể khiến máy ngoại tuyến */
export function diagnose(s: Student): Diag[] {
  const h = s.health;
  const out: Diag[] = [];
  const on = s.state === "online";
  if (!on && s.last_off) {
    const when = dateTime(s.last_off);
    if (s.off_reason === "timeout") out.push({ level: "err", text: tr("Mất kết nối lúc {0}: máy ngừng phản hồi (treo máy, mất mạng hoặc mất điện).", when) });
    else if (s.off_reason === "closed") out.push({ level: "warn", text: tr("Ngắt kết nối lúc {0}: máy tắt, khởi động lại, đăng xuất hoặc LabControl bị tắt.", when) });
    else if (s.off_reason) out.push({ level: "err", text: tr("Mất kết nối lúc {0}: {1}", when, s.off_reason) });
  }
  if (h) {
    if (h.disk_total > 0 && (h.disk_free < 2 * GB || h.disk_free / h.disk_total < 0.05))
      out.push({ level: "err", text: tr("Ổ đĩa hệ thống gần đầy: còn {0} / {1}. Máy dễ treo, chậm, không lưu được bài.", gb(h.disk_free), gb(h.disk_total)) });
    else if (h.disk_total > 0 && h.disk_free / h.disk_total < 0.12)
      out.push({ level: "warn", text: tr("Ổ đĩa hệ thống còn ít: {0} / {1}.", gb(h.disk_free), gb(h.disk_total)) });
    if (h.ram_total > 0 && h.ram_used / h.ram_total > 0.9)
      out.push({ level: "warn", text: tr("RAM gần hết ({0}%): máy chạy chậm, dễ treo.", Math.round((h.ram_used / h.ram_total) * 100)) });
    if (h.last_exit === "crash")
      out.push({ level: "warn", text: tr("LabControl trên máy bị tắt bất thường lúc {0} (ứng dụng bị crash hoặc bị tắt bằng Task Manager).", dateTime(h.last_exit_at * 1000)) });
    if (h.last_exit === "power")
      out.push({ level: "warn", text: tr("Máy bị tắt hoặc khởi động lại đột ngột khoảng {0} (mất điện, giữ nút nguồn, hoặc treo phải bật lại).", dateTime(h.last_exit_at * 1000)) });
    const days = (Date.now() / 1000 - h.boot_time) / 86400;
    if (on && days > 7) out.push({ level: "warn", text: tr("Máy chạy liên tục {0} ngày chưa khởi động lại.", Math.floor(days)) });
  } else if (on) {
    out.push({ level: "warn", text: tr("Máy chưa báo cấu hình (cần cập nhật máy học sinh lên bản mới).") });
  }
  return out;
}

function Bar({ used, total }: { used: number; total: number }) {
  if (!total) return <span className="faint">—</span>;
  const p = Math.min(100, (used / total) * 100);
  return <div className="col" style={{ gap: 3, minWidth: 110 }}>
    <span className="small">{gb(used)} / {gb(total)}</span>
    <div className="prog"><i style={{ width: `${p}%`, background: p > 90 ? "var(--err, #dc2626)" : p > 80 ? "var(--warn, #d97706)" : undefined }} /></div>
  </div>;
}

export function MachinesPage() {
  const st = useStore();
  const all = useMemo(() => [...st.students.values()].sort((a, b) => displayName(a).localeCompare(displayName(b), "vi", { numeric: true })), [st.students]);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [q, setQ] = useState("");
  const [detail, setDetail] = useState<Student | null>(null);
  const [dlg, setDlg] = useState<null | { k: "exec" } | { k: "install"; path: string } | { k: "uninstall" } | { k: "results"; id: number; label: string; ids: string[]; min?: string }>(null);

  const list = all.filter((s) => !q.trim() || [displayName(s), s.info.name, s.info.os, s.health?.cpu, s.addr].some((x) => (x || "").toLowerCase().includes(q.toLowerCase())));
  const online = all.filter((s) => s.state === "online");
  const chosen = online.filter((s) => sel.has(s.id));
  const targets = (chosen.length ? chosen : online).map((s) => s.id);
  const note = chosen.length ? tr("Áp dụng cho {0} máy đã chọn", chosen.length) : tr("Áp dụng cho cả lớp ({0} máy)", online.length);
  const outdated = (chosen.length ? chosen : online).filter((s) => s.info.version && s.info.version !== st.version);
  const problems = all.filter((s) => diagnose(s).some((d) => d.level === "err")).length;

  const run = async (label: string, ids: string[], f: () => Promise<number>, min?: string) => {
    try { const id = await f(); setDlg({ k: "results", id, label, ids, min }); } catch (e) { toast(errText(e), "error"); }
  };
  const needOnline = () => { if (!targets.length) { toast(tr("Chưa có máy học sinh nào trực tuyến"), "error"); return false; } return true; };
  const toggle = useCallback((id: string) => setSel((x) => { const n = new Set(x); if (n.has(id)) n.delete(id); else n.add(id); return n; }), []);

  return <>
    <div className="head"><div className="title"><h1>{tr("Quản lý máy")}<small>{online.length}/{all.length}{" "}{tr("trực tuyến")}
      {problems > 0 && <> · <span className="err">{tr("{0} máy có vấn đề", problems)}</span></>}</small></h1></div></div>
    <div className="page">
      <div className="mtools">
        <button className="btn primary" disabled={!outdated.length} onClick={async () => {
          try { const n = await api.pushUpdate(outdated.map((s) => s.id), null); toast(tr("Đang gửi bản cập nhật tới {0} máy", n)); } catch (e) { toast(errText(e), "error"); }
        }}><RefreshCw size={15} />{outdated.length ? tr("Cập nhật LabControl ({0} máy bản cũ)", outdated.length) : tr("LabControl đã là bản mới")}</button>
        <button className="btn" onClick={async () => {
          if (!needOnline()) return;
          const f = await open({ multiple: false, title: tr("Chọn file cài đặt (.exe, .msi cho Windows; .deb, .sh cho Linux)") });
          if (f) setDlg({ k: "install", path: String(f) });
        }}><PackagePlus size={15} />{tr("Cài phần mềm…")}</button>
        <button className="btn" onClick={() => needOnline() && setDlg({ k: "uninstall" })}><PackageMinus size={15} />{tr("Gỡ phần mềm…")}</button>
        <button className="btn" onClick={() => needOnline() && setDlg({ k: "exec" })}><Terminal size={15} />{tr("Chạy lệnh…")}</button>
        <button className="btn" onClick={() => { api.refreshHealth(); toast(tr("Đang lấy lại thông tin các máy")); }}><RefreshCw size={15} />{tr("Làm mới")}</button>
        <span className="small muted">{note}</span>
        <div className="search right"><Search size={15} /><input placeholder={tr("Tìm máy, CPU, hệ điều hành...")} value={q} onChange={(e) => setQ(e.target.value)} /></div>
      </div>
      {all.length === 0 ? <Empty icon={<Server size={22} />} title={tr("Chưa có máy học sinh nào")} /> :
        <table className="table">
          <thead><tr>
            <th style={{ width: 34 }}><input type="checkbox" className="check" checked={list.length > 0 && list.every((s) => sel.has(s.id))}
              onChange={(e) => setSel(e.target.checked ? new Set(list.map((s) => s.id)) : new Set())} /></th>
            <th>{tr("Máy")}</th><th>{tr("Trạng thái")}</th><th>{tr("Cấu hình")}</th><th>RAM</th><th>{tr("Ổ đĩa")}</th><th>{tr("Phiên bản")}</th><th>{tr("Cảnh báo")}</th>
          </tr></thead>
          <tbody>{list.map((s) => <Row key={s.id} s={s} sel={sel.has(s.id)} cur={st.version} onOpen={setDetail} onToggle={toggle} />)}</tbody>
        </table>}
    </div>
    {detail && <MachineDetail s={st.students.get(detail.id) ?? detail} others={chosen.map((x) => x.id)} onClose={() => setDetail(null)}
      onUninstall={(name, ids) => run(tr("Gỡ {0}", name), ids, () => api.uninstall(ids, name), "3.7.0")} />}
    {dlg?.k === "uninstall" && <UninstallDialog students={online.filter((s) => targets.includes(s.id))} note={note} onClose={() => setDlg(null)}
      onOk={(name, ids) => run(tr("Gỡ {0}", name), ids, () => api.uninstall(ids, name), "3.7.0")} />}
    {dlg?.k === "exec" && <ExecDialog note={note} oses={online.filter((s) => targets.includes(s.id)).map((s) => s.info.os)}
      onClose={() => setDlg(null)} onOk={(cmd, admin) => run(cmd, targets, () => api.exec(targets, cmd, admin))} />}
    {dlg?.k === "install" && <InstallDialog path={dlg.path} students={online.filter((s) => targets.includes(s.id))} onClose={() => setDlg(null)}
      onOk={(ids, tpl) => run(dlg.path.split(/[\\/]/).pop()!, ids, () => api.install(ids, dlg.path, tpl))} />}
    {dlg?.k === "results" && <ExecResults id={dlg.id} label={dlg.label} ids={dlg.ids} min={dlg.min} onClose={() => setDlg(null)} />}
  </>;
}

/** Gỡ phần mềm trên nhiều máy: gom danh sách phần mềm của các máy, chọn một phần mềm, gỡ trên mọi máy có nó */
function UninstallDialog({ students, note, onClose, onOk }: { students: Student[]; note: string; onClose: () => void; onOk: (name: string, ids: string[]) => void }) {
  const ok = students.filter((s) => atLeast(s.info.version, "3.7.0"));
  const old = students.length - ok.length;
  const [have, setHave] = useState<Record<string, Software[]>>({});
  const [q, setQ] = useState("");
  const [pick, setPick] = useState<string | null>(null);
  useEffect(() => {
    const off = onSoftware((id, items) => setHave((x) => ({ ...x, [id]: items })));
    ok.forEach((s) => api.getSoftware(s.id));
    return off;
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const got = Object.keys(have).length;
  // tên phần mềm -> các máy có nó
  const by = new Map<string, string[]>();
  for (const [id, items] of Object.entries(have)) for (const x of items) by.set(x.name, [...(by.get(x.name) ?? []), id]);
  const names = [...by.keys()].filter((n) => n.toLowerCase().includes(q.toLowerCase())).sort((a, b) => a.localeCompare(b));
  const ids = pick ? by.get(pick) ?? [] : [];
  return <Modal title={tr("Gỡ phần mềm trên máy học sinh")} onClose={onClose} wide footer={<>
    <span className="small muted" style={{ marginRight: "auto" }}>{note}</span>
    <button className="btn" onClick={onClose}>{tr("Hủy")}</button>
    <button className="btn solid-danger" disabled={!pick} onClick={() => { onOk(pick!, ids); }}><PackageMinus size={14} />
      {pick ? tr("Gỡ “{0}” trên {1} máy", pick, ids.length) : tr("Chọn phần mềm cần gỡ")}</button></>}>
    {old > 0 && <div className="err small">{tr("{0} máy dùng LabControl cũ hơn 3.7.0 chưa gỡ phần mềm từ xa được: hãy bấm Cập nhật cho các máy đó trước.", old)}</div>}
    <div className="row"><div className="search grow"><Search size={15} /><input placeholder={tr("Tìm phần mềm...")} value={q} onChange={(e) => setQ(e.target.value)} /></div>
      <span className="small muted">{got < ok.length ? <span className="row"><div className="spinner" />{tr("Đã nhận {0}/{1} máy", got, ok.length)}</span> : tr("{0} máy", got)}</span></div>
    <div className="soft-list" style={{ maxHeight: 380 }}>
      {names.length === 0 && got === ok.length && <span className="small muted">{tr("Không có phần mềm nào khớp.")}</span>}
      {names.map((n) => <label key={n} className={`row soft ${pick === n ? "sel" : ""}`} style={{ cursor: "pointer" }}>
        <input type="radio" name="soft" checked={pick === n} onChange={() => setPick(n)} />
        <span className="grow">{n}</span><span className="small faint">{tr("{0} máy", by.get(n)!.length)}</span></label>)}
    </div>
    <span className="hint">{tr("Phần mềm được gỡ im lặng bằng quyền quản trị. Một số bộ gỡ (.exe) không hỗ trợ gỡ im lặng: khi đó lệnh hết giờ sau 15 phút và cần gỡ bằng tay.")}</span>
  </Modal>;
}

const Row = memo(function Row({ s, sel, cur, onOpen, onToggle }: {
  s: Student; sel: boolean; cur: string; onOpen: (s: Student) => void; onToggle: (id: string) => void;
}) {
  const h = s.health; const d = diagnose(s); const on = s.state === "online";
  const worst = d.find((x) => x.level === "err") ?? d.find((x) => x.level === "warn");
  return <tr className={`click ${sel ? "sel" : ""}`} onClick={() => onOpen(s)}>
    <td onClick={(e) => e.stopPropagation()}><input type="checkbox" className="check" checked={sel} onChange={() => onToggle(s.id)} /></td>
    <td><b>{displayName(s)}</b><div className="small faint">{s.info.os}</div></td>
    <td><span className="row"><span className={`dot ${on ? "on" : ""}`} />{on ? tr("Trực tuyến") : tr("Ngoại tuyến")}</span>
      {on && h && <div className="small faint">{tr("bật từ {0}", dateTime(h.boot_time * 1000))}</div>}</td>
    <td className="small">{h ? <>{h.cpu || "—"}<div className="faint">{tr("{0} luồng", h.cores)}</div></> : "—"}</td>
    <td>{h ? <Bar used={h.ram_used} total={h.ram_total} /> : "—"}</td>
    <td>{h ? <Bar used={h.disk_total - h.disk_free} total={h.disk_total} /> : "—"}</td>
    <td className="small">{s.info.version || "—"}{s.info.version && s.info.version !== cur && <div className="warn-t">{tr("bản cũ")}</div>}</td>
    <td className="small">{worst ? <span className={`row ${worst.level === "err" ? "err" : "warn-t"}`} title={d.map((x) => x.text).join("\n")}>
      <AlertTriangle size={14} />{d.length > 1 ? tr("{0} vấn đề", d.length) : tr("1 vấn đề")}</span>
      : <span className="row ok-t"><CheckCircle2 size={14} />{tr("Ổn")}</span>}</td>
  </tr>;
});

function MachineDetail({ s, others, onClose, onUninstall }: {
  s: Student; others: string[]; onClose: () => void; onUninstall: (name: string, ids: string[]) => void;
}) {
  const h: Health | null | undefined = s.health;
  const on = s.state === "online";
  const [soft, setSoft] = useState<Software[] | null>(null);
  const [q, setQ] = useState("");
  const [confirm, setConfirm] = useState<string | null>(null);
  useEffect(() => onSoftware((id, items) => { if (id === s.id) setSoft(items); }), [s.id]);
  const d = diagnose(s);
  const ids = [...new Set([s.id, ...others])];
  return <Modal title={displayName(s)} onClose={onClose} wide footer={<button className="btn primary" onClick={onClose}>{tr("Đóng")}</button>}>
    <div className="col" style={{ gap: 6 }}>
      {d.length === 0 ? <div className="row ok-t"><CheckCircle2 size={16} />{tr("Không thấy vấn đề gì.")}</div>
        : d.map((x, i) => <div key={i} className={`row ${x.level === "err" ? "err" : "warn-t"}`} style={{ alignItems: "flex-start" }}><AlertTriangle size={16} style={{ flex: "none", marginTop: 2 }} />{x.text}</div>)}
    </div>
    <table className="table kv"><tbody>
      <tr><td>{tr("Hệ điều hành")}</td><td>{s.info.os || "—"}</td></tr>
      <tr><td>CPU</td><td>{h ? `${h.cpu || "—"} · ${tr("{0} luồng", h.cores)}` : "—"}</td></tr>
      <tr><td>RAM</td><td>{h ? `${gb(h.ram_total)} (${tr("đang dùng {0}", gb(h.ram_used))})` : "—"}</td></tr>
      <tr><td>{tr("Ổ đĩa hệ thống")}</td><td>{h ? `${gb(h.disk_total)} (${tr("còn trống {0}", gb(h.disk_free))})` : "—"}</td></tr>
      <tr><td>{tr("Màn hình")}</td><td>{s.info.screen_w ? `${s.info.screen_w} × ${s.info.screen_h}` : "—"}</td></tr>
      <tr><td>{tr("Địa chỉ IP")}</td><td>{s.addr || "—"}</td></tr>
      <tr><td>{tr("Máy bật lúc")}</td><td>{h ? dateTime(h.boot_time * 1000) : "—"}</td></tr>
      <tr><td>LabControl</td><td>{s.info.version || "—"}</td></tr>
      {h && <tr><td>{tr("Cập nhật thông tin")}</td><td>{dateTime(h.at * 1000)}</td></tr>}
    </tbody></table>
    <div className="field"><label>{tr("Phần mềm đã cài")}</label>
      {!on ? <span className="small muted">{tr("Máy đang ngoại tuyến.")}</span>
        : soft === null ? <button className="btn" style={{ alignSelf: "flex-start" }} onClick={() => { api.getSoftware(s.id); setSoft([]); }}>{tr("Xem danh sách phần mềm")}</button>
        : <>
          <div className="search"><Search size={15} /><input placeholder={tr("Tìm phần mềm...")} value={q} onChange={(e) => setQ(e.target.value)} /></div>
          <div className="soft-list">
            {soft.length === 0 ? <div className="row small muted"><div className="spinner" />{tr("Đang lấy danh sách...")}</div>
              : soft.filter((x) => x.name.toLowerCase().includes(q.toLowerCase())).map((x) => <div key={x.name} className="row soft">
                <span className="grow">{x.name}</span><span className="small faint">{x.version}</span>
                <button className="btn sm ghost" onClick={() => setConfirm(x.name)}><PackageMinus size={13} />{tr("Gỡ")}</button>
              </div>)}
          </div>
          <span className="hint">{tr("Gỡ bằng quyền quản trị (cần dịch vụ Helper). Linux chỉ liệt kê các gói được cài chủ động.")}</span>
        </>}
    </div>
    {confirm && <Modal title={tr("Gỡ “{0}”?", confirm)} onClose={() => setConfirm(null)} footer={<>
      <button className="btn" onClick={() => setConfirm(null)}>{tr("Hủy")}</button>
      {ids.length > 1 && <button className="btn" onClick={() => { onUninstall(confirm, [s.id]); setConfirm(null); onClose(); }}>{tr("Chỉ máy này")}</button>}
      <button className="btn solid-danger" onClick={() => { onUninstall(confirm, ids); setConfirm(null); onClose(); }}>
        {ids.length > 1 ? tr("Gỡ trên {0} máy (máy này + máy đang chọn)", ids.length) : tr("Gỡ")}</button></>}>
      <div className="small">{tr("Phần mềm được gỡ im lặng bằng quyền quản trị. Một số bộ gỡ (.exe) không hỗ trợ gỡ im lặng: khi đó lệnh hết giờ sau 15 phút và cần gỡ bằng tay.")}</div>
    </Modal>}
  </Modal>;
}
