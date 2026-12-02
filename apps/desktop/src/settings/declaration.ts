import { bindingKeys, shortcutBindings } from "../keys";
import { SHORTCUT_ACTIONS } from "../i18n/settings";
import { TAURI_SETTINGS, type PickerPreferences } from "../bindings";
import { currentPlatform, type Platform } from "../platform";
import type { InterfaceMessages, MessageId } from "../i18n";

export const PAGES = TAURI_SETTINGS.pages;
export type Page = typeof PAGES[number];

type DeclaredRow = typeof TAURI_SETTINGS.rows[number];
type DeclaredField<K extends PropertyKey, R = DeclaredRow> = R extends Record<K, infer V> ? V : never;
export type NativeSetting = DeclaredField<"native">;
type Preference = DeclaredField<"preference">;
type Capability = DeclaredField<"capability">;

export type SettingRow = {
  id: DeclaredRow["id"]; page: Page; label: MessageId; description: MessageId;
  control?: DeclaredField<"control">; capability: Capability;
  options?: readonly { value: string | boolean; label: MessageId; currentOnly?: boolean }[];
  group?: MessageId; section?: string; note?: MessageId; keywords?: MessageId;
  preference?: Preference; native?: NativeSetting; default?: string | boolean;
};
export const ROWS: readonly SettingRow[] = TAURI_SETTINGS.rows;

const REPORTED = { speaking: true } satisfies Record<Exclude<keyof PickerPreferences, Preference>, true>;

export function isKnownPreference(key: string): boolean {
  return Object.hasOwn(REPORTED, key) || ROWS.some((row) => row.preference === key);
}

export function supportsRow(row: SearchRow, platform: Platform, canPaste: boolean): boolean {
  switch (row.capability) {
    case "always": return true;
    case "menu-bar": return platform === "macos";
    case "native-paste": return canPaste;
  }
}

/** Search and rendering read the same descriptions. */
export function rowDetails(id: SettingRow["id"], text: InterfaceMessages["text"]) {
  const row = ROWS.find((row) => row.id === id)!;
  const platform = currentPlatform();
  return { label: text(row.label, { platform }), description: text(row.description, { platform }) };
}

/** What Settings search looks through: every setting, and each fixed key, whose
 * row is the key itself and needs no help line. */
export type SearchRow = Omit<SettingRow, "description" | "id"> & { id: string; description?: MessageId };
/** Fixed keyboard rows share their definitions with the rendered catalogue. */
export function settingsRows(enterPastes: boolean): readonly SearchRow[] {
  return [...ROWS, ...shortcutBindings(enterPastes).filter((binding) => bindingKeys(binding, currentPlatform() === "macos").length).map((binding): SearchRow => ({
    id: `key-${binding.action}`, page: "shortcuts", capability: "always", label: binding.label ?? SHORTCUT_ACTIONS[binding.action],
  }))];
}
