"use strict";
const $ = (id) => document.getElementById(id);
const EVERY = 2000;
const LEVELS = ["volume", "brightness", "idle", "saver_day", "saver_night", "wake_word", "chime", "quiet_nightly", "saver_photos"];
const read = (input) => (input.type === "checkbox" ? input.checked : Number(input.value));
const held = new Set();          // đang kéo hoặc đang lưu: số liệu mới về không được giật lại
const saving = new Set();
let timer, asking = false;

function open(id) {
  for (const page of ["login", "status"]) $(page).hidden = page !== id;
}

function clock(s) {
  const two = (n) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60;
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${two(m)}:${two(s % 60)}`;
}

function lasted(s) {
  if (s < 3600) return `${Math.floor(s / 60)} phút`;
  if (s < 86400) return `${Math.floor(s / 3600)} giờ ${Math.floor(s / 60) % 60} phút`;
  return `${Math.floor(s / 86400)} ngày ${Math.floor(s / 3600) % 24} giờ`;
}

const size = (mb) => (mb >= 1024 ? `${(mb / 1024).toLocaleString("vi", { maximumFractionDigits: 1 })} GB` : `${mb} MB`);
const wave = (dbm) => (dbm >= -55 ? "mạnh" : dbm >= -65 ? "khá" : dbm >= -75 ? "vừa" : "yếu");

const LINK = {
  unknown: "Chưa kiểm tra", checking: "Đang kết nối", code: "Đang chờ nhập mã", ok: "Đã kết nối",
  refused: "Chưa mở được phiên", unreachable: "Không kết nối được",
};
const UPDATE = {
  off: "Chỉ cài bằng dây", none: "Không có bản mới", checking: "Đang hỏi server", downloading: "Đang tải",
  ready: "Có bản mới, chờ cài", unreachable: "Không hỏi được server", failed: "Tải bản mới hỏng",
};

function fill(id, rows) {
  $(id).replaceChildren(...rows.filter(Boolean).map(([name, value]) => {
    const row = document.createElement("div");
    const dt = document.createElement("dt"), dd = document.createElement("dd");
    dt.textContent = name;
    dd.textContent = value;
    row.append(dt, dd);
    return row;
  }));
}

function label(input) {
  const out = input.type === "range" && input.labels[0].querySelector("output");
  if (out) out.textContent = `${input.value}%`;
}

function showLevels(s) {
  for (const id of LEVELS) {
    if (held.has(id)) continue;
    const input = $(id);
    if (input.type === "checkbox") { input.checked = s[id]; continue; }
    if (id === "idle" && ![...input.options].some((o) => +o.value === s.idle)) input.add(new Option(`${s.idle} giây`, s.idle));
    if (input.type === "range") input.step = s[id] % 5 ? 1 : 5;      // trợ lý đặt được mức lẻ
    input.value = s[id];
    label(input);
  }
}

function show(s) {
  showLevels(s);
  if (s.album !== album) loadAlbum().catch(() => {});
  const now = [
    s.music && [s.music.paused ? "Nhạc, tạm dừng" : "Đang phát", [s.music.title, s.music.artist].filter(Boolean).join(" · ")],
    ...s.timers.map((t) => [t.name || "Hẹn giờ", t.paused ? `${clock(t.left)}, tạm dừng` : `còn ${clock(t.left)}`]),
    s.reminder && ["Nhắc tới", `${s.reminder.when}, ${s.reminder.text}`],
    s.weather && [s.weather.place, `${s.weather.temp}° ${s.weather.text}`],
  ].filter(Boolean);
  fill("now", now.length ? now : [["Không có gì đang chạy", ""]]);
  fill("network", [
    ["Wi-Fi", s.wifi ? s.wifi.ssid : "Chưa kết nối"],
    s.wifi && ["Sóng", `${wave(s.wifi.dbm)}, ${s.wifi.dbm} dBm`],
    ["Địa chỉ IP", s.ip || "Chưa có"],
    ["Server", s.server.address || "Chưa đặt"],
    s.server.address && ["Kết nối server", LINK[s.server.link]],
  ]);
  fill("settings", [
    ["Đang im lặng", s.quiet ? "Có" : "Không"],
  ]);
  fill("device", [
    ["Phiên bản", s.version],
    ["Cập nhật", UPDATE[s.update]],
    ["Đã chạy", lasted(s.uptime)],
    s.memory_mb && ["Bộ nhớ trống", size(s.memory_mb)],
    s.disk_total_mb && ["Lưu trữ trống", `${size(s.disk_mb)} / ${size(s.disk_total_mb)}`],
    ["Device ID", s.device_id],
  ]);
}

/* ---- album ---- */

const SIDE = 720, THUMB = 240;
let album, uploading = false;    // album: phiên bản đang hiện

async function loadAlbum() {
  const r = await fetch("/api/photos");
  if (!r.ok) return;
  const o = await r.json();
  album = o.version;
  $("total").textContent = o.photos.length ? `${o.photos.length} ảnh` : "";
  $("files").disabled = uploading || o.full;
  $("full").hidden = !o.full;
  const old = new Map([...$("photos").children].map((li) => [+li.dataset.id, li]));
  const now = new Set(o.photos);
  for (const [id, li] of old) if (!now.has(id)) li.remove();
  o.photos.forEach((id, i) => {
    const li = old.get(id) || photo(id);
    if ($("photos").children[i] !== li) $("photos").insertBefore(li, $("photos").children[i] || null);
  });
}

function photo(id) {
  const li = document.createElement("li"), img = new Image(), button = document.createElement("button");
  li.dataset.id = id;
  img.loading = "lazy";
  img.alt = `Ảnh số ${id}`;
  img.src = `/api/photos/${id}/thumb`;
  button.type = "button";
  button.textContent = "Xóa";
  button.setAttribute("aria-label", `Xóa ảnh số ${id}`);
  button.addEventListener("click", () => remove(id, button));
  li.append(img, button);
  return li;
}

async function remove(id, button) {
  if (!confirm("Xóa ảnh này khỏi panel?")) return;
  button.disabled = true;
  try {
    const r = await fetch(`/api/photos/${id}`, { method: "DELETE" });
    if (!r.ok && r.status !== 404) throw new Error(r.status);
    $("upload").textContent = "";
    await loadAlbum();
  } catch {
    $("upload").textContent = "Chưa xóa được ảnh. Thử lại sau ít giây.";
    button.disabled = false;
  }
}

// Cắt vuông: ảnh đứng bỏ một phần năm chỗ thừa ở trên, phần còn lại ở dưới, để không mất đầu người
function crop(source, side) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = side;
  const c = canvas.getContext("2d", { willReadFrequently: true });
  const w = source.width, h = source.height, s = Math.min(w, h);
  c.fillStyle = "#1a1530";       // chỗ trong suốt của PNG
  c.fillRect(0, 0, side, side);
  c.imageSmoothingQuality = "high";
  c.drawImage(source, (w - s) / 2, (h - s) / 5, s, s, 0, 0, side, side);
  return canvas;
}

async function pack(file) {
  const bitmap = await createImageBitmap(file);      // tự xoay theo EXIF
  const full = crop(bitmap, SIDE);
  bitmap.close();
  const rgba = full.getContext("2d").getImageData(0, 0, SIDE, SIDE).data;
  const bgr = new Uint8Array(SIDE * SIDE * 3);
  for (let i = 0, k = 0; i < rgba.length; i += 4) {
    bgr[k++] = rgba[i + 2];
    bgr[k++] = rgba[i + 1];
    bgr[k++] = rgba[i];
  }
  const thumb = await new Promise((done) => crop(full, THUMB).toBlob(done, "image/jpeg", 0.8));
  return new Blob([bgr, thumb]);
}

async function upload(files) {
  let unread = 0, unsent = 0, left = 0, stop = "";
  uploading = $("files").disabled = true;
  for (let i = 0; i < files.length && !stop; i++) {
    $("upload").textContent = `Đang tải ${i + 1} / ${files.length}`;
    let body;
    try { body = await pack(files[i]); } catch { unread++; continue; }
    try {
      const r = await fetch("/api/photos", { method: "POST", body, signal: AbortSignal.timeout(60000) });
      if (r.status === 507) stop = "Panel hết chỗ giữa chừng,";
      else if (r.status === 401) stop = "Cần nhập lại mã PIN,";
      else if (!r.ok) unsent++;
      if (stop) left = files.length - i;
    } catch { unsent++; }
  }
  uploading = false;
  $("upload").textContent = [
    stop && `${stop} còn ${left} ảnh chưa tải.`,
    unread && `${unread} tệp trình duyệt không đọc được. Ảnh HEIC cần đổi sang JPEG.`,
    unsent && `${unsent} ảnh chưa gửi được. Chọn lại để thử.`,
  ].filter(Boolean).join(" ") || "Đã tải xong.";
  $("files").disabled = false;
  $("files").value = "";
  loadAlbum().catch(() => {});
}

$("files").addEventListener("change", (e) => { if (e.target.files.length) upload([...e.target.files]); });

function live(text, bad) {
  if ($("live").textContent !== text) $("live").textContent = text;
  $("live").classList.toggle("bad", bad);
}

async function refresh() {
  clearTimeout(timer);
  if (document.hidden || asking) return;
  asking = true;
  try {
    const r = await fetch("/api/status", { signal: AbortSignal.timeout(5000) });
    if (r.status === 401) { open("login"); $("pin").focus(); return; }
    if (!r.ok) throw new Error(r.status);
    show(await r.json());
    live("Đang cập nhật", false);
  } catch {
    live("Mất kết nối với panel, đang thử lại", true);
  } finally {
    asking = false;
  }
  open("status");
  timer = setTimeout(refresh, EVERY);
}

$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const button = e.target.querySelector("button");
  button.disabled = true;
  $("error").textContent = "";
  try {
    const r = await fetch("/api/login", { method: "POST", body: JSON.stringify({ pin: $("pin").value }) });
    const o = await r.json();
    if (r.ok) refresh();
    else if (o.error === "locked") $("error").textContent = `Sai nhiều lần. Thử lại sau ${o.seconds} giây.`;
    else if (o.error === "wrong_pin") $("error").textContent = `Mã chưa đúng, còn ${o.left} lần thử.`;
    else $("error").textContent = "Panel không nhận yêu cầu này.";
    $("pin").value = "";
  } catch {
    $("error").textContent = "Không kết nối được tới panel.";
  }
  button.disabled = false;
});

async function save(input) {
  const id = input.id, value = read(input);
  $("saved").textContent = "";
  saving.add(id);
  let state;
  try {
    const r = await fetch("/api/settings", { method: "POST", body: JSON.stringify({ [id]: value }), signal: AbortSignal.timeout(6000) });
    if (r.status === 401) { held.delete(id); saving.delete(id); refresh(); return; }
    if (!r.ok) throw new Error(r.status);
    state = await r.json();
  } catch {
    $("saved").textContent = "Chưa lưu được. Thử lại sau ít giây.";
  }
  if (read(input) !== value) return;      // đã kéo tiếp: lần lưu sau sẽ lo
  saving.delete(id);
  held.delete(id);
  if (state) show(state); else refresh();
}

$("levels").addEventListener("input", (e) => { held.add(e.target.id); label(e.target); });
$("levels").addEventListener("change", (e) => save(e.target));
// Kéo đi rồi kéo về chỗ cũ thì không có "change", nên phải tự thả ra
$("levels").addEventListener("pointerup", (e) => setTimeout(() => { if (!saving.has(e.target.id)) held.delete(e.target.id); }));
$("levels").addEventListener("submit", (e) => e.preventDefault());

document.addEventListener("visibilitychange", refresh);
refresh();
