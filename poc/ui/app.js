// PoC chrome UI. Talks to Rust only through invoke(); polls state for simplicity.
const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
let active = null;

function normalize(text) {
  const t = text.trim();
  if (/^https?:\/\//i.test(t)) return t;
  if (/^[\w-]+(\.[\w-]+)+(\/.*)?$/.test(t)) return "https://" + t;
  return "https://duckduckgo.com/?q=" + encodeURIComponent(t);
}

async function refresh() {
  const [tabs, act] = await invoke("list_tabs");
  active = act;
  const box = $("tabs");
  box.replaceChildren(
    ...tabs.map((t) => {
      const el = document.createElement("div");
      el.className = "tab" + (t.label === act ? " active" : "") + (t.suspended ? " suspended" : "");
      const title = document.createElement("span");
      title.textContent = t.title || t.url;
      const prof = document.createElement("b");
      prof.textContent = t.profile;
      const x = document.createElement("b");
      x.textContent = "×";
      x.onclick = (e) => { e.stopPropagation(); invoke("close_tab", { label: t.label }).then(refresh); };
      el.append(prof, title, x);
      el.onclick = () => invoke("activate_tab", { label: t.label }).then(refresh);
      return el;
    })
  );
  const cur = tabs.find((t) => t.label === act);
  if (cur && document.activeElement !== $("addr")) $("addr").value = cur.url;
}

async function refreshMem() {
  const m = await invoke("memory_snapshot");
  $("mem").textContent = `app ${m.app_private_mb.toFixed(0)} MB · engine ${m.engine_private_mb.toFixed(0)} MB (${m.engine_process_count} proc)`;
}

$("addr").addEventListener("keydown", async (e) => {
  if (e.key !== "Enter") return;
  const url = normalize($("addr").value);
  if (active) await invoke("navigate", { label: active, url });
  else await invoke("new_tab", { url, profile: $("profile").value });
  $("addr").blur();
  refresh();
});
$("new").onclick = () => invoke("new_tab", { url: "https://duckduckgo.com/", profile: $("profile").value }).then(refresh);
$("back").onclick = () => active && invoke("go_back", { label: active });
$("fwd").onclick = () => active && invoke("go_forward", { label: active });
$("reload").onclick = () => active && invoke("reload", { label: active });
$("suspend").onclick = () => active && invoke("suspend_tab", { label: active }).then(refresh);
$("ext").onclick = async () => {
  if (!active) return;
  const list = await invoke("list_extensions", { label: active });
  const pick = prompt(list.map((e, i) => `${i}: ${e.name} (${e.enabled ? "on" : "off"})`).join("\n") + "\n\nOpen popup #:");
  const ext = list[Number(pick)];
  if (ext) invoke("open_extension_popup", { id: ext.id, profile: $("profile").value }).then(refresh);
};

setInterval(refresh, 700);
setInterval(refreshMem, 3000);
refresh();
refreshMem();
