import { Autocomplete, Group, type OptionsFilter, Text } from "@mantine/core";
import { text } from "../text";
import type { Language, Settings } from "./backend";
import { suggestionFilter } from "./suggestionFilter";

const LANGUAGES = ["native", "first", "second"] as const;

interface LanguagesPageProps {
  settings: Settings;
  onChange: (settings: Settings) => void;
  catalog: Language[];
}

export function LanguagesPage({
  settings,
  onChange,
  catalog,
}: LanguagesPageProps) {
  const endonyms = new Map(catalog.map((l) => [l.name, l.endonym]));
  const names = catalog.map((l) => l.name);
  // A language is also found by its name for itself.
  const filter: OptionsFilter = (input) => {
    const query = input.search.trim().toLowerCase();
    const byName = suggestionFilter(input);
    return byName.length > 0
      ? byName
      : input.options.filter((option) =>
          endonyms
            .get("value" in option ? option.value : "")
            ?.toLowerCase()
            .includes(query),
        );
  };
  return LANGUAGES.map((key) => (
    <Autocomplete
      key={key}
      label={text.languages[key]}
      description={text.languageHints[key]}
      data={names}
      filter={filter}
      renderOption={({ option }) => (
        <Group justify="space-between" wrap="nowrap" w="100%">
          <Text size="sm">{option.value}</Text>
          <Text size="sm" c="dimmed">
            {endonyms.get(option.value)}
          </Text>
        </Group>
      )}
      value={settings.languages[key]}
      onChange={(name) =>
        onChange({
          ...settings,
          languages: { ...settings.languages, [key]: name },
        })
      }
    />
  ));
}
