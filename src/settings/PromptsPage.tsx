import {
  ActionIcon,
  Button,
  Code,
  Group,
  Stack,
  Switch,
  Text,
  Textarea,
} from "@mantine/core";
import { IconPlus, IconRestore, IconX } from "@tabler/icons-react";
import { text } from "../text";
import type { Preference, Settings } from "./backend";

const PLACEHOLDERS = ["native", "first", "second", "target"] as const;

interface PromptsPageProps {
  settings: Settings;
  onChange: (settings: Settings) => void;
  defaultSystemPrompt: string;
}

export function PromptsPage({
  settings,
  onChange,
  defaultSystemPrompt,
}: PromptsPageProps) {
  const systemPrompt = settings.systemPrompt ?? defaultSystemPrompt;
  const { preferences } = settings;
  const setPreferences = (preferences: Preference[]) =>
    onChange({ ...settings, preferences });
  const setPreference = (index: number, preference: Partial<Preference>) =>
    setPreferences(
      preferences.map((p, i) => (i === index ? { ...p, ...preference } : p)),
    );

  return (
    <>
      <Stack gap="xs">
        <Group justify="space-between">
          <Text size="sm" fw={500}>
            {text.systemPrompt}
          </Text>
          <Button
            variant="subtle"
            size="xs"
            leftSection={<IconRestore size={14} />}
            disabled={systemPrompt === defaultSystemPrompt}
            onClick={() => onChange({ ...settings, systemPrompt: null })}
          >
            {text.restoreDefault}
          </Button>
        </Group>
        <Textarea
          autosize
          minRows={6}
          value={systemPrompt}
          onChange={(event) =>
            onChange({ ...settings, systemPrompt: event.currentTarget.value })
          }
        />
        <Group gap="md">
          {PLACEHOLDERS.map((key) => (
            <Group key={key} gap={6}>
              <Code>{`{${key}}`}</Code>
              <Text size="xs" c="dimmed">
                {text.languages[key]}
              </Text>
            </Group>
          ))}
        </Group>
      </Stack>
      <Stack gap="xs">
        <Group justify="space-between">
          <Text size="sm" fw={500}>
            {text.preferences}
          </Text>
          <Button
            variant="subtle"
            size="xs"
            leftSection={<IconPlus size={14} />}
            onClick={() =>
              setPreferences([...preferences, { enabled: true, text: "" }])
            }
          >
            {text.addPreference}
          </Button>
        </Group>
        {preferences.map((preference, index) => (
          <Group key={index} gap="xs" wrap="nowrap">
            <Switch
              checked={preference.enabled}
              onChange={(event) =>
                setPreference(index, { enabled: event.currentTarget.checked })
              }
            />
            <Textarea
              flex={1}
              autosize
              placeholder={text.preferencePlaceholder}
              opacity={preference.enabled ? 1 : 0.6}
              value={preference.text}
              onChange={(event) =>
                setPreference(index, { text: event.currentTarget.value })
              }
            />
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={text.remove}
              onClick={() =>
                setPreferences(preferences.filter((_, i) => i !== index))
              }
            >
              <IconX size={16} />
            </ActionIcon>
          </Group>
        ))}
      </Stack>
    </>
  );
}
