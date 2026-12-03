/** Nothing moves with `--no-animation` or when macOS asks for less motion. */
export const motionOff = (animate: boolean) =>
  !animate || matchMedia("(prefers-reduced-motion: reduce)").matches;
