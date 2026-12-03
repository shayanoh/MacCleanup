import type { Page } from "@playwright/test";
import { expect, push, sent, snap, test } from "./app";

const finish = (freed: number, animate = true) =>
  snap({
    animate,
    dialog: {
      id: 4,
      needs_y: false,
      kind: "finish",
      moved: 0,
      emptied: freed,
      freed,
      free_before: 1,
      free_after: 1 + freed,
      settling: false,
      failures: 0,
      first_failure: null,
      commands: [],
      can_retry: false,
      vm_disk: null,
    },
  });

const confetti = (page: Page) => page.locator("[data-confetti]");
const running = (page: Page) =>
  page.evaluate(() => document.getAnimations().length);

test("freed space is celebrated, and Done works at once", async ({ page }) => {
  await page.goto("/");
  await push(page, finish(5e9));
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("Congratulations!");
  await expect(dialog).toContainText("You have freed 5.0 GB this session.");
  await expect(confetti(page)).toHaveAttribute("aria-hidden", "true");
  await expect(confetti(page).locator("i")).toHaveCount(60);
  await page.getByRole("button", { name: "Done" }).click({ timeout: 1500 });
  expect(await sent(page)).toContainEqual({ type: "confirm", dialog: 4 });
});

test("nothing freed is said, without confetti", async ({ page }) => {
  await page.goto("/");
  await push(page, finish(0));
  await expect(page.getByRole("dialog")).toContainText("Nothing freed yet.");
  await expect(confetti(page)).toHaveCount(0);
});

for (const how of ["--no-animation", "reduced motion"]) {
  test(`with ${how} nothing moves`, async ({ page }) => {
    const animate = how !== "--no-animation";
    if (animate) await page.emulateMedia({ reducedMotion: "reduce" });
    await page.goto("/");
    await push(page, snap({ animate }));
    const s = snap({ seq: 3, animate });
    s.explorer.path = "/Users/demo/Developer";
    s.explorer.can_go_up = true;
    await push(page, s);
    await expect(page.locator(".path")).toHaveText("/Users/demo/Developer");
    await expect(page.locator(".ghost")).toHaveCount(0);
    expect(await running(page)).toBe(0);
    await push(page, finish(5e9, animate));
    await expect(page.getByRole("dialog")).toContainText(
      "You have freed 5.0 GB this session.",
      { timeout: 300 },
    );
    await expect(confetti(page)).toHaveCount(0);
    expect(await running(page)).toBe(0);
  });
}

test("a page fades in, unless motion is off", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator(".main")).toHaveCSS("animation-name", "arrive");
  await push(page, snap({ animate: false }));
  await expect(page.locator(".main")).toHaveCSS("animation-name", "none");
});
