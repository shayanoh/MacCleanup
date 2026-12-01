import { readFileSync } from "node:fs";
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// The browser tests serve the page with the policy the app uses.
const conf = JSON.parse(readFileSync("../tauri.conf.json", "utf8"));
const csp: string = conf.app.security.csp;

// The page is served by Tauri from `dist/` (committed, so `cargo install`
// needs no Node). Relative URLs keep it working from any origin.
export default defineConfig({
  plugins: [svelte()],
  base: "./",
  build: { outDir: "dist", emptyOutDir: true, target: "safari16" },
  preview: { headers: { "Content-Security-Policy": csp } },
});
