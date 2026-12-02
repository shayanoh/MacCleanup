/** Text fields keep the web view's menu, for Copy and Paste. */
const TEXT = 'textarea, input[type="text"], input[type="search"]';

/** The web view's own menu offers "Reload", which means nothing in an app. */
export function blockPageMenu(): void {
  document.addEventListener("contextmenu", (event) => {
    const target = event.target;
    if (!(target instanceof Element && target.matches(TEXT)))
      event.preventDefault();
  });
}
