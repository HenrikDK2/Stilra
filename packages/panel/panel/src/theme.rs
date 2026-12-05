// Token values use straight RGBA in config order. Premultiply when painting.
use stilra_color::Rgba;

macro_rules! palette {
    ($( $field:ident = $key:literal, $dark:literal, $light:literal; )*) => {
        #[derive(Clone, PartialEq)]
        pub struct Theme {
            $(pub $field: Rgba,)*
        }

        impl Theme {
            pub fn base(light: bool) -> Self {
                Self {
                    $($field: Rgba::from_u32(if light { $light } else { $dark }),)*
                }
            }

            pub fn set(&mut self, key: &str, value: Rgba) -> bool {
                match key {
                    $($key => self.$field = value,)*
                    _ => return false,
                }

                true
            }
        }
    };
}

palette! {
    accent = "accent", 0xf5a524ff, 0xe8930cff;
    ink = "accent-ink", 0x1c1200ff, 0x1c1200ff;
    accent_text = "accent-text", 0xf7b54aff, 0x965000ff;
    soft = "accent-soft", 0xf5a52429, 0xe8930c2e;
    text1 = "text-1", 0xeceef2ff, 0x14161bff;
    text2 = "text-2", 0xb6bcc8ff, 0x424856ff;
    text3 = "text-3", 0x8e95a3ff, 0x5d6473ff;
    glass = "glass", 0x14161cc7, 0xfafafccc;
    popover = "popover", 0x14161ceb, 0xfcfcfdf0;
    card = "card", 0xffffff0e, 0xffffffa8;
    hover = "hover", 0xffffff17, 0x141e3214;
    separator = "separator", 0xffffff17, 0x141e321a;
    border = "border", 0xffffff1f, 0x141e321a;
    highlight = "highlight", 0xffffff14, 0xffffffb3;
    shadow = "shadow", 0x00000073, 0x1e283c2e;
    focus = "focus", 0xf7b54aff, 0x965000ff;
    empty = "ws-empty", 0xffffff09, 0x141e3209;
    occupied = "ws-occupied", 0xffffff1c, 0x141e321a;
    active = "ws-active", 0xf5a524ff, 0xe8930cff;
    off = "toggle-off", 0xffffff0e, 0x141e320f;
    track = "slider-track", 0xffffff24, 0x141e3221;
    badge = "badge", 0xf5a524ff, 0xe8930cff;
    danger = "danger", 0xff6b5eff, 0xff6b5eff;
    success = "success", 0x4cc38aff, 0x4cc38aff;
}
