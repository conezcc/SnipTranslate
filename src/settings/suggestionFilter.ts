import type { ComboboxItem, OptionsFilter } from "@mantine/core";

// While the text is one of the options, all options are offered so another can be picked without clearing it.
export const suggestionFilter: OptionsFilter = ({ options, search }) => {
  const query = search.trim().toLowerCase();
  const items = options as ComboboxItem[];
  return items.some((item) => item.label.toLowerCase() === query)
    ? items
    : items.filter((item) => item.label.toLowerCase().includes(query));
};
