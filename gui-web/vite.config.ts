import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// The page is served by Tauri from `dist/` (committed, so `cargo install`
// needs no Node). Relative URLs keep it working from any origin.
export default defineConfig({
  plugins: [svelte()],
  base: "./",
  build: { outDir: "dist", emptyOutDir: true, target: "safari16" },
});
