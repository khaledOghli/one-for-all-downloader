import "@fontsource-variable/mona-sans/wdth.css";
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";

if ("serviceWorker" in navigator && !("__TAURI_INTERNALS__" in window) && import.meta.env.PROD) void navigator.serviceWorker.register("/sw.js").catch(() => {});

const target = document.getElementById("app");
if (!target) throw new Error("#app is missing");
mount(App, { target });
