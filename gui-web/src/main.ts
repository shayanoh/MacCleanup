import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";
import { blockPageMenu } from "./contextmenu";
import { fakeTransport } from "./transport.fake";
import { tauriTransport } from "./transport.tauri";

const target = document.getElementById("app");
if (!target) throw new Error("#app is missing from index.html");
blockPageMenu();

// Inside the app Tauri defines this; in a browser the page runs on the fake.
const inTauri = "__TAURI_INTERNALS__" in window;
export default mount(App, {
  target,
  props: { transport: inTauri ? tauriTransport : fakeTransport() },
});
