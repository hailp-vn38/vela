"use strict";
const $ = (id) => document.getElementById(id);
const EVERY = 2000;
const LEVELS = ["volume", "brightness", "idle", "saver_day", "saver_night", "wake_word", "chime", "quiet_nightly", "saver_photos"];
const form = $("levels").elements;
const read = (id) => (form[id].type === "checkbox" ? form[id].checked : Number(form[id].value));
const held = new Set();          // đang kéo hoặc đang lưu: số liệu mới về không được giật lại
const saving = new Set();
let timer, asking = false;

/* ---- ngôn ngữ: theo panel ---- */

let lang = "vi";

function t(vi, ...values) {
  const s = (lang === "en" && EN[vi]) || vi;
  return typeof s === "function" ? s(...values) : s.replace(/\{(\d)\}/g, (_, i) => values[i]);
}

// Chữ có sẵn trong index.html, nhớ lại bản tiếng Việt để đổi qua đổi lại
const written = [];
for (const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); walk.nextNode();) {
  const node = walk.currentNode, vi = node.data.trim();
  if (EN[vi]) written.push([node, node.data, vi]);
}
const viewerName = $("viewer").getAttribute("aria-label");

function setLang(l) {
  if (l === lang) return;
  lang = document.documentElement.lang = l;
  for (const [node, data, vi] of written) node.data = data.replace(vi, () => t(vi));
  $("viewer").setAttribute("aria-label", t(viewerName));
  for (const b of $("lang").children) b.setAttribute("aria-pressed", b.value === l);
  album = undefined;               // chữ trong album dựng lại ở lần tải tới
}

function open(id) {
  for (const page of ["login", "status"]) $(page).hidden = page !== id;
  if (id === "login") sky();
}

function clock(s) {
  const two = (n) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60;
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${two(m)}:${two(s % 60)}`;
}

function lasted(s) {
  if (s < 3600) return t("{0} phút", Math.floor(s / 60));
  if (s < 86400) return t("{0} giờ {1} phút", Math.floor(s / 3600), Math.floor(s / 60) % 60);
  return t("{0} ngày {1} giờ", Math.floor(s / 86400), Math.floor(s / 3600) % 24);
}

const size = (mb) => (mb >= 1024 ? `${(mb / 1024).toLocaleString(lang, { maximumFractionDigits: 1 })} GB` : `${mb} MB`);
const wave = (dbm) => t(dbm >= -55 ? "mạnh" : dbm >= -65 ? "khá" : dbm >= -75 ? "vừa" : "yếu");

const LINK = {
  unknown: "Chưa kiểm tra", checking: "Đang kết nối", code: "Đang chờ nhập mã", ok: "Đã kết nối",
  refused: "Chưa mở được phiên", unreachable: "Không kết nối được",
};
const UPDATE = {
  off: "Chỉ cài bằng dây", none: "Không có bản mới", checking: "Đang hỏi server", downloading: "Đang tải",
  ready: "Có bản mới, chờ cài", unreachable: "Không hỏi được server", failed: "Tải bản mới hỏng",
};

function fill(id, rows) {
  $(id).replaceChildren(...rows.filter(Boolean).map(([name, value, kind]) => {
    const row = document.createElement("div");
    if (kind) row.className = kind;
    const dt = document.createElement("dt"), dd = document.createElement("dd");
    dt.textContent = name;
    dd.textContent = value;
    row.append(dt, dd);
    return row;
  }));
}

function label(input) {
  if (input.type !== "range") return;
  input.labels[0].querySelector("output").textContent = `${input.value}%`;
  input.parentElement.style.setProperty("--v", (input.value - input.min) / (input.max - input.min));
}

function showLevels(s) {
  for (const id of LEVELS) {
    if (held.has(id)) continue;
    const input = form[id];
    if (input.type === "checkbox") { input.checked = s[id]; continue; }
    if (input.type === "range") input.step = s[id] % 5 ? 1 : 5;      // trợ lý đặt được mức lẻ
    if (id === "idle") for (const r of input) r.checked = +r.value === s.idle;
    else { input.value = s[id]; label(input); }
  }
  $("odd").textContent = [...form.idle].some((r) => r.checked) ? "" : t("{0} giây", s.idle);
}

/* ---- trời và những gì đang diễn ra ---- */

function sky(text = "") {
  const h = new Date().getHours(), root = document.documentElement;
  root.dataset.sky = h >= 22 || h < 6 ? "night" : h >= 17 ? "dusk" : "day";
  root.toggleAttribute("data-rain", /mưa|dông|giông|rain|storm/i.test(text));
  document.querySelector("meta[name=theme-color]").content = getComputedStyle(root).getPropertyValue("--sky").trim();
}

// Thẻ cũ thì chỉ đổi chữ: dựng lại là đĩa nhạc quay lại từ đầu
function card(key, kind, big, small, left) {
  const made = [...$("cards").children].find((li) => li.dataset.key === key);
  const li = made || document.createElement("li");
  if (!made) {
    li.dataset.key = key;
    li.append(document.createElement("b"), document.createElement("span"));
  }
  li.className = `card ${kind}`;
  li.children[0].textContent = big;
  li.children[1].textContent = small;
  if (left !== undefined) li.style.setProperty("--left", `${left * 100}%`);
  return li;
}

function showNow(s) {
  const cards = [
    s.music && card("music", s.music.paused ? "music" : "music on", s.music.title, [s.music.artist, s.music.paused && t("tạm dừng")].filter(Boolean).join(" · ")),
    ...s.timers.map((c, i) => card(`timer${i}`, "timer", clock(c.left), [c.name || t("Hẹn giờ"), c.paused && t("tạm dừng")].filter(Boolean).join(" · "), c.left / Math.max(c.total, c.left, 1))),
    s.reminder && card("due", "due", s.reminder.when, s.reminder.text),
  ].filter(Boolean);
  for (const li of [...$("cards").children]) if (!cards.includes(li)) li.remove();
  cards.forEach((li, i) => { if ($("cards").children[i] !== li) $("cards").insertBefore(li, $("cards").children[i] || null); });
  $("now").hidden = !cards.length;
  $("quiet").hidden = !s.quiet;
  $("weather").hidden = !s.weather;
  sky(s.weather ? s.weather.text : "");
  if (!s.weather) return;
  $("temp").textContent = `${s.weather.temp}°`;
  $("sky").textContent = `${s.weather.text}, ${s.weather.place}`;
}

function show(s) {
  setLang(s.lang);
  showLevels(s);
  showNow(s);
  if (s.album !== album) loadAlbum().catch(() => {});
  fill("network", [
    ["Wi-Fi", s.wifi ? s.wifi.ssid : t("Chưa kết nối")],
    s.wifi && [t("Sóng"), `${wave(s.wifi.dbm)}, ${s.wifi.dbm} dBm`],
    [t("Địa chỉ IP"), s.ip || t("Chưa có")],
    ["Server", s.server.address || t("Chưa đặt")],
    s.server.address && [t("Kết nối server"), t(LINK[s.server.link])],
  ]);
  fill("device", [
    [t("Phiên bản"), s.version],
    [t("Cập nhật"), t(UPDATE[s.update])],
    [t("Đã chạy"), lasted(s.uptime)],
    s.memory_mb && [t("Bộ nhớ trống"), size(s.memory_mb)],
    s.disk_total_mb && [t("Lưu trữ trống"), `${size(s.disk_mb)} / ${size(s.disk_total_mb)}`],
    ["Device ID", s.device_id, "long"],
  ]);
}

/* ---- album ---- */

const SIDE = 720, THUMB = 360, THUMB_MAX = 60000;
let album, uploading = false, viewing, chosen = new Set();    // album: phiên bản đang hiện

async function loadAlbum() {
  const r = await fetch("/api/photos");
  if (!r.ok) return;
  const o = await r.json();
  album = o.version;
  chosen = new Set(o.chosen);
  $("total").textContent = !o.photos.length ? "" : t("{0} ảnh", o.photos.length) + (chosen.size ? t(", {0} ở màn chờ", chosen.size) : "");
  showChoice();
  $("files").disabled = uploading || o.full;
  $("full").hidden = !o.full;
  const old = new Map([...$("photos").querySelectorAll("[data-id]")].map((li) => [+li.dataset.id, li]));
  const now = new Set(o.photos);
  for (const [id, li] of old) if (!now.has(id)) li.remove();
  o.photos.forEach((id, i) => {
    const li = old.get(id) || photo(id);
    li.classList.toggle("chosen", chosen.has(id));
    li.querySelector("img").alt = t("Ảnh số {0}", id) + (chosen.has(id) ? t(", đang chọn cho màn chờ") : "");
    if ($("photos").children[i + 1] !== li) $("photos").insertBefore(li, $("photos").children[i + 1] || null);      // ô đầu là "Thêm ảnh"
  });
}

function photo(id) {
  const li = document.createElement("li"), img = new Image(), button = document.createElement("button");
  li.dataset.id = id;
  img.loading = "lazy";
  img.src = `/api/photos/${id}/thumb`;
  button.type = "button";
  button.append(img);
  button.addEventListener("click", () => view(id, img.src));
  li.append(button);
  return li;
}

function showChoice() {
  const on = chosen.has(viewing);
  $("choose").setAttribute("aria-pressed", on);
  $("choose").lastElementChild.textContent = t(on ? "Đang dùng cho màn chờ" : "Dùng cho màn chờ");
}

$("choose").addEventListener("click", async () => {
  const on = !chosen.has(viewing);
  $("choose").disabled = true;
  try {
    const r = await fetch(`/api/photos/${viewing}/chosen`, { method: on ? "PUT" : "DELETE" });
    if (!r.ok) throw new Error(r.status);
    if (on && !form.saver_photos.checked) form.saver_photos.click();      // chọn ảnh mà màn chờ đang tắt ảnh thì bật luôn
    await loadAlbum();
  } catch {
    $("choose").lastElementChild.textContent = t("Chưa lưu được, bấm để thử lại");
  }
  $("choose").disabled = false;
});

function ask(sure) {
  $("delete").classList.toggle("sure", sure);
  $("delete").textContent = t(sure ? "Bấm lần nữa để xóa" : "Xóa khỏi panel");
}

function view(id, src) {
  viewing = id;
  $("big").src = src;
  $("big").alt = t("Ảnh số {0}", id);
  showChoice();
  ask(false);
  $("viewer").showModal();
}

$("close").addEventListener("click", () => $("viewer").close());
$("viewer").addEventListener("click", (e) => { if (e.target === $("viewer")) $("viewer").close(); });
$("delete").addEventListener("click", async () => {
  if (!$("delete").classList.contains("sure")) { ask(true); return; }
  $("delete").disabled = true;
  try {
    const r = await fetch(`/api/photos/${viewing}`, { method: "DELETE" });
    if (!r.ok && r.status !== 404) throw new Error(r.status);
    $("upload").textContent = t("Đã xóa một ảnh.");
    await loadAlbum();
  } catch {
    $("upload").textContent = t("Chưa xóa được ảnh. Thử lại sau ít giây.");
  }
  $("delete").disabled = false;
  $("viewer").close();
});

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
  const small = crop(full, THUMB);
  let thumb;
  for (const quality of [0.8, 0.6, 0.4]) {
    thumb = await new Promise((done) => small.toBlob(done, "image/jpeg", quality));
    if (thumb.size <= THUMB_MAX) break;
  }
  return new Blob([bgr, thumb]);
}

async function upload(files) {
  let unread = 0, unsent = 0, left = 0, stop = "";
  uploading = $("files").disabled = true;
  $("add").classList.add("busy");
  $("upload").textContent = t("Giữ trang này mở tới khi tải xong.");
  for (let i = 0; i < files.length && !stop; i++) {
    $("pick").textContent = `${i + 1} / ${files.length}`;
    $("add").style.setProperty("--done", `${(i + 0.5) / files.length * 100}%`);
    let body;
    try { body = await pack(files[i]); } catch { unread++; continue; }
    try {
      const r = await fetch("/api/photos", { method: "POST", body, signal: AbortSignal.timeout(60000) });
      if (r.status === 507) stop = "Panel hết chỗ giữa chừng, còn {0} ảnh chưa tải.";
      else if (r.status === 401) stop = "Cần nhập lại mã PIN, còn {0} ảnh chưa tải.";
      else if (!r.ok) unsent++;
      if (stop) left = files.length - i;
    } catch { unsent++; }
  }
  uploading = false;
  $("add").classList.remove("busy");
  $("add").style.setProperty("--done", "0%");
  $("pick").textContent = t("Thêm ảnh");
  $("upload").textContent = [
    stop && t(stop, left),
    unread && t("{0} tệp trình duyệt không đọc được. Ảnh HEIC cần đổi sang JPEG.", unread),
    unsent && t("{0} ảnh chưa gửi được. Chọn lại để thử.", unsent),
  ].filter(Boolean).join(" ") || t("Đã tải xong.");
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
    if (r.status === 401) { setLang((await r.json()).lang); open("login"); $("pin").focus(); return; }
    if (!r.ok) throw new Error(r.status);
    show(await r.json());
    live(t("Đã kết nối"), false);
  } catch {
    live(t("Mất kết nối, đang thử lại"), true);
  } finally {
    asking = false;
  }
  open("status");
  timer = setTimeout(refresh, EVERY);
}

$("pin").addEventListener("input", () => { if (/^\d{6}$/.test($("pin").value) && !$("form").querySelector("button").disabled) $("form").requestSubmit(); });
$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const button = e.target.querySelector("button");
  button.disabled = true;
  $("error").textContent = "";
  try {
    const r = await fetch("/api/login", { method: "POST", body: JSON.stringify({ pin: $("pin").value }) });
    const o = await r.json();
    if (r.ok) refresh();
    else if (o.error === "locked") $("error").textContent = t("Sai nhiều lần. Thử lại sau {0} giây.", o.seconds);
    else if (o.error === "wrong_pin") $("error").textContent = t("Mã chưa đúng, còn {0} lần thử.", o.left);
    else $("error").textContent = t("Panel không nhận yêu cầu này.");
    $("pin").value = "";
  } catch {
    $("error").textContent = t("Không kết nối được tới panel.");
  }
  button.disabled = false;
});

async function save(input) {
  const id = input.name, value = read(id);
  $("saved").textContent = "";
  saving.add(id);
  let state;
  try {
    const r = await fetch("/api/settings", { method: "POST", body: JSON.stringify({ [id]: value }), signal: AbortSignal.timeout(6000) });
    if (r.status === 401) { held.delete(id); saving.delete(id); refresh(); return; }
    if (!r.ok) throw new Error(r.status);
    state = await r.json();
  } catch {
    $("saved").textContent = t("Chưa lưu được. Thử lại sau ít giây.");
  }
  if (read(id) !== value) return;      // đã kéo tiếp: lần lưu sau sẽ lo
  saving.delete(id);
  held.delete(id);
  if (state) show(state); else refresh();
}

// Đổi luôn ngôn ngữ của panel; panel trả số liệu mới thì trang mới đổi theo
$("lang").addEventListener("click", async (e) => {
  const to = e.target.value;
  if (!to || to === lang) return;
  $("saved").textContent = "";
  try {
    const r = await fetch("/api/settings", { method: "POST", body: JSON.stringify({ english: to === "en" }), signal: AbortSignal.timeout(6000) });
    if (r.status === 401) { refresh(); return; }
    if (!r.ok) throw new Error(r.status);
    show(await r.json());
    live(t("Đã kết nối"), false);
  } catch {
    $("saved").textContent = t("Chưa lưu được. Thử lại sau ít giây.");
  }
});

$("levels").addEventListener("input", (e) => { held.add(e.target.name); label(e.target); });
$("levels").addEventListener("change", (e) => save(e.target));
// Kéo đi rồi kéo về chỗ cũ thì không có "change", nên phải tự thả ra
$("levels").addEventListener("pointerup", (e) => setTimeout(() => { if (!saving.has(e.target.name)) held.delete(e.target.name); }));
$("levels").addEventListener("submit", (e) => e.preventDefault());

document.addEventListener("visibilitychange", refresh);
refresh();
