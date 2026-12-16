import { invoke } from "@tauri-apps/api/core";
import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";

export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

export interface Preference {
  enabled: boolean;
  text: string;
}

export interface Settings {
  baseUrl: string;
  model: string;
  effort: Effort;
  languages: { native: string; first: string; second: string };
  fonts: {
    native: string[];
    first: string[];
    second: string[];
    other: string[];
  };
  autoFonts: boolean;
  // Null follows the built-in default.
  systemPrompt: string | null;
  preferences: Preference[];
  furigana: boolean;
  // A source missing from the map is enabled.
  snipSources: Record<string, boolean>;
}

export interface SnipSource {
  id: string;
  name: string;
  command: string;
}

// A language name as the prompts use it, and the language's name for itself.
export interface Language {
  name: string;
  endonym: string;
}

export interface SettingsData {
  settings: Settings;
  apiKey: string;
  launchAtStartup: boolean;
  defaultSystemPrompt: string;
  installedFonts: string[];
  languageCatalog: Language[];
  snipSources: SnipSource[];
}

export async function loadSettingsData(): Promise<SettingsData> {
  const [
    settings,
    apiKey,
    launchAtStartup,
    defaultSystemPrompt,
    installedFonts,
    languageCatalog,
    snipSources,
  ] = await Promise.all([
    invoke<Settings>("load_settings"),
    invoke<string>("load_api_key"),
    isEnabled(),
    invoke<string>("default_system_prompt"),
    invoke<string[]>("installed_fonts"),
    invoke<Language[]>("language_catalog"),
    invoke<SnipSource[]>("snip_sources"),
  ]);
  return {
    settings,
    apiKey,
    launchAtStartup,
    defaultSystemPrompt,
    installedFonts,
    languageCatalog,
    snipSources,
  };
}

export async function saveSettingsData(
  settings: Settings,
  apiKey: string,
  launchAtStartup: boolean,
) {
  await Promise.all([
    invoke("save_settings", { settings }),
    invoke("save_api_key", { key: apiKey }),
    setLaunchAtStartup(launchAtStartup),
  ]);
}

async function setLaunchAtStartup(enabled: boolean) {
  if ((await isEnabled()) !== enabled) {
    await (enabled ? enable() : disable());
  }
}
