// Renders icons/icon.svg into the PNGs and icon.icns (macOS: needs iconutil).
//   mkdir /tmp/pw && cd /tmp/pw && pnpm add @playwright/test && pnpm exec playwright install chromium
//   PLAYWRIGHT_DIR=/tmp/pw node scripts/make-icons.mjs
// (the icons are committed; run this only when icons/icon.svg changes)
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, mkdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname;
const dir = process.env.PLAYWRIGHT_DIR;
if (!dir) {
  throw new Error(
    "set PLAYWRIGHT_DIR to a folder where @playwright/test is installed",
  );
}
const { chromium } = createRequire(join(dir, "package.json"))(
  "@playwright/test",
);
const svg = readFileSync(join(root, "icons/icon.svg"), "utf8");
const set = join(mkdtempSync(join(tmpdir(), "mc-icon-")), "icon.iconset");
mkdirSync(set);

const browser = await chromium.launch();
for (const size of [16, 32, 128, 256, 512]) {
  for (const scale of [1, 2]) {
    const px = size * scale;
    const page = await browser.newPage({ viewport: { width: px, height: px } });
    await page.setContent(
      `<body style="margin:0">${svg.replace('width="1024" height="1024"', `width="${px}" height="${px}" style="display:block"`)}</body>`,
    );
    const suffix = scale === 2 ? "@2x" : "";
    await page.screenshot({
      path: join(set, `icon_${size}x${size}${suffix}.png`),
      omitBackground: true,
    });
    await page.close();
  }
}
await browser.close();

execFileSync("iconutil", [
  "-c",
  "icns",
  set,
  "-o",
  join(root, "icons/icon.icns"),
]);
for (const [from, to] of [
  ["icon_512x512@2x.png", "icon.png"],
  ["icon_32x32.png", "32x32.png"],
  ["icon_128x128.png", "128x128.png"],
  ["icon_128x128@2x.png", "128x128@2x.png"],
]) {
  copyFileSync(join(set, from), join(root, "icons", to));
}
console.log("icons written");
