export const isMac = navigator.platform.startsWith("Mac");

/** A key hint written for Windows, in the form this system uses. */
export const hint = (keys: string) => (isMac ? keys.replace("Ctrl+", "⌘+") : keys);
