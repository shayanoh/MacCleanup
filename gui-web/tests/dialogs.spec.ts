import { command, expect, push, review, sent, snap, test, tray } from "./app";

test("a new dialog has no focused button: return and space do nothing", async ({
  page,
}) => {
  await page.goto("/");
  await push(page, snap({ dialog: review() }));
  await expect(page.getByRole("dialog")).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.press(" ");
  expect(await sent(page)).toEqual([]);
  await page.keyboard.press("Escape");
  expect(await sent(page)).toEqual([{ type: "cancel" }]);
});

test("commands must be seen before confirm; reaching the end reports once", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 600 });
  await page.goto("/");
  const commands = Array.from({ length: 12 }, (_, i) => command(i));
  const dialog = review({ commands });
  await push(page, snap({ dialog }));
  const go = page.getByRole("button", { name: "Move to “To Be Deleted”" });
  await expect(go).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Delete for good…" }),
  ).toBeDisabled();
  expect(await sent(page)).toEqual([]);
  await page.locator(".sheet .body").evaluate((el) => (el.scrollTop = 9999));
  await expect
    .poll(() => sent(page))
    .toEqual([{ type: "commands_shown", dialog: 7 }]);
  await push(page, snap({ dialog: { ...dialog, commands_shown: true } }));
  await go.click();
  expect(await sent(page)).toEqual([
    { type: "commands_shown", dialog: 7 },
    { type: "confirm", dialog: 7 },
  ]);
});

test("delete for good is a second step", async ({ page }) => {
  await page.goto("/");
  await push(page, snap({ dialog: review() }));
  await page.getByRole("button", { name: "Delete for good…" }).click();
  await push(
    page,
    snap({ dialog: { ...review({}, 8), kind: "irreversible", needs_y: true } }),
  );
  await page
    .getByRole("button", { name: "Delete for good", exact: true })
    .click();
  expect(await sent(page)).toEqual([
    { type: "to_irreversible", dialog: 7 },
    { type: "confirm", dialog: 8 },
  ]);
});

test("tab stays in the dialog", async ({ page }) => {
  await page.goto("/");
  await push(page, snap({ dialog: review() }));
  for (let i = 0; i < 8; i++) {
    await page.keyboard.press("Tab");
    expect(
      await page.evaluate(() => !!document.activeElement?.closest(".app")),
    ).toBe(false);
  }
});

test("progress, result, quit warning and manual dialogs", async ({ page }) => {
  await page.goto("/");
  await push(
    page,
    snap({
      dialog: {
        id: 1,
        needs_y: false,
        kind: "deleting",
        phase: "command",
        done: 1,
        total: 3,
        disk: 1,
        of: 4,
        current: "/Users/demo/x",
        last_line: "waiting for the lock",
        running: "3s",
        hint: null,
        cancelling: false,
      },
    }),
  );
  await expect(page.getByRole("dialog")).toContainText("waiting for the lock");
  await page.getByRole("button", { name: "Cancel" }).click();
  await push(
    page,
    snap({
      dialog: {
        id: 2,
        needs_y: false,
        kind: "finish",
        moved: 5_000_000,
        emptied: 0,
        freed: 0,
        free_before: 1,
        free_after: 2,
        settling: false,
        failures: 0,
        first_failure: null,
        commands: [],
        can_retry: false,
        vm_disk: null,
      },
    }),
  );
  await expect(
    page.getByRole("heading", { name: "Moved 5.0 MB" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Done" }).click();
  await push(
    page,
    snap({
      dialog: {
        id: 3,
        needs_y: true,
        kind: "quit_warning",
        count: 2,
        disk: 10,
      },
    }),
  );
  await page.getByRole("button", { name: "Stay" }).click();
  await page.getByRole("button", { name: "Quit anyway" }).click();
  await push(
    page,
    snap({
      dialog: {
        id: 4,
        needs_y: false,
        kind: "manual",
        reason: "The password prompt was cancelled.",
        lines: ["sudo mv a b"],
        copied: false,
      },
    }),
  );
  await page.getByRole("button", { name: "Copy" }).click();
  await page.getByRole("button", { name: "I ran the commands" }).click();
  expect(await sent(page)).toEqual([
    { type: "cancel" },
    { type: "confirm", dialog: 2 },
    { type: "cancel" },
    { type: "confirm", dialog: 3 },
    { type: "manual_copy" },
    { type: "manual_ran" },
  ]);
});

test("To Be Deleted lists items and offers restore, delete and empty", async ({
  page,
}) => {
  await page.goto("/");
  await page.getByRole("button", { name: /^To Be Deleted/ }).click();
  await push(
    page,
    snap({
      screen: "tobedeleted",
      held: {
        disk: 4096,
        items: [
          {
            id: "3:0",
            name: "old",
            original: "/Users/demo/old",
            size: 1,
            disk: 4096,
            deleted_at: 1_700_000_000,
          },
        ],
      },
    }),
  );
  await page.getByRole("button", { name: "Restore" }).click();
  await page.getByRole("button", { name: "Delete for good…" }).click();
  await page.getByRole("button", { name: "Empty “To Be Deleted”…" }).click();
  expect(await sent(page)).toEqual([
    { type: "show", page: "tobedeleted" },
    { type: "restore", id: "3:0" },
    { type: "ask_delete_forever", id: "3:0" },
    { type: "ask_empty_all" },
  ]);
});

test("a command says which install runs it", async ({ page }) => {
  await page.goto("/");
  await push(page, snap({ dialog: review({ commands: [command(1)] }) }));
  await expect(page.getByRole("dialog")).toContainText("via /opt/pnpm");
});

test("a run of commands only is not called a move", async ({ page }) => {
  await page.goto("/");
  const outcome = (ok: boolean) => ({
    line: `pnpm store prune ${ok}`,
    ok,
    cancelled: false,
    note: "",
    hint: null,
  });
  await push(
    page,
    snap({
      dialog: {
        id: 9,
        needs_y: false,
        kind: "finish",
        moved: 0,
        emptied: 0,
        freed: 0,
        free_before: 1,
        free_after: 2,
        settling: false,
        failures: 0,
        first_failure: null,
        commands: [outcome(true), outcome(false)],
        can_retry: false,
        vm_disk: null,
      },
    }),
  );
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("heading", { name: "Commands finished" }),
  ).toBeVisible();
  await expect(dialog).toContainText("1 of 2 succeeded");
  await expect(dialog).not.toContainText("To Be Deleted");
});

const docker = (patch = {}) => ({
  frees: 1_460_000_000,
  items: 2,
  trim: 42_700_000_000,
  only: true,
  ...patch,
});

test("a docker review counts what is freed inside docker", async ({ page }) => {
  await page.goto("/");
  const dialog = review({
    items: [],
    commands: [command(1)],
    frees: 0,
    commands_shown: true,
    docker: docker(),
  });
  await push(page, snap({ dialog }));
  const recap = page.locator(".sheet .recap");
  await expect(recap).toContainText("1.5 GB");
  await expect(recap).toContainText("freed inside Docker");
  await expect(recap).toContainText("Docker items");
  await expect(recap).not.toContainText("free after cleaning");
});

test("a review with folders and docker shows both", async ({ page }) => {
  await page.goto("/");
  await push(
    page,
    snap({ dialog: review({ docker: docker({ only: false, items: 1 }) }) }),
  );
  const recap = page.locator(".sheet .recap");
  await expect(recap).toContainText("free after cleaning");
  await expect(recap).toContainText("freed inside Docker");
});

test("a review docker would refuse cannot be confirmed", async ({ page }) => {
  await page.goto("/");
  const dialog = review({
    commands: [command(1)],
    commands_shown: true,
    problems: ["pg is held by container(s) old that are not marked"],
  });
  await push(page, snap({ dialog }));
  await expect(page.getByRole("dialog")).toContainText("held by container(s)");
  await expect(page.getByRole("dialog")).toContainText(
    "Cancel, then mark the containers it needs",
  );
  for (const name of ["Move to “To Be Deleted”", "Delete for good…"])
    await expect(page.getByRole("button", { name })).toBeDisabled();
  await expect(page.getByRole("button", { name: "Cancel" })).toBeEnabled();
});

test("the result says what the vm disk file takes now", async ({ page }) => {
  await page.goto("/");
  await push(
    page,
    snap({
      dialog: {
        id: 4,
        needs_y: false,
        kind: "finish",
        moved: 0,
        emptied: 0,
        freed: 0,
        free_before: 1,
        free_after: 2,
        settling: false,
        failures: 0,
        first_failure: null,
        commands: [],
        can_retry: false,
        vm_disk: [63_900_000_000, 21_500_000_000],
      },
    }),
  );
  await expect(page.getByRole("dialog")).toContainText(
    "Docker.raw on this Mac: 63.9 GB before, 21.5 GB after",
  );
});

test("docker marks have their own figure in the tray, at any width", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await page.goto("/");
  const region = page.getByRole("region", { name: "Selection" });
  const only = { frees: 0, docker: 2, docker_frees: 1_460_000_000 };
  await push(page, snap({ tray: tray({ marked: 3, trim: 5000, ...only }) }));
  await expect(region.getByText("freed inside Docker")).toBeVisible();
  await expect(
    region.getByText("2 Docker items marked · VM disk trim"),
  ).toBeVisible();
  await expect(region).not.toContainText("becomes");

  const mixed = { ...only, frees: 3_100_000_000 };
  await push(page, snap({ tray: tray({ marked: 4, ...mixed }) }));
  await expect(region).toContainText("+3.1 GB");
  await expect(
    region.getByText("2 items marked · 2 Docker items · 1.5 GB inside Docker"),
  ).toBeVisible();
  await expect(region.getByRole("button", { name: "Review" })).toBeInViewport({
    ratio: 1,
  });

  await push(page, snap({ tray: tray({ marked: 1, frees: 0, trim: 4e10 }) }));
  await expect(region).toContainText("≤ 40.0 GB");
  await expect(region.getByText("VM disk trim marked")).toBeVisible();
});

const snapCommand = (figure: string) => ({
  ...command(1),
  tool: "Time Machine",
  line: "/usr/bin/tmutil deletelocalsnapshots 2026-12-01-090012",
  program: "/usr/bin/tmutil",
  figure,
});
const snapshots = (patch = {}) => ({
  items: 2,
  measured: "2.1 GB - 2.5 GB",
  note: "2 snapshots marked · measured 2.1 GB - 2.5 GB added up",
  only: true,
  ...patch,
});

test("a review of snapshots only counts them and frees nothing of the Mac's", async ({
  page,
}) => {
  await page.goto("/");
  const dialog = review({
    items: [],
    commands: [
      snapCommand("holds about 1.2 GB of its own"),
      snapCommand("size not measured"),
    ],
    frees: 0,
    commands_shown: true,
    snapshots: snapshots(),
  });
  await push(page, snap({ dialog }));
  const recap = page.locator(".sheet .recap");
  await expect(recap).toContainText("snapshots to delete");
  await expect(recap.locator(".gain")).toContainText("2.1 GB - 2.5 GB");
  await expect(recap.locator(".gain")).toContainText("measured, added up");
  await expect(recap).not.toContainText("free after cleaning");
  await expect(recap).not.toContainText("+0");
  const sheet = page.getByRole("dialog");
  await expect(sheet).toContainText(
    "Time Machine: holds about 1.2 GB of its own, via /usr/bin/tmutil",
  );
  await expect(sheet).toContainText("Time Machine: size not measured, via");
  await expect(sheet).not.toContainText("frees up to");
});

test("beside folders the snapshot figure is not the gain", async ({ page }) => {
  await page.goto("/");
  await push(
    page,
    snap({ dialog: review({ snapshots: snapshots({ only: false }) }) }),
  );
  const recap = page.locator(".sheet .recap");
  await expect(recap).toContainText("free after cleaning");
  await expect(recap).toContainText("snapshots to delete");
  await expect(recap).toContainText("measured, added up");
  await expect(recap.locator(".gain")).toHaveCount(1);
  await expect(recap.locator(".gain")).not.toContainText("added up");
});

test("docker and snapshots alone show nothing for the Mac", async ({
  page,
}) => {
  await page.goto("/");
  const dialog = review({
    items: [],
    commands: [command(1), snapCommand("size not measured")],
    frees: 0,
    docker: docker({ items: 1 }),
    snapshots: snapshots({ only: false, items: 1, measured: null }),
  });
  await push(page, snap({ dialog }));
  const recap = page.locator(".sheet .recap");
  await expect(recap).toContainText("freed inside Docker");
  await expect(recap).toContainText("snapshot to delete");
  await expect(recap).not.toContainText("free after cleaning");
});

test("a result says while space is still being released", async ({ page }) => {
  await page.goto("/");
  const finish = (settling: boolean) =>
    snap({
      dialog: {
        id: 5,
        needs_y: false,
        kind: "finish",
        moved: 0,
        emptied: 0,
        freed: 0,
        free_before: 1,
        free_after: 2,
        settling,
        failures: 0,
        first_failure: null,
        commands: [
          { line: "tmutil", ok: true, cancelled: false, note: "", hint: null },
        ],
        can_retry: false,
        vm_disk: null,
      },
    });
  await push(page, finish(true));
  const line = page.locator(".sheet .settling");
  await expect(line).toHaveText("space is being released, updating");
  const box = async () => (await page.locator(".sheet .cmdbox").boundingBox())!;
  // The sheet slides in: measure once it is there.
  // Its own animation only: the spinner inside never finishes.
  await page
    .locator(".sheet")
    .evaluate((el) => Promise.all(el.getAnimations().map((a) => a.finished)));
  const before = await box();
  await push(page, finish(false));
  await expect(line).toHaveText("");
  expect((await box()).y).toBe(before.y);
});

const hint = "Another uv process is using the cache.";

test("a running command says which it is, how long, and why it waits", async ({
  page,
}) => {
  await page.goto("/");
  await push(
    page,
    snap({
      dialog: {
        id: 1,
        needs_y: false,
        kind: "deleting",
        phase: "command",
        done: 0,
        total: 2,
        disk: 0,
        of: 0,
        current: "uv cache clean",
        last_line: "waiting",
        running: "12s",
        hint,
        cancelling: false,
      },
    }),
  );
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("command 1 of 2, running for 12s");
  await expect(dialog).toContainText(hint);
  await expect(dialog).toContainText("retry with --force");
});

test("a command that failed on a lock says so in the result", async ({
  page,
}) => {
  await page.goto("/");
  await push(
    page,
    snap({
      dialog: {
        id: 2,
        needs_y: false,
        kind: "finish",
        moved: 0,
        emptied: 0,
        freed: 0,
        free_before: 1,
        free_after: 1,
        settling: false,
        failures: 0,
        first_failure: null,
        commands: [
          {
            line: "uv cache clean",
            ok: false,
            cancelled: false,
            note: "Timeout when waiting for lock",
            hint,
          },
        ],
        can_retry: false,
        vm_disk: null,
      },
    }),
  );
  await expect(page.getByRole("dialog")).toContainText(hint);
});

test("the quit warning can show what is waiting", async ({ page }) => {
  await page.goto("/");
  await push(
    page,
    snap({
      dialog: {
        id: 3,
        needs_y: true,
        kind: "quit_warning",
        count: 2,
        disk: 10,
      },
    }),
  );
  await page.getByRole("button", { name: "Show “To Be Deleted”" }).click();
  await expect
    .poll(() => sent(page))
    .toEqual([{ type: "cancel" }, { type: "show", page: "tobedeleted" }]);
});
