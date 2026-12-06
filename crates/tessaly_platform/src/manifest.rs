//! The project manifest, `tessaly.toml`.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The file name of the project manifest.
pub const MANIFEST_FILE: &str = "tessaly.toml";

/// What a project says about itself, in its `tessaly.toml`:
///
/// ```toml
/// name = "starter"
/// version = "0.1.0"
/// start_scene = "scenes/main.scene.ron"
///
/// [window]
/// title = "Starter"
/// width = 1280
/// height = 720
/// ```
///
/// `name` and `start_scene` are required; the rest have defaults. Unknown
/// keys are an error, so that a misspelled key is not silently ignored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Manifest {
    /// The game's name. A packaged game's executable is named after it
    /// (see [`executable_name`](Self::executable_name)).
    pub name: String,
    /// The game's version, for players and stores. Defaults to `0.1.0`.
    #[serde(default = "default_version")]
    pub version: String,
    /// The scene the game starts with, relative to the project, with
    /// forward slashes.
    pub start_scene: String,
    /// The game's window.
    #[serde(default)]
    pub window: WindowSettings,
}

/// The `[window]` table of a [`Manifest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct WindowSettings {
    /// The window's title. Defaults to the game's name.
    pub title: Option<String>,
    /// Width of the window's inside, in logical pixels. Defaults to 1280.
    pub width: u32,
    /// Height of the window's inside, in logical pixels. Defaults to 720.
    pub height: u32,
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            title: None,
            width: 1280,
            height: 720,
        }
    }
}

fn default_version() -> String {
    "0.1.0".to_owned()
}

impl Manifest {
    /// A manifest with the given name and start scene, and defaults for
    /// the rest.
    pub fn new(name: impl Into<String>, start_scene: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: default_version(),
            start_scene: start_scene.into(),
            window: WindowSettings::default(),
        }
    }

    /// Reads a manifest from the text of a `tessaly.toml`.
    ///
    /// ```
    /// use tessaly_platform::Manifest;
    ///
    /// let manifest = Manifest::parse(
    ///     r#"
    ///     name = "Rolling"
    ///     start_scene = "scenes/level1.scene.ron"
    ///
    ///     [window]
    ///     width = 800
    ///     "#,
    /// )?;
    /// assert_eq!(manifest.title(), "Rolling");
    /// assert_eq!((manifest.window.width, manifest.window.height), (800, 720));
    /// # Ok::<(), tessaly_platform::Error>(())
    /// ```
    pub fn parse(text: &str) -> Result<Self> {
        let manifest: Self = toml::from_str(text).map_err(|e| Error::Manifest {
            path: None,
            source: Box::new(e),
        })?;
        manifest.check()?;
        Ok(manifest)
    }

    fn check(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::manifest("`name` is empty"));
        }
        if self.window.width == 0 || self.window.height == 0 {
            return Err(Error::manifest(
                "the window's width and height must not be 0",
            ));
        }
        crate::check_relative(&self.start_scene)
    }

    /// The manifest as the text of a `tessaly.toml`, which
    /// [`parse`](Self::parse) reads back.
    pub fn to_toml(&self) -> String {
        let mut text = format!(
            "# The Tessaly project manifest; see docs/guide/11-platforms.md.\n\
             name = {}\n\
             version = {}\n\
             start_scene = {}\n\
             \n\
             [window]\n",
            quote(&self.name),
            quote(&self.version),
            quote(&self.start_scene),
        );
        if let Some(title) = &self.window.title {
            text.push_str(&format!("title = {}\n", quote(title)));
        }
        text.push_str(&format!(
            "width = {}\nheight = {}\n",
            self.window.width, self.window.height
        ));
        text
    }

    /// The window's title: [`WindowSettings::title`], or the name.
    pub fn title(&self) -> &str {
        self.window.title.as_deref().unwrap_or(&self.name)
    }

    /// The file name of the game's executable on this platform: the name
    /// with every character other than ASCII letters, digits, `-` and `_`
    /// replaced by `_`, and `.exe` on Windows.
    ///
    /// ```
    /// let manifest = tessaly_platform::Manifest::new("My Game", "scenes/main.scene.ron");
    /// let expected = if cfg!(windows) { "My_Game.exe" } else { "My_Game" };
    /// assert_eq!(manifest.executable_name(), expected);
    /// ```
    pub fn executable_name(&self) -> String {
        let stem: String = self
            .name
            .trim()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!("{stem}{}", std::env::consts::EXE_SUFFIX)
    }
}

/// `text` as a TOML basic string.
fn quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            '\r' => quoted.push_str("\\r"),
            c if c.is_control() => quoted.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_round_trips() {
        let mut manifest = Manifest::new("Quotes \"and\" \\ back\tslash", "scenes/a b.scene.ron");
        manifest.version = "1.2.3".to_owned();
        manifest.window.title = Some("Ünïcode ☀".to_owned());
        manifest.window.width = 640;
        let text = manifest.to_toml();
        assert_eq!(Manifest::parse(&text).unwrap(), manifest);
        let plain = Manifest::new("plain", "main.scene.ron");
        assert_eq!(Manifest::parse(&plain.to_toml()).unwrap(), plain);
    }

    #[test]
    fn mistakes_are_errors() {
        for text in [
            "",
            "name = \"x\"",
            "name = \"x\"\nstart_scene = \"a.scene.ron\"\nstart_scen = 1",
            "name = \"\"\nstart_scene = \"a.scene.ron\"",
            "name = \"x\"\nstart_scene = \"../a.scene.ron\"",
            "name = \"x\"\nstart_scene = \"C:/a.scene.ron\"",
            "name = \"x\"\nstart_scene = \"a.scene.ron\"\n[window]\nwidth = 0",
            "name = \"x\"\nstart_scene = \"a.scene.ron\"\n[window]\ncolour = 1",
        ] {
            let error = Manifest::parse(text).expect_err(text);
            assert!(!error.to_string().is_empty());
        }
    }
}
