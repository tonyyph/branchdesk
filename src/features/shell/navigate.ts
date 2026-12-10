import type { View } from "../session/session";

const EVENT = "branchdesk:go";

/** For empty states inside a view: "Go to Compare" without threading callbacks. */
export function goToView(view: View): void {
  window.dispatchEvent(new CustomEvent<View>(EVENT, { detail: view }));
}

export function onGoToView(handler: (view: View) => void): () => void {
  const h = (e: Event) => handler((e as CustomEvent<View>).detail);
  window.addEventListener(EVENT, h);
  return () => window.removeEventListener(EVENT, h);
}
