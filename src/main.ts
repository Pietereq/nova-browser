import { mount } from "svelte";
import "./lib/theme.css";
import App from "./App.svelte";
import { logToApp } from "./lib/api";

window.addEventListener("error", (e) => void logToApp("error", `${e.message} @ ${e.filename}:${e.lineno}`));
window.addEventListener("unhandledrejection", (e) => void logToApp("error", `unhandled rejection: ${String(e.reason)}`));

const target = document.getElementById("app");
if (!target) throw new Error("#app missing");
export default mount(App, { target });
