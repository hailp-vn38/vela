"use strict";
const $ = (id) => document.getElementById(id);
const EVERY = 2000;
const LEVELS = ["volume", "brightness", "idle", "saver_day", "saver_night", "text_size", "theme", "wake_word", "chime", "quiet_nightly", "quiet_from", "quiet_to", "saver_photos", "saver_every"];
const form = $("levels").elements;
const minutes = (time) => (time ? time.slice(0, 2) * 60 + +time.slice(3) : NaN);
const dayTime = (m) => [m / 60, m % 60].map((n) => String(Math.floor(n)).padStart(2, "0")).join(":");
const read = (id) => (form[id].type === "checkbox" ? form[id].checked : form[id].type === "time" ? minutes(form[id].value) : Number(form[id].value));
const held = new Set();          // đang kéo hoặc đang lưu: số liệu mới về không được giật lại
const saving = new Set();
let timer, asking = false, shown = 0;       // shown: đã hiện bao nhiêu bản số liệu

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
  for (const li of $("cards").querySelectorAll("[data-key]")) li.remove();      // tên các nút trong thẻ cũng phải đổi
  $("todos").replaceChildren();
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
    if (input.type === "time") { input.value = dayTime(s[id]); continue; }
    if (input.type === "range") input.step = s[id] % 5 ? 1 : 5;      // trợ lý đặt được mức lẻ
    if (input instanceof RadioNodeList) for (const r of input) r.checked = +r.value === s[id];
    else { input.value = s[id]; label(input); }
  }
  $("odd").textContent = [...form.idle].some((r) => r.checked) ? "" : t("{0} giây", s.idle);
  if (document.activeElement !== form.slogan && !held.has("slogan")) form.slogan.value = s.slogan;
  const { count, left, failed } = s.scenery;
  $("every").hidden = !s.saver_photos;
  $("scenery").hidden = s.saver_photos !== 2;
  $("scenery").querySelector("b").textContent = failed ? t("Chưa tải được, đang thử lại.") : left ? t("Đang tải, còn {0} ảnh.", left) : t("Đang có {0} ảnh.", count);
  $("renew").disabled = left > 0 && !failed;
}

/* ---- trời và những gì đang diễn ra ---- */

function sky(text = "") {
  const h = new Date().getHours(), root = document.documentElement;
  root.dataset.sky = h >= 22 || h < 6 ? "night" : h >= 17 ? "dusk" : "day";
  root.toggleAttribute("data-rain", /mưa|dông|giông|rain|storm/i.test(text));
  document.querySelector("meta[name=theme-color]").content = getComputedStyle(root).getPropertyValue("--sky").trim();
}

// Thẻ cũ thì chỉ đổi chữ: dựng lại là đĩa nhạc quay lại từ đầu, và nút đang bấm bị mất
function card(key, kind, big, small, note, build) {
  let li = [...$("cards").children].find((c) => c.dataset.key === key);
  if (!li) {
    li = document.createElement("li");
    li.dataset.key = key;
    li.append(...["b", "span", "small"].map((tag) => document.createElement(tag)));
    build(li);
  }
  li.className = `card ${kind}`;
  li.children[0].textContent = big;
  li.children[1].textContent = small;
  li.children[2].textContent = note;
  li.children[2].hidden = !note;
  return li;
}

function key(icon, name, press) {
  const b = document.createElement("button"), i = document.createElement("i");
  b.type = "button";
  i.className = "icon";
  i.ariaHidden = "true";
  i.textContent = icon;
  b.append(i);
  b.ariaLabel = name;
  b.addEventListener("click", () => press(b));
  return b;
}

function keys(...buttons) {
  const row = document.createElement("div");
  row.className = "keys";
  row.append(...buttons);
  return row;
}

// Bỏ hẳn một thứ: bấm lần đầu nút hỏi lại, để yên thì thôi
function drop(name, press) {
  return key(ICON.close, name, (b) => {
    if (b.classList.contains("sure")) { press(); return; }
    const icon = b.firstChild;
    b.classList.add("sure");
    b.replaceChildren(t("Bỏ?"));
    b.ariaLabel = `${t("Bỏ?")} ${name}`;
    setTimeout(() => { b.classList.remove("sure"); b.replaceChildren(icon); b.ariaLabel = name; }, 4000);
  });
}

const ICON = { play: "\u{F040A}", pause: "\u{F03E4}", next: "\u{F04AD}", previous: "\u{F04AE}", close: "\u{F0156}" };

// Nút phát, dừng: cùng một nút, việc nó làm nằm ở data-paused
function toggle(b, paused) {
  b.dataset.paused = paused;
  b.firstChild.textContent = paused ? ICON.play : ICON.pause;
  b.ariaLabel = t(paused ? "Chạy tiếp" : "Tạm dừng");
}

let seeking = false, seeks = 0;       // seeks: số lần tua đang gửi

function musicCard(m) {
  const li = card("music", m.paused ? "music" : "music on", m.title || t("Đang tìm bài"), m.artist, "", (made) => {
    const play = key("", "", () => act(play.dataset.paused === "true" ? "music_play" : "music_pause"));
    const bar = document.createElement("div"), input = document.createElement("input"), name = document.createElement("label");
    play.className = "toggle";
    bar.className = "meter";
    input.type = "range";
    input.id = "seek";
    input.min = 0;
    input.ariaLabel = t("Vị trí trong bài");
    name.htmlFor = "seek";
    name.append(document.createElement("span"), document.createElement("output"));
    bar.append(input, name);
    input.addEventListener("input", () => { seeking = true; showSeek(input); });
    input.addEventListener("change", async () => { seeks++; await act("music_seek", { at: +input.value }); if (!--seeks) seeking = false; });
    input.addEventListener("pointerup", () => setTimeout(() => { if (!seeks) seeking = false; }));      // kéo về chỗ cũ thì không có "change"
    input.addEventListener("pointercancel", () => { seeking = false; });
    made.append(keys(key(ICON.previous, t("Bài trước"), () => act("music_previous")), play, key(ICON.next, t("Bài tiếp"), () => act("music_next"))), bar);
  });
  const input = li.querySelector("input");
  toggle(li.querySelector(".toggle"), m.paused);
  li.querySelector(".meter").hidden = !m.length;
  if (seeking) return li;
  input.max = m.length;
  input.value = m.at;
  showSeek(input);
  return li;
}

function showSeek(input) {
  const [at, length] = input.nextElementSibling.children;
  at.textContent = input.ariaValueText = clock(+input.value);
  length.textContent = clock(+input.max);
  input.parentElement.style.setProperty("--v", input.value / Math.max(input.max, 1));
}

function timerCard(c) {
  const li = card(`timer${c.id}`, "timer", clock(c.left), [c.name || t("Hẹn giờ"), c.paused && t("tạm dừng")].filter(Boolean).join(" · "), "", (made) => {
    const hold = key("", "", () => act("timer_pause", { id: c.id, paused: hold.dataset.paused !== "true" }));
    hold.className = "toggle";
    made.append(keys(hold, drop(t("Bỏ hẹn giờ"), () => act("timer_cancel", { id: c.id }))));
  });
  toggle(li.querySelector(".toggle"), c.paused);
  li.style.setProperty("--left", `${c.left / Math.max(c.total, c.left, 1) * 100}%`);
  return li;
}

const reminderCard = (r) => card(`reminder${r.id}`, "due", r.time, r.text, [r.wake && r.text !== t("Báo thức") && t("Báo thức"), r.day, r.repeat].filter(Boolean).join(", "),
  (made) => made.append(keys(drop(t("Bỏ lời nhắc"), () => act("reminder_remove", { id: r.id })))));

/* ---- việc cần làm: cùng một danh sách với màn hình panel ---- */

const ticking = new Set();       // đang gửi dấu xong: số liệu cũ về không được giật lại

function todoRow({ id, text }) {
  const li = document.createElement("li"), name = document.createElement("label"), box = document.createElement("input"), span = document.createElement("span");
  li.dataset.id = id;
  box.type = "checkbox";
  span.textContent = text;
  name.append(box, span);
  box.addEventListener("change", async () => {
    ticking.add(id);
    await act("todo_done", { id, done: box.checked });
    ticking.delete(id);
    refresh();
  });
  li.append(name, drop(t("Bỏ việc {0}", text), () => act("todo_remove", { id })));
  return li;
}

function showTodos(todos) {
  const list = $("todos"), old = new Map([...list.children].map((li) => [+li.dataset.id, li]));
  const rows = todos.map((todo) => {
    const li = old.get(todo.id) || todoRow(todo);
    old.delete(todo.id);
    if (!ticking.has(todo.id)) li.querySelector("input").checked = todo.done;
    return li;
  });
  for (const li of old.values()) li.remove();
  const focused = document.activeElement;
  rows.forEach((li, i) => { if (list.children[i] !== li) list.insertBefore(li, list.children[i] || null); });
  if (focused !== document.activeElement && list.contains(focused)) focused.focus({ preventScroll: true });      // dời hàng thì trình duyệt bỏ tiêu điểm
  const left = todos.filter((todo) => !todo.done).length;
  $("todo-left").textContent = left ? t("còn {0} việc", left) : todos.length ? t("xong hết rồi") : "";
  $("todo-text").placeholder = t("Thêm việc");
}

$("new-todo").addEventListener("submit", async (e) => {
  e.preventDefault();
  const input = $("todo-text"), button = e.target.querySelector("button"), text = input.value.trim();
  if (!text) return;
  button.disabled = true;
  $("saved").textContent = "";
  try {
    show(await send("POST", "/api/action", { action: "todo_add", text }));
    if (input.value.trim() === text) input.value = "";       // gửi hỏng thì chữ còn nguyên
  } catch (error) { $("saved").textContent = error; }
  button.disabled = false;
});

function showNow(s) {
  const cards = [s.music && musicCard(s.music), ...s.timers.map(timerCard), ...s.reminders.map(reminderCard)].filter(Boolean);
  for (const li of $("cards").querySelectorAll("[data-key]")) if (!cards.includes(li)) li.remove();
  if (!s.music) seeking = false;
  cards.forEach((li, i) => { if ($("cards").children[i] !== li) $("cards").insertBefore(li, $("cards").children[i]); });      // sau cùng là các ô thêm
  showTodos(s.todos);
  $("quiet").hidden = !s.quiet;
  $("temp").hidden = !s.weather;
  if (s.weather) $("temp").textContent = `${s.weather.temp}°`;
  $("sky").textContent = s.weather ? `${s.weather.text}, ${s.place}` : s.place ? t("Đang lấy thời tiết {0}", s.place) : t("Chọn nơi xem thời tiết");
  sky(s.weather ? s.weather.text : "");
}

/* ---- lệnh cho panel ---- */

const WRONG = {
  full: "Panel đã đủ chỗ, bỏ bớt một cái trước.", gone: "Cái này không còn trên panel.", past: "Giờ đó đã qua.", too_long: "Chữ dài quá, viết ngắn lại.",
  no_clock: "Panel chưa có giờ đúng, cần nối mạng.", unsaved: "Panel không lưu được, chưa đổi gì.", memory_only: "Panel đã đổi nhưng chưa lưu được, khởi động lại sẽ mất.", offline: "Chưa tìm được, kiểm tra Wi-Fi của panel.",
};

// Trả câu trả lời của panel; hỏng thì ném câu báo lỗi đã dịch
async function send(method, url, body, wait = 6000) {
  let r, o;
  try {
    r = await fetch(url, { method, body: JSON.stringify(body), signal: AbortSignal.timeout(wait) });
    o = await r.json();
  } catch {
    throw t("Không kết nối được tới panel.");
  }
  if (r.status === 401) { for (const d of document.querySelectorAll("dialog[open]")) d.close(); refresh(); }
  if (!r.ok) throw t(WRONG[o.error] || "Panel chưa làm được. Thử lại sau ít giây.");
  return o;
}

async function act(action, more) {
  $("saved").textContent = "";
  try {
    show(await send("POST", "/api/action", { action, ...more }));
  } catch (e) {
    $("saved").textContent = e;
    refresh();
  }
}

/* ---- thêm lời nhắc, hẹn giờ, đổi nơi ---- */

const today = () => { const d = new Date(); return new Date(d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 10); };

function sheet(id, opener, submit) {
  const dialog = $(id), f = dialog.querySelector("form"), wrong = dialog.querySelector(".wrong");
  const [close, go] = dialog.querySelectorAll(".actions button");
  let opened = 0;       // câu trả lời về muộn không được đụng tới lần mở sau
  $(opener).addEventListener("click", () => {
    f.reset();
    opened++;
    go.disabled = false;
    wrong.textContent = "";
    f.dispatchEvent(new Event("change"));
    dialog.showModal();
  });
  close.addEventListener("click", () => dialog.close());
  dialog.addEventListener("click", (e) => { if (e.target === dialog) dialog.close(); });
  f.addEventListener("submit", async (e) => {
    e.preventDefault();
    wrong.textContent = "";
    go.disabled = true;
    const mine = opened, still = () => opened === mine;
    try { await submit(f.elements, still); } catch (error) { if (still()) wrong.textContent = error; }
    if (still()) go.disabled = false;
  });
  return f;
}

const remind = sheet("reminder", "new-reminder", async (f, still) => {
  const wake = f.wake.value === "1", days = [...f.days].reduce((sum, d) => sum + (d.checked ? +d.value : 0), 0);
  const body = { action: "reminder_add", text: f.text.value.trim() || t("Báo thức"), time: f.time.value, wake };
  if (days) body.days = days; else if (f.date.value) body.date = f.date.value;
  show(await send("POST", "/api/action", body));
  if (still()) $("reminder").close();
});
remind.addEventListener("change", () => {
  const f = remind.elements;
  f.text.required = f.wake.value !== "1";
  f.date.disabled = [...f.days].some((d) => d.checked);
  f.date.min = today();
});

const count = sheet("timer", "new-timer", async (f, still) => {
  show(await send("POST", "/api/action", { action: "timer_start", seconds: f.minutes.value * 60, name: f.name.value.trim() }));
  if (still()) $("timer").close();
});
count.addEventListener("input", (e) => {
  const f = count.elements;
  if (e.target.name === "preset") f.minutes.value = f.preset.value;
  if (e.target.name === "minutes") for (const p of f.preset) p.checked = p.value === f.minutes.value;
});

// Kết quả tìm: mỗi dòng một nút, bấm thì làm xong rồi đóng bảng
function results(list, dialog, still, items) {
  $(list).replaceChildren(...items.map(({ name, note, pick }) => {
    const li = document.createElement("li"), b = document.createElement("button"), small = document.createElement("small");
    b.type = "button";
    small.textContent = note;
    b.append(name, small);
    b.addEventListener("click", async () => {
      b.disabled = true;
      try {
        await pick();
        if (still()) $(dialog).close();
      } catch (e) { if (still()) $(dialog).querySelector(".wrong").textContent = e; }
      b.disabled = false;
    });
    li.append(b);
    return li;
  }));
}

sheet("place", "where", async (f, still) => {
  $("places").replaceChildren();
  const { places } = await send("POST", "/api/places", { name: f.name.value.trim() }, 25000);
  if (!still()) return;
  if (!places.length) throw t("Không thấy nơi này, thử tên khác.");
  results("places", "place", still, places.map(({ name, area, lat, lon }) => ({ name, note: area, pick: async () => {
    await send("PUT", "/api/place", { name, lat, lon });
    setTimeout(refresh, 1200);       // panel đưa số liệu mới mỗi giây
  } })));
});
$("where").addEventListener("click", () => $("places").replaceChildren());

sheet("song", "new-song", async (f, still) => {
  $("songs").replaceChildren();
  const { songs } = await send("POST", "/api/songs", { query: f.query.value.trim() }, 25000);
  if (!still()) return;
  if (!songs.length) throw t("Không thấy bài này, thử tên khác.");
  results("songs", "song", still, songs.map(({ id, title, artist, seconds }) => ({ name: title, note: [artist, seconds && clock(seconds)].filter(Boolean).join(" · "),
    pick: async () => show(await send("POST", "/api/action", { action: "music_open", id })) })));
});
$("new-song").addEventListener("click", () => $("songs").replaceChildren());

function show(s) {
  shown++;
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
    if (on && form.saver_photos.value !== "1") form.saver_photos[1].click();      // chọn ảnh mà màn chờ đang không chạy album thì đổi luôn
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
  const before = shown;
  try {
    const r = await fetch("/api/status", { signal: AbortSignal.timeout(5000) });
    if (r.status === 401) { setLang((await r.json()).lang); open("login"); $("pin").focus(); return; }
    if (!r.ok) throw new Error(r.status);
    const s = await r.json();
    if (shown === before) show(s);       // vừa làm một lệnh thì bản này đã cũ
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

$("renew").addEventListener("click", () => act("scenery_refresh"));
$("levels").addEventListener("input", (e) => { held.add(e.target.name); label(e.target); });
$("levels").addEventListener("change", (e) => {
  if (e.target.type === "time" && (!e.target.value || form.quiet_from.value === form.quiet_to.value)) {
    held.delete(e.target.name);
    $("saved").textContent = e.target.value ? t("Giờ bắt đầu và kết thúc phải khác nhau.") : "";
    refresh();
    return;
  }
  if (e.target === form.slogan) { act("slogan", { text: form.slogan.value.trim().normalize("NFC") }).finally(() => held.delete("slogan")); return; }
  save(e.target);
});
// Kéo đi rồi kéo về chỗ cũ thì không có "change", nên phải tự thả ra
$("levels").addEventListener("pointerup", (e) => setTimeout(() => { if (!saving.has(e.target.name)) held.delete(e.target.name); }));
$("levels").addEventListener("submit", (e) => e.preventDefault());

document.addEventListener("visibilitychange", refresh);
refresh();
