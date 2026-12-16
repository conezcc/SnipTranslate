import { Button, Divider, Group, ScrollArea, Stack, Tabs } from "@mantine/core";
import { useHotkeys } from "@mantine/hooks";
import {
  IconAdjustmentsHorizontal,
  IconMessage2,
  IconSparkles,
  IconTypography,
  IconWorld,
} from "@tabler/icons-react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type ReactNode, use, useState } from "react";
import { text } from "../text";
import { type Settings, type SettingsData, saveSettingsData } from "./backend";
import { ClaudePage, MODELS } from "./ClaudePage";
import { FontsPage } from "./FontsPage";
import { GeneralPage } from "./GeneralPage";
import { LanguagesPage } from "./LanguagesPage";
import { PromptsPage } from "./PromptsPage";

export function SettingsApp({ data }: { data: Promise<SettingsData> }) {
  const initial = use(data);
  const [settings, setSettings] = useState(initial.settings);
  const [apiKey, setApiKey] = useState(initial.apiKey);
  const [launchAtStartup, setLaunchAtStartup] = useState(
    initial.launchAtStartup,
  );

  const close = () => getCurrentWindow().close();
  const save = async () => {
    await saveSettingsData(
      toSaved(settings, initial.defaultSystemPrompt),
      apiKey.trim(),
      launchAtStartup,
    );
    await close();
  };
  useHotkeys([["Escape", close]]);

  return (
    <Stack h="100vh" gap={0}>
      <Tabs
        orientation="vertical"
        defaultValue="claude"
        flex={1}
        mih={0}
        styles={{ tabLabel: { textAlign: "start" } }}
      >
        <Tabs.List w={160} pt="md">
          <Tabs.Tab value="claude" leftSection={<IconSparkles size={16} />}>
            {text.pages.claude}
          </Tabs.Tab>
          <Tabs.Tab value="languages" leftSection={<IconWorld size={16} />}>
            {text.pages.languages}
          </Tabs.Tab>
          <Tabs.Tab value="fonts" leftSection={<IconTypography size={16} />}>
            {text.pages.fonts}
          </Tabs.Tab>
          <Tabs.Tab value="prompts" leftSection={<IconMessage2 size={16} />}>
            {text.pages.prompts}
          </Tabs.Tab>
          <Tabs.Tab
            value="general"
            leftSection={<IconAdjustmentsHorizontal size={16} />}
          >
            {text.pages.general}
          </Tabs.Tab>
        </Tabs.List>
        <Page value="claude">
          <ClaudePage
            settings={settings}
            onChange={setSettings}
            apiKey={apiKey}
            onApiKeyChange={setApiKey}
          />
        </Page>
        <Page value="languages">
          <LanguagesPage
            settings={settings}
            onChange={setSettings}
            catalog={initial.languageCatalog}
          />
        </Page>
        <Page value="fonts">
          <FontsPage
            settings={settings}
            onChange={setSettings}
            installedFonts={initial.installedFonts}
          />
        </Page>
        <Page value="prompts">
          <PromptsPage
            settings={settings}
            onChange={setSettings}
            defaultSystemPrompt={initial.defaultSystemPrompt}
          />
        </Page>
        <Page value="general">
          <GeneralPage
            settings={settings}
            onChange={setSettings}
            snipSources={initial.snipSources}
            launchAtStartup={launchAtStartup}
            onLaunchAtStartupChange={setLaunchAtStartup}
          />
        </Page>
      </Tabs>
      <Divider />
      <Group justify="flex-end" gap="sm" p="sm">
        <Button variant="default" onClick={close}>
          {text.cancel}
        </Button>
        <Button onClick={save}>{text.save}</Button>
      </Group>
    </Stack>
  );
}

function Page({ value, children }: { value: string; children: ReactNode }) {
  return (
    <Tabs.Panel value={value} miw={0}>
      <ScrollArea h="100%" scrollbars="y">
        <Stack gap="lg" p="lg" maw={640}>
          {children}
        </Stack>
      </ScrollArea>
    </Tabs.Panel>
  );
}

// Trimmed names without empty entries; a system prompt equal to the default is left to follow app updates.
function toSaved(settings: Settings, defaultSystemPrompt: string): Settings {
  const { languages, fonts, systemPrompt } = settings;
  const picked = (chain: string[]) => chain.filter((font) => font !== "");
  return {
    ...settings,
    baseUrl: settings.baseUrl.trim(),
    model: settings.model.trim() || MODELS[0],
    languages: {
      native: languages.native.trim(),
      first: languages.first.trim(),
      second: languages.second.trim(),
    },
    fonts: {
      native: picked(fonts.native),
      first: picked(fonts.first),
      second: picked(fonts.second),
      other: picked(fonts.other),
    },
    systemPrompt: systemPrompt === defaultSystemPrompt ? null : systemPrompt,
    preferences: settings.preferences.filter((p) => p.text.trim() !== ""),
  };
}
