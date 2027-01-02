import type { ReactNode } from "react";

/** A page the private build adds to the app. */
export interface UiExtensionPage {
  /** The route path, without a leading slash (like `devices`). */
  path: string;
  /** The nav link's text. */
  label: string;
  /** Nav links for extension pages sort by this, ascending, after the built-in links. */
  navOrder: number;
  element: ReactNode;
}

/**
 * The pages to add. Empty in the public build: the private build replaces this
 * module by setting `NL_UI_EXTENSIONS` (see vite.config.ts). Import it as
 * `@netlantern/extensions`.
 */
export const extensionPages: UiExtensionPage[] = [];

/** A range the recorder screen offers. The public build offers 24 hours only. */
export interface RecorderRange {
  id: string;
  label: string;
  ms: number;
}
export const recorderRanges: RecorderRange[] = [
  { id: "24h", label: "Last 24 hours", ms: 86_400_000 },
];

/** Extra controls in the recorder screen's header (the private build's report export). Empty here. */
export const recorderActions: ReactNode[] = [];

/** The edition's name, shown in the sidebar and the page title. */
export const productName = "Net Lantern";
