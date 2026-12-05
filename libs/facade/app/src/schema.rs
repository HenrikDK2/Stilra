/// Declare a flat settings file. Field types parse their text with `FromStr`.
/// Missing fields use the declared text defaults. A bad edit keeps the old model.
///
/// ```
/// use stilra_app::{Config, config_schema};
/// config_schema!(pub Settings { volume: u8 = "50", muted: bool = "false" });
/// let settings = Settings::parse("muted = true")?;
/// assert!(settings.muted);
/// assert_eq!(settings.volume, 50);
/// # Ok::<(), std::io::Error>(())
/// ```
#[macro_export]
macro_rules! config_schema {
    ($vis:vis $name:ident { $($field:ident : $ty:ty = $default:literal),+ $(,)? }) => {
        $vis struct $name { $(pub $field: $ty),+ }
        impl $crate::Config for $name {
            const DEFAULT_FILE: &'static str =
                concat!($(stringify!($field), " = ", $default, "\n",)+);

            fn parse(source: &str) -> std::io::Result<Self> {
                let mut value = Self {
                    $($field: $crate::parse_setting(stringify!($field), $default)?),+
                };

                for (index, line) in source.lines().enumerate() {
                    let line = $crate::config_line(line).trim();

                    if line.is_empty() { continue; }
                    let (key, text) = line.split_once('=').ok_or_else(|| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData,
                            format!("line {}: expected key = value", index + 1))
                    })?;

                    match key.trim() {
                        $(stringify!($field) => {
                            value.$field = $crate::parse_setting(key.trim(), text.trim())?;
                        },)+
                        key => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,
                            format!("line {}: unknown setting {key}", index + 1))),
                    }
                }

                Ok(value)
            }
        }
    };
    ($vis:vis $name:ident { $($field:ident : $ty:ty = $default:literal),+ $(,)? }
        in $model:ty => $slot:ident) => {
        $crate::config_schema!($vis $name { $($field: $ty = $default),+ });
        impl $crate::ConfigModel<$name> for $model {
            fn configured(&mut self, settings: $name) -> $crate::Action {
                self.$slot = settings;
                $crate::Action::Redraw
            }
        }
    };
}

#[doc(hidden)]
pub fn parse_setting<T: std::str::FromStr>(key: &str, text: &str) -> std::io::Result<T>
where
    T::Err: std::fmt::Display,
{
    text.parse().map_err(|error| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, format!("{key}: {error}"))
    })
}
