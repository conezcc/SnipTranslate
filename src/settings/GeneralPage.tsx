import { ActionIcon, Code, CopyButton, Switch, Tooltip } from "@mantine/core";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { text } from "../text";
import type { Settings, SnipSource } from "./backend";

interface GeneralPageProps {
  settings: Settings;
  onChange: (settings: Settings) => void;
  snipSources: SnipSource[];
  launchAtStartup: boolean;
  onLaunchAtStartupChange: (enabled: boolean) => void;
}

export function GeneralPage({
  settings,
  onChange,
  snipSources,
  launchAtStartup,
  onLaunchAtStartupChange,
}: GeneralPageProps) {
  return (
    <>
      <Switch
        label={text.furigana}
        checked={settings.furigana}
        onChange={(event) =>
          onChange({ ...settings, furigana: event.currentTarget.checked })
        }
      />
      {snipSources.map((source) => (
        <Switch
          key={source.id}
          label={text.snipSource(source.name)}
          description={<Command command={source.command} />}
          checked={settings.snipSources[source.id] ?? true}
          onChange={(event) =>
            onChange({
              ...settings,
              snipSources: {
                ...settings.snipSources,
                [source.id]: event.currentTarget.checked,
              },
            })
          }
        />
      ))}
      <Switch
        label={text.launchAtStartup}
        checked={launchAtStartup}
        onChange={(event) =>
          onLaunchAtStartupChange(event.currentTarget.checked)
        }
      />
    </>
  );
}

// What to enter in the snipping tool so that it reports snips.
function Command({ command }: { command: string }) {
  return (
    <>
      <Code>{command}</Code>
      <CopyButton value={command}>
        {({ copied, copy }) => (
          <Tooltip label={copied ? text.copied : text.copy}>
            <ActionIcon
              variant="subtle"
              color={copied ? "teal" : "gray"}
              size="sm"
              ml={4}
              style={{ verticalAlign: "middle" }}
              aria-label={text.copy}
              onClick={copy}
            >
              {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
            </ActionIcon>
          </Tooltip>
        )}
      </CopyButton>
    </>
  );
}
