import { Autocomplete, PasswordInput, Select, TextInput } from "@mantine/core";
import { text } from "../text";
import type { Effort, Settings } from "./backend";
import { suggestionFilter } from "./suggestionFilter";

// The first one is the default.
export const MODELS = [
  "claude-opus-5-5",
  "claude-sonnet-5-5",
  "claude-haiku-5-5",
];

const EFFORTS: Effort[] = ["low", "medium", "high", "xhigh", "max"];

interface ClaudePageProps {
  settings: Settings;
  onChange: (settings: Settings) => void;
  apiKey: string;
  onApiKeyChange: (apiKey: string) => void;
}

export function ClaudePage({
  settings,
  onChange,
  apiKey,
  onApiKeyChange,
}: ClaudePageProps) {
  return (
    <>
      <PasswordInput
        label={text.apiKey}
        value={apiKey}
        onChange={(event) => onApiKeyChange(event.currentTarget.value)}
      />
      <TextInput
        label={text.baseUrl}
        placeholder="https://api.anthropic.com"
        value={settings.baseUrl}
        onChange={(event) =>
          onChange({ ...settings, baseUrl: event.currentTarget.value })
        }
      />
      <Autocomplete
        label={text.model}
        data={MODELS}
        filter={suggestionFilter}
        value={settings.model}
        onChange={(model) => onChange({ ...settings, model })}
      />
      <Select
        label={text.effort}
        data={EFFORTS}
        allowDeselect={false}
        value={settings.effort}
        onChange={(effort) => effort && onChange({ ...settings, effort })}
      />
    </>
  );
}
