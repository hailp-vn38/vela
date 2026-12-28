// Chụp ảnh trang web của panel từ bản sim đang chạy. chup-sim.sh gọi: node chup-web.mjs <địa chỉ> <mã PIN> <thư mục ra>. Cần Chrome và Node 22 trở lên
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const [, , url, pin, out] = process.argv;
// tên, rộng, cao, độ nét, phần tử đưa lên đầu (trống: đầu trang)
const SHOTS = [
    ["e7-web-may-tinh", 1280, 960, 1, ""],
    ["e8-web-dien-thoai", 390, 844, 2, ""],
    ["e10-web-cai-dat", 1280, 960, 1, "#levels"],
    ["g16-web-viec-dien-thoai", 390, 844, 2, "#todo-title"],
    ["g17-web-viec-may-tinh", 1280, 800, 1, "#todo-title"],
];

const home = mkdtempSync(join(tmpdir(), "chup-web-"));
const chrome = spawn(process.env.CHROME || "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${home}`, "--hide-scrollbars", "--force-prefers-reduced-motion", "about:blank"]);
const port = await new Promise((ok) => chrome.stderr.on("data", (d) => { const m = /127\.0\.0\.1:(\d+)/.exec(d); if (m) ok(m[1]); }));
const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.type === "page");
const ws = new WebSocket(page.webSocketDebuggerUrl), waiting = new Map();
await new Promise((ok) => (ws.onopen = ok));
ws.onmessage = (e) => { const m = JSON.parse(e.data); waiting.get(m.id)?.(m.result); };
let id = 0;
const call = (method, params = {}) => new Promise((ok) => { waiting.set(++id, ok); ws.send(JSON.stringify({ id, method, params })); });
const run = async (expression) => (await call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result?.value;
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));

await call("Page.navigate", { url });
await sleep(1500);
await run(`(() => { const p = document.getElementById("pin"); p.value = "${pin}"; p.dispatchEvent(new Event("input")); })()`);
await sleep(4000);
let bad = await run(`document.getElementById("status").hidden`);
for (const [name, width, height, deviceScaleFactor, at] of bad ? [] : SHOTS) {
    await call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor, mobile: width < 600 });
    await run(at ? `scrollTo(0, document.querySelector("${at}").getBoundingClientRect().top + scrollY - 12)` : "scrollTo(0, 0)");
    await sleep(600);
    const { data } = await call("Page.captureScreenshot", { format: "jpeg", quality: 88 });
    writeFileSync(join(out, name + ".jpg"), Buffer.from(data, "base64"));
}
if (bad) console.error("lỗi: không vào được trang web");
ws.close();
chrome.once("exit", () => { rmSync(home, { recursive: true, force: true, maxRetries: 5 }); process.exit(bad ? 1 : 0); });
chrome.kill();
