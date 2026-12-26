/// Declare action names and default chords in one table. Defaults compile to a match.
/// Prefix a Copy + Eq action enum with `shortcuts` to also derive menu hints from
/// literal chords, including alternatives such as `(NONE, F6 | TAB)`.
///
/// ```text
/// #[derive(PartialEq)]
/// enum Action { Copy, Retry }
/// stilra_app::app_keymap! {
///     Action {
///         Copy: "copy", [(CTRL, 99)],
///         Retry: "retry", [],
///     }
/// }
/// assert!(Action::default_binding(Binding::parse("Ctrl+C").unwrap()) == Some(Action::Copy));
/// assert!(Action::from_name("retry") == Some(Action::Retry));
/// ```
#[macro_export]
macro_rules! app_keymap {
    (shortcuts $action:ident { $($variant:ident: $name:literal, [$(($mods:ident, $($sym:tt)|+)),*]),* $(,)? }) => {
        $crate::app_keymap! { $action { $($variant: $name, [$(($mods, $($sym)|+)),*]),* } }
        impl $action {
            /// Shortcut to show in a menu using the current keymap.
            pub fn shortcut(self, overrides: &[($crate::keymap::Binding, Option<Self>)]) -> Option<String> {
                let defaults: &[($crate::wl::KeyMods, &[u32])] = match self {
                    $(Self::$variant => &[$(($mods, &[$($sym),+])),*],)*
                };
                $crate::keymap::Binding::preferred(self, overrides, defaults, Self::default_binding)
                    .and_then($crate::keymap::Binding::label)
            }
        }
    };
    ($action:ident { $($variant:ident: $name:literal, [$($chord:pat),*]),* $(,)? }) => {
        impl $action {
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub fn default_binding(binding: $crate::keymap::Binding) -> Option<Self> {
                match binding.parts() {
                    $($($chord => Some(Self::$variant),)*)*
                    _ => None,
                }
            }
        }
    };
}
