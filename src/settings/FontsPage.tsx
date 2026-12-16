import {
  ActionIcon,
  Button,
  Fieldset,
  Group,
  Select,
  Stack,
  Switch,
  Text,
} from "@mantine/core";
import {
  IconArrowDown,
  IconArrowUp,
  IconPlus,
  IconX,
} from "@tabler/icons-react";
import { text } from "../text";
import type { Settings } from "./backend";

const CHAINS = ["native", "first", "second", "other"] as const;

interface FontsPageProps {
  settings: Settings;
  onChange: (settings: Settings) => void;
  installedFonts: string[];
}

export function FontsPage({
  settings,
  onChange,
  installedFonts,
}: FontsPageProps) {
  return (
    <>
      <Switch
        label={text.autoFonts}
        description={text.autoFontsHint}
        checked={settings.autoFonts}
        onChange={(event) =>
          onChange({ ...settings, autoFonts: event.currentTarget.checked })
        }
      />
      <Fieldset variant="unstyled" disabled={settings.autoFonts}>
        <Stack gap="lg">
          {CHAINS.map((key) => (
            <FontChain
              key={key}
              title={text.languages[key]}
              language={key === "other" ? undefined : settings.languages[key]}
              fonts={settings.fonts[key]}
              installedFonts={installedFonts}
              onChange={(fonts) =>
                onChange({
                  ...settings,
                  fonts: { ...settings.fonts, [key]: fonts },
                })
              }
            />
          ))}
        </Stack>
      </Fieldset>
    </>
  );
}

interface FontChainProps {
  title: string;
  language?: string;
  // An empty name is an entry not picked yet.
  fonts: string[];
  installedFonts: string[];
  onChange: (fonts: string[]) => void;
}

function FontChain({
  title,
  language,
  fonts,
  installedFonts,
  onChange,
}: FontChainProps) {
  const swap = (a: number, b: number) =>
    onChange(
      fonts.map((font, i) => (i === a ? fonts[b] : i === b ? fonts[a] : font)),
    );

  return (
    <Stack gap="xs">
      <Group justify="space-between">
        <Group gap="xs">
          <Text size="sm" fw={500}>
            {title}
          </Text>
          <Text size="sm" c="dimmed">
            {language}
          </Text>
        </Group>
        <Button
          variant="subtle"
          size="xs"
          leftSection={<IconPlus size={14} />}
          onClick={() => onChange([...fonts, ""])}
        >
          {text.addFont}
        </Button>
      </Group>
      {fonts.map((font, index) => (
        <Group key={index} gap={4} wrap="nowrap">
          <Select
            flex={1}
            searchable
            allowDeselect={false}
            placeholder={text.chooseFont}
            data={installedFonts}
            value={font || null}
            onChange={(name) =>
              onChange(fonts.map((f, i) => (i === index ? (name ?? "") : f)))
            }
            renderOption={({ option }) => (
              <Text size="sm" ff={`"${option.value}"`}>
                {option.label}
              </Text>
            )}
          />
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={text.moveUp}
            disabled={index === 0}
            onClick={() => swap(index, index - 1)}
          >
            <IconArrowUp size={16} />
          </ActionIcon>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={text.moveDown}
            disabled={index === fonts.length - 1}
            onClick={() => swap(index, index + 1)}
          >
            <IconArrowDown size={16} />
          </ActionIcon>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={text.remove}
            onClick={() => onChange(fonts.filter((_, i) => i !== index))}
          >
            <IconX size={16} />
          </ActionIcon>
        </Group>
      ))}
    </Stack>
  );
}
