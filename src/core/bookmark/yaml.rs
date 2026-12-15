//! YAML serialization and deserialization for bookmarks.

use crate::core::bookmark::model::{BookmarkColor, BookmarkItem, generate_bookmark_id};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::path::Path;

impl Serialize for BookmarkColor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            BookmarkColor::Red => serializer.serialize_str("red"),
            BookmarkColor::Orange => serializer.serialize_str("orange"),
            BookmarkColor::Yellow => serializer.serialize_str("yellow"),
            BookmarkColor::Green => serializer.serialize_str("green"),
            BookmarkColor::Cyan => serializer.serialize_str("cyan"),
            BookmarkColor::Blue => serializer.serialize_str("blue"),
            BookmarkColor::Purple => serializer.serialize_str("purple"),
            BookmarkColor::Pink => serializer.serialize_str("pink"),
            BookmarkColor::Custom { r, g, b, a } => {
                if *a == 255 {
                    serializer.serialize_str(&format!("#{:02x}{:02x}{:02x}", r, g, b))
                } else {
                    serializer.serialize_str(&format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a))
                }
            }
        }
    }
}

impl<'de> Deserialize<'de> for BookmarkColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ColorVisitor;

        impl<'de> serde::de::Visitor<'de> for ColorVisitor {
            type Value = BookmarkColor;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a color string (e.g. 'red', 'blue', '#ff0000') or an RGBA object")
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                let lower = v.trim().to_lowercase();
                match lower.as_str() {
                    "red" => Ok(BookmarkColor::Red),
                    "orange" => Ok(BookmarkColor::Orange),
                    "yellow" => Ok(BookmarkColor::Yellow),
                    "green" => Ok(BookmarkColor::Green),
                    "cyan" => Ok(BookmarkColor::Cyan),
                    "blue" => Ok(BookmarkColor::Blue),
                    "purple" => Ok(BookmarkColor::Purple),
                    "pink" => Ok(BookmarkColor::Pink),
                    hex if hex.starts_with('#') => {
                        let hex_body = &hex[1..];
                        if !hex_body.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(E::custom(format!("Invalid hex color format: {}", hex)));
                        }
                        match hex_body.len() {
                            3 => {
                                let r = u8::from_str_radix(&hex_body[0..1].repeat(2), 16).map_err(E::custom)?;
                                let g = u8::from_str_radix(&hex_body[1..2].repeat(2), 16).map_err(E::custom)?;
                                let b = u8::from_str_radix(&hex_body[2..3].repeat(2), 16).map_err(E::custom)?;
                                Ok(BookmarkColor::Custom { r, g, b, a: 255 })
                            }
                            6 => {
                                let r = u8::from_str_radix(&hex_body[0..2], 16).map_err(E::custom)?;
                                let g = u8::from_str_radix(&hex_body[2..4], 16).map_err(E::custom)?;
                                let b = u8::from_str_radix(&hex_body[4..6], 16).map_err(E::custom)?;
                                Ok(BookmarkColor::Custom { r, g, b, a: 255 })
                            }
                            8 => {
                                let r = u8::from_str_radix(&hex_body[0..2], 16).map_err(E::custom)?;
                                let g = u8::from_str_radix(&hex_body[2..4], 16).map_err(E::custom)?;
                                let b = u8::from_str_radix(&hex_body[4..6], 16).map_err(E::custom)?;
                                let a = u8::from_str_radix(&hex_body[6..8], 16).map_err(E::custom)?;
                                Ok(BookmarkColor::Custom { r, g, b, a })
                            }
                            _ => Err(E::custom(format!("Invalid hex color format: {}", hex))),
                        }
                    }
                    _ => Err(E::custom(format!("Unknown bookmark color: {}", lower))),
                }
            }

            fn visit_map<M>(self, mut map: M) -> Result<Self::Value, M::Error>
            where
                M: serde::de::MapAccess<'de>,
            {
                let mut r = None;
                let mut g = None;
                let mut b = None;
                let mut a = Some(255u8);

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "r" => r = Some(map.next_value()?),
                        "g" => g = Some(map.next_value()?),
                        "b" => b = Some(map.next_value()?),
                        "a" => a = Some(map.next_value()?),
                        _ => {
                            let _ = map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }

                let r = r.ok_or_else(|| serde::de::Error::missing_field("r"))?;
                let g = g.ok_or_else(|| serde::de::Error::missing_field("g"))?;
                let b = b.ok_or_else(|| serde::de::Error::missing_field("b"))?;
                let a = a.unwrap_or(255);

                Ok(BookmarkColor::Custom { r, g, b, a })
            }
        }

        deserializer.deserialize_any(ColorVisitor)
    }
}

pub(super) fn default_bookmark_color() -> BookmarkColor {
    BookmarkColor::Yellow
}

pub(super) fn deserialize_offset_or_hex<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: Deserializer<'de>,
{
    struct OffsetVisitor;

    impl<'de> serde::de::Visitor<'de> for OffsetVisitor {
        type Value = usize;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("an integer or hex string (e.g. 1024 or '0x400')")
        }

        fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(v as usize)
        }

        fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            if v < 0 { Err(E::custom("offset cannot be negative")) } else { Ok(v as usize) }
        }

        fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            let trimmed = v.trim();
            if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
                usize::from_str_radix(hex, 16).map_err(E::custom)
            } else {
                trimmed.parse::<usize>().map_err(E::custom)
            }
        }
    }

    deserializer.deserialize_any(OffsetVisitor)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub bookmarks: Vec<BookmarkItem>,
}

fn default_version() -> u32 {
    1
}

/// Structured error returned when parsing or serializing bookmark YAML.
#[derive(Debug)]
pub enum BookmarkYamlError {
    Parse(serde_yaml::Error),
    Serialize(serde_yaml::Error),
}

impl std::fmt::Display for BookmarkYamlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for BookmarkYamlError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Parse(err) | Self::Serialize(err) => Some(err),
        }
    }
}

impl BookmarkFile {
    pub fn from_yaml(yaml: &str) -> Result<Vec<BookmarkItem>, BookmarkYamlError> {
        let mut items = if let Ok(file) = serde_yaml::from_str::<BookmarkFile>(yaml) {
            file.bookmarks
        } else if let Ok(items) = serde_yaml::from_str::<Vec<BookmarkItem>>(yaml) {
            items
        } else {
            let err = serde_yaml::from_str::<BookmarkFile>(yaml).unwrap_err();
            return Err(BookmarkYamlError::Parse(err));
        };

        // Guarantee distinct, fresh unique runtime IDs for all loaded items
        for item in &mut items {
            item.id = generate_bookmark_id();
        }
        Ok(items)
    }

    pub fn to_yaml(bookmarks: &[BookmarkItem], file_path: Option<&Path>) -> Result<String, BookmarkYamlError> {
        let file = BookmarkFile {
            version: 1,
            file_path: file_path.map(|p| p.to_string_lossy().to_string()),
            bookmarks: bookmarks.to_vec(),
        };
        serde_yaml::to_string(&file).map_err(BookmarkYamlError::Serialize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bookmark_color_serde() {
        let yaml = serde_yaml::to_string(&BookmarkColor::Red).unwrap();
        assert_eq!(yaml.trim(), "red");
        let color: BookmarkColor = serde_yaml::from_str("blue").unwrap();
        assert_eq!(color, BookmarkColor::Blue);

        let hex_color: BookmarkColor = serde_yaml::from_str("\"#112233\"").unwrap();
        assert_eq!(
            hex_color,
            BookmarkColor::Custom {
                r: 0x11,
                g: 0x22,
                b: 0x33,
                a: 255
            }
        );

        let rgba_color: BookmarkColor = serde_yaml::from_str("r: 10\ng: 20\nb: 30\na: 128\n").unwrap();
        assert_eq!(rgba_color, BookmarkColor::Custom { r: 10, g: 20, b: 30, a: 128 });
    }

    #[test]
    fn test_bookmark_item_serde_with_hex_offsets() {
        let yaml = r#"
- offset: "0x0010"
  size: "0x20"
  color: green
  comment: Header section
- offset: 100
  size: 4
  color: pink
  comment: Magic number
"#;

        let items = BookmarkFile::from_yaml(yaml).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].offset, 16);
        assert_eq!(items[0].size, 32);
        assert_eq!(items[0].color, BookmarkColor::Green);
        assert_eq!(items[0].comment, "Header section");

        assert_eq!(items[1].offset, 100);
        assert_eq!(items[1].size, 4);
        assert_eq!(items[1].color, BookmarkColor::Pink);
        assert_eq!(items[1].comment, "Magic number");
    }

    #[test]
    fn test_bookmark_yaml_roundtrip() {
        let items = vec![
            BookmarkItem::new(0, 16, BookmarkColor::Red, "File header"),
            BookmarkItem::new(64, 4, BookmarkColor::Cyan, "Checksum"),
        ];

        let yaml = BookmarkFile::to_yaml(&items, Some(Path::new("test.bin"))).unwrap();
        let loaded = BookmarkFile::from_yaml(&yaml).unwrap();

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].offset, 0);
        assert_eq!(loaded[0].size, 16);
        assert_eq!(loaded[0].color, BookmarkColor::Red);
        assert_eq!(loaded[0].comment, "File header");
        assert_eq!(loaded[1].offset, 64);
        assert_eq!(loaded[1].size, 4);
        assert_eq!(loaded[1].color, BookmarkColor::Cyan);
        assert_eq!(loaded[1].comment, "Checksum");
    }

    #[test]
    fn test_bookmark_file_yaml_roundtrip() {
        let items = vec![
            BookmarkItem::new(1024, 256, BookmarkColor::Yellow, "Data block"),
            BookmarkItem::new(2048, 128, BookmarkColor::Purple, "Signature"),
        ];

        let yaml = BookmarkFile::to_yaml(&items, Some(Path::new("firmware.bin"))).unwrap();
        let loaded = BookmarkFile::from_yaml(&yaml).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].offset, 1024);
        assert_eq!(loaded[0].size, 256);
        assert_eq!(loaded[0].color, BookmarkColor::Yellow);
        assert_eq!(loaded[0].comment, "Data block");
        assert_eq!(loaded[1].offset, 2048);
        assert_eq!(loaded[1].size, 128);
        assert_eq!(loaded[1].color, BookmarkColor::Purple);
        assert_eq!(loaded[1].comment, "Signature");
    }

    #[test]
    fn test_bookmark_color_hex_variants_and_non_ascii_does_not_panic() {
        let short_hex: BookmarkColor = serde_yaml::from_str("\"#f0a\"").unwrap();
        assert_eq!(
            short_hex,
            BookmarkColor::Custom {
                r: 0xFF,
                g: 0x00,
                b: 0xAA,
                a: 255
            }
        );

        let rgba_hex: BookmarkColor = serde_yaml::from_str("\"#11223344\"").unwrap();
        assert_eq!(
            rgba_hex,
            BookmarkColor::Custom {
                r: 0x11,
                g: 0x22,
                b: 0x33,
                a: 0x44
            }
        );

        for invalid in ["\"#あ\"", "\"#ああ\"", "\"#ああé\"", "\"#+1f000\"", "\"#12\""] {
            assert!(serde_yaml::from_str::<BookmarkColor>(invalid).is_err(), "expected error for {invalid}");
        }
    }
}
