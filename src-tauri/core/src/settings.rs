use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    #[default]
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanguageSettings {
    pub native: String,
    pub first: String,
    pub second: String,
}

impl Default for LanguageSettings {
    fn default() -> LanguageSettings {
        LanguageSettings {
            native: "Simplified Chinese".to_owned(),
            first: "English".to_owned(),
            second: "Japanese".to_owned(),
        }
    }
}

/// Font fallback chains by language.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    pub native: Vec<String>,
    pub first: Vec<String>,
    pub second: Vec<String>,
    pub other: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PreferencePrompt {
    pub enabled: bool,
    pub text: String,
}

impl Default for PreferencePrompt {
    fn default() -> PreferencePrompt {
        PreferencePrompt {
            enabled: true,
            text: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub base_url: String,
    pub model: String,
    pub effort: Effort,
    pub languages: LanguageSettings,
    pub fonts: FontSettings,
    /// Claude picks installed fonts for each block to match the screenshot, in place of the configured font chains.
    pub auto_fonts: bool,
    /// None means the built-in default prompt, so updates to the default take effect automatically.
    pub system_prompt: Option<String>,
    pub preferences: Vec<PreferencePrompt>,
    pub furigana: bool,
    /// Screenshot trigger sources by id; a source missing from the map is enabled.
    pub snip_sources: BTreeMap<String, bool>,
}

impl Default for AppSettings {
    fn default() -> AppSettings {
        AppSettings {
            base_url: String::new(),
            model: AppSettings::DEFAULT_MODEL.to_owned(),
            effort: Effort::Low,
            languages: LanguageSettings::default(),
            fonts: FontSettings::default(),
            auto_fonts: false,
            system_prompt: None,
            preferences: Vec::new(),
            furigana: false,
            snip_sources: BTreeMap::new(),
        }
    }
}

impl AppSettings {
    pub const DEFAULT_MODEL: &str = "claude-opus-5-5";

    pub fn is_snip_source_enabled(&self, id: &str) -> bool {
        self.snip_sources.get(id).copied().unwrap_or(true)
    }
}

/// Reads the settings file; a missing or corrupt file gives the defaults with the given fonts.
pub fn load(path: &Path, default_fonts: FontSettings) -> AppSettings {
    fs::read_to_string(path)
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_else(|| AppSettings {
            fonts: default_fonts,
            ..AppSettings::default()
        })
}

/// Writes the settings to a temporary file that then replaces the file, so it is never left half written.
pub fn save(path: &Path, settings: &AppSettings) -> io::Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    fs::write(&temp, serde_json::to_string_pretty(settings)?)?;
    fs::rename(&temp, path)
}

/// A language the settings offer. The name is what settings store and prompts embed; the endonym is the name in the
/// language itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LanguageInfo {
    pub name: &'static str,
    pub endonym: &'static str,
}

const fn language(name: &'static str, endonym: &'static str) -> LanguageInfo {
    LanguageInfo { name, endonym }
}

const LANGUAGES: &[LanguageInfo] = &[
    language("Simplified Chinese", "\u{7B80}\u{4F53}\u{4E2D}\u{6587}"),
    language("Traditional Chinese", "\u{7E41}\u{9AD4}\u{4E2D}\u{6587}"),
    language("English", "English"),
    language("Japanese", "\u{65E5}\u{672C}\u{8A9E}"),
    language("Korean", "\u{D55C}\u{AD6D}\u{C5B4}"),
    language(
        "Arabic",
        "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629}",
    ),
    language("Bengali", "\u{09AC}\u{09BE}\u{0982}\u{09B2}\u{09BE}"),
    language(
        "Bulgarian",
        "\u{0411}\u{044A}\u{043B}\u{0433}\u{0430}\u{0440}\u{0441}\u{043A}\u{0438}",
    ),
    language("Cantonese", "\u{7CB5}\u{8A9E}"),
    language("Catalan", "Catal\u{00E0}"),
    language("Croatian", "Hrvatski"),
    language("Czech", "\u{010C}e\u{0161}tina"),
    language("Danish", "Dansk"),
    language("Dutch", "Nederlands"),
    language("Filipino", "Filipino"),
    language("Finnish", "Suomi"),
    language("French", "Fran\u{00E7}ais"),
    language("German", "Deutsch"),
    language(
        "Greek",
        "\u{0395}\u{03BB}\u{03BB}\u{03B7}\u{03BD}\u{03B9}\u{03BA}\u{03AC}",
    ),
    language("Hebrew", "\u{05E2}\u{05D1}\u{05E8}\u{05D9}\u{05EA}"),
    language("Hindi", "\u{0939}\u{093F}\u{0928}\u{094D}\u{0926}\u{0940}"),
    language("Hungarian", "Magyar"),
    language("Indonesian", "Bahasa Indonesia"),
    language("Italian", "Italiano"),
    language("Malay", "Bahasa Melayu"),
    language("Marathi", "\u{092E}\u{0930}\u{093E}\u{0920}\u{0940}"),
    language("Norwegian", "Norsk"),
    language("Persian", "\u{0641}\u{0627}\u{0631}\u{0633}\u{06CC}"),
    language("Polish", "Polski"),
    language("Portuguese", "Portugu\u{00EA}s"),
    language("Romanian", "Rom\u{00E2}n\u{0103}"),
    language(
        "Russian",
        "\u{0420}\u{0443}\u{0441}\u{0441}\u{043A}\u{0438}\u{0439}",
    ),
    language(
        "Serbian",
        "\u{0421}\u{0440}\u{043F}\u{0441}\u{043A}\u{0438}",
    ),
    language("Slovak", "Sloven\u{010D}ina"),
    language("Spanish", "Espa\u{00F1}ol"),
    language("Swahili", "Kiswahili"),
    language("Swedish", "Svenska"),
    language("Tamil", "\u{0BA4}\u{0BAE}\u{0BBF}\u{0BB4}\u{0BCD}"),
    language("Telugu", "\u{0C24}\u{0C46}\u{0C32}\u{0C41}\u{0C17}\u{0C41}"),
    language("Thai", "\u{0E44}\u{0E17}\u{0E22}"),
    language("Turkish", "T\u{00FC}rk\u{00E7}e"),
    language(
        "Ukrainian",
        "\u{0423}\u{043A}\u{0440}\u{0430}\u{0457}\u{043D}\u{0441}\u{044C}\u{043A}\u{0430}",
    ),
    language("Urdu", "\u{0627}\u{0631}\u{062F}\u{0648}"),
    language("Vietnamese", "Ti\u{1EBF}ng Vi\u{1EC7}t"),
];

/// The languages the settings offer, the most common first.
pub fn language_catalog() -> &'static [LanguageInfo] {
    LANGUAGES
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::{env, process};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path =
                env::temp_dir().join(format!("sniptranslate-tests-{}-{name}", process::id()));
            let _ = fs::remove_dir_all(&path);
            TempDir(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn default_fonts() -> FontSettings {
        FontSettings {
            native: vec!["Default Font".to_owned()],
            ..FontSettings::default()
        }
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = TempDir::new("missing");

        let settings = load(&dir.file(), default_fonts());

        assert_eq!(settings.model, "claude-opus-5-5");
        assert_eq!(settings.effort, Effort::Low);
        assert_eq!(settings.system_prompt, None);
        assert_eq!(settings.fonts.native, ["Default Font"]);
        assert!(settings.is_snip_source_enabled("snipaste"));
    }

    #[test]
    fn saved_settings_round_trip() {
        let dir = TempDir::new("round-trip");
        let mut settings = load(&dir.file(), default_fonts());
        settings.effort = Effort::XHigh;
        settings.languages.second = "Korean".to_owned();
        settings.preferences.push(PreferencePrompt {
            enabled: false,
            text: "Line one\nLine two".to_owned(),
        });
        settings.snip_sources.insert("snipaste".to_owned(), false);
        save(&dir.file(), &settings).unwrap();

        let loaded = load(&dir.file(), FontSettings::default());

        assert_eq!(loaded, settings);
        assert!(!loaded.is_snip_source_enabled("snipaste"));
        assert!(
            fs::read_to_string(dir.file())
                .unwrap()
                .contains("\"xhigh\"")
        );
    }

    #[test]
    fn corrupt_file_falls_back_to_defaults() {
        let dir = TempDir::new("corrupt");
        fs::create_dir_all(&dir.0).unwrap();
        fs::write(dir.file(), "{ not json").unwrap();

        let settings = load(&dir.file(), default_fonts());

        assert_eq!(settings.model, "claude-opus-5-5");
        assert_eq!(settings.fonts, default_fonts());
    }

    #[test]
    fn api_key_is_not_part_of_the_configuration_file() {
        let dir = TempDir::new("api-key");
        save(&dir.file(), &load(&dir.file(), default_fonts())).unwrap();

        let json = fs::read_to_string(dir.file()).unwrap().to_lowercase();

        assert!(!json.contains("apikey"));
    }

    #[test]
    fn reads_and_writes_the_existing_file_format() {
        let json = r#"{
  "baseUrl": "https://example.test",
  "model": "claude-sonnet-5-5",
  "effort": "xhigh",
  "languages": {
    "native": "Simplified Chinese",
    "first": "English",
    "second": "Korean"
  },
  "fonts": {
    "native": ["Microsoft YaHei"],
    "first": ["Fira Code", "PingFang SC"],
    "second": [],
    "other": ["Arial"]
  },
  "autoFonts": true,
  "systemPrompt": "Translate into {target}.",
  "preferences": [
    {
      "enabled": false,
      "text": "Keep it formal."
    }
  ],
  "furigana": true,
  "snipSources": {
    "snipaste": false
  }
}"#;

        let settings: AppSettings = serde_json::from_str(json).unwrap();

        assert_eq!(settings.base_url, "https://example.test");
        assert_eq!(settings.model, "claude-sonnet-5-5");
        assert_eq!(settings.effort, Effort::XHigh);
        assert_eq!(settings.languages.second, "Korean");
        assert_eq!(settings.fonts.first, ["Fira Code", "PingFang SC"]);
        assert_eq!(settings.fonts.other, ["Arial"]);
        assert!(settings.auto_fonts && settings.furigana);
        assert_eq!(
            settings.system_prompt.as_deref(),
            Some("Translate into {target}.")
        );
        assert!(!settings.preferences[0].enabled);
        assert!(!settings.is_snip_source_enabled("snipaste"));
        assert_eq!(
            serde_json::to_value(&settings).unwrap(),
            serde_json::from_str::<serde_json::Value>(json).unwrap()
        );
    }

    #[test]
    fn default_prompt_is_written_as_null() {
        let json = serde_json::to_value(AppSettings::default()).unwrap();

        assert_eq!(json["systemPrompt"], serde_json::Value::Null);
        assert_eq!(json["effort"], "low");
    }

    #[test]
    fn missing_fields_take_defaults_and_unknown_fields_are_ignored() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"effort":"max","languages":{"first":"German"},"preferences":[{"text":"x"}],"theme":"dark"}"#,
        )
        .unwrap();

        assert_eq!(settings.effort, Effort::Max);
        assert_eq!(settings.model, AppSettings::DEFAULT_MODEL);
        assert_eq!(settings.languages.native, "Simplified Chinese");
        assert_eq!(settings.languages.first, "German");
        assert!(settings.preferences[0].enabled);
        assert_eq!(settings.fonts, FontSettings::default());
    }

    #[test]
    fn catalog_names_are_unique_and_cover_the_defaults() {
        let mut names: Vec<String> = language_catalog()
            .iter()
            .map(|l| l.name.to_lowercase())
            .collect();
        names.sort();
        names.dedup();
        let defaults = LanguageSettings::default();

        assert_eq!(names.len(), language_catalog().len());
        for name in [defaults.native, defaults.first, defaults.second] {
            assert!(language_catalog().iter().any(|l| l.name == name));
        }
        assert!(
            language_catalog()
                .iter()
                .all(|l| !l.endonym.trim().is_empty())
        );
    }
}
