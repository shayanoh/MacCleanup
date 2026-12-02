/** 16x16 stroke icons, as in the approved mockup. */
export const ICONS = {
  home: "M3 8.5 8 4l5 4.5V13H3z",
  explorer:
    "M2 5.5A1.5 1.5 0 0 1 3.5 4H6l1.5 1.5h5A1.5 1.5 0 0 1 14 7v4.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z",
  leftovers: "M3 4h10M6 4V3h4v1M4.5 4l.6 8.5h5.8L11.5 4",
  uninstall: "M3 3h4v4H3zM9 3h4v4H9zM3 9h4v4H3zM9.5 9.5l3 3M12.5 9.5l-3 3",
  caches: "M8 3 2.5 6 8 9l5.5-3zM2.5 9 8 12l5.5-3",
  runtimes: "M5 5h6v6H5zM7 3v2M9 3v2M7 11v2M9 11v2M3 7h2M3 9h2M11 7h2M11 9h2",
  docker:
    "M2.5 6.5h11v5a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5zM4 6.5V4.5h2.5v2M6.5 4.5H9v2",
  time: "M8 3.5a4.5 4.5 0 1 1-4.2 3M3 3.5v3h3M8 6v2.5l1.5 1",
  held: "M2.5 4h11v2.5h-11zM3.5 6.5V12h9V6.5M6.5 9h3",
  up: "M8 13V3.5M3.5 8 8 3.5 12.5 8",
  open: "M6 3.5 10.5 8 6 12.5",
  folder:
    "M2 5.5A1.5 1.5 0 0 1 3.5 4H6l1.5 1.5h5A1.5 1.5 0 0 1 14 7v4.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z",
  file: "M4 2.5h5l3 3v8H4zM9 2.5v3h3",
  command: "M3.5 5 6.5 8l-3 3M8 11.5h4.5",
  info: "M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11zM8 7.3v3.7M8 5v.2",
} as const;

export type IconName = keyof typeof ICONS;
