import "@mantine/core/styles.css";
import { MantineProvider } from "@mantine/core";
import { StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";
import { loadSettingsData } from "./settings/backend";
import { SettingsApp } from "./settings/SettingsApp";

const data = loadSettingsData();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <MantineProvider defaultColorScheme="auto">
      <Suspense>
        <SettingsApp data={data} />
      </Suspense>
    </MantineProvider>
  </StrictMode>,
);
