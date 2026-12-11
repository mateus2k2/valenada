// Sends the same requests to the original Valetudo and to the Rust port and
// reports every difference in status, content type or body.
// Usage: node compare.mjs [requests.json] (ORIGINAL and PORT env override the base URLs)
import fs from "node:fs";

const ORIGINAL = process.env.ORIGINAL ?? "http://127.0.0.1:18080";
const PORT = process.env.PORT ?? "http://127.0.0.1:18081";
const file = process.argv[2] ?? new URL("./requests.json", import.meta.url);
const requests = JSON.parse(fs.readFileSync(file, "utf8"));

// Values that legitimately differ between two processes.
const VOLATILE = new Set(["nonce", "id", "timestamp", "valetudo_current", "valetudo_max", "free", "commit"]);
// A request can name more such keys in "volatile". Object keys that are UUIDs (ids generated
// during the run, e.g. of timers) are replaced by their position.
const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
function normalize(v, key, extra = []) {
    if (VOLATILE.has(key) || extra.includes(key)) return "<volatile>";
    if (Array.isArray(v)) return v.map(e => normalize(e, undefined, extra));
    if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).map(([k, e], i) => [UUID.test(k) ? `<uuid ${i}>` : k, normalize(e, k, extra)]));
    return v;
}

async function call(base, r) {
    const res = await fetch(base + r.path, {
        method: r.method ?? "GET",
        headers: r.body === undefined ? {} : {"Content-Type": "application/json"},
        body: r.body === undefined ? undefined : (typeof r.body === "string" ? r.body : JSON.stringify(r.body))
    });
    const text = await res.text();
    let body = text;
    try { body = JSON.stringify(normalize(JSON.parse(text), undefined, r.volatile)); } catch { /* not JSON */ }
    return {status: res.status, type: res.headers.get("content-type"), body};
}

let failed = 0;
for (const r of requests) {
    const [a, b] = [await call(ORIGINAL, r), await call(PORT, r)];
    const name = `${r.method ?? "GET"} ${r.path}${r.body === undefined ? "" : " " + JSON.stringify(r.body)}`;
    const diffs = ["status", "type", "body"].filter(k => a[k] !== b[k] && !(k === "body" && r.ignoreBody));
    if (diffs.length === 0) {
        console.log(`ok    ${name}`);
    } else {
        failed++;
        console.log(`DIFF  ${name}`);
        for (const k of diffs) {
            const cut = s => String(s).length > 400 ? String(s).slice(0, 400) + "…" : s;
            console.log(`      ${k}: original=${cut(a[k])}\n      ${" ".repeat(k.length)}      port=${cut(b[k])}`);
        }
    }
}
console.log(`\n${requests.length - failed}/${requests.length} match`);
process.exit(failed ? 1 : 0);
