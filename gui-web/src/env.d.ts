/// <reference types="svelte" />
/// <reference types="vite/client" />

// svelte-check cannot see `.svelte` files from plain `.ts` imports with TypeScript 6.
declare module "*.svelte" {
  import type { Component } from "svelte";
  const component: Component<any>;
  export default component;
}
