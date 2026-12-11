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
