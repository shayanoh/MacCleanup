import { expect, test as base, type Page } from "@playwright/test";
import { sample } from "../src/transport.fake";
import type { ReviewView, Snapshot } from "../src/types";

/** Every test also fails on a page error or a policy violation. */
export const test = base.extend<{ clean: void }>({
  clean: [
    async ({ page }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (e) => problems.push(String(e)));
      page.on("console", (m) => {
        if (m.type() === "error") problems.push(m.text());
      });
      await use();
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});
export { expect };

export const snap = (patch: Partial<Snapshot> = {}): Snapshot => ({
  ...structuredClone(sample),
  seq: 2,
  ...patch,
});

export const push = (page: Page, s: Snapshot) =>
  page.evaluate((next) => window.__fake?.push(next), s);

export const sent = (page: Page) => page.evaluate(() => window.__fake?.sent);

type ReviewDialog = {
  id: number;
  needs_y: boolean;
  kind: "review";
} & ReviewView;

export const review = (
  patch: Partial<ReviewView> = {},
  id = 7,
): ReviewDialog => ({
  id,
  needs_y: false,
  kind: "review",
  items: [
    {
      path: "/Users/demo/.cargo",
      size: 1,
      disk: 12_000_000_000,
      safety: "safe",
      needs_admin: false,
    },
  ],
  more: 0,
  commands: [],
  size: 1,
  disk: 12_000_000_000,
  frees: 12_000_000_000,
  free_now: 120_000_000_000,
  problems: [],
  commands_shown: false,
  ...patch,
});

export const command = (n: number) => ({
  tool: "pnpm",
  line: `pnpm store prune ${n}`,
  program: "/opt/pnpm",
  up_to: 1000,
  warn: null,
  can_force: false,
  force: false,
});
