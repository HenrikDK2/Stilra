use super::super::app::Overrides;
use super::*;
impl Block<'_> {
    pub(super) fn effects(&self, errors: &mut Vec<Diagnostic>) -> Overrides {
        let mut effects = Overrides::default();
        if matches!(self.kind, "window" | "app") {
            for (&key, &value) in &self.fields {
                match key {
                    "opacity" | "frost" => match value
                        .text
                        .strip_suffix('%')
                        .and_then(|v| v.parse::<u8>().ok())
                    {
                        Some(n @ 0..=100) if key == "opacity" => effects.opacity = Some(n),
                        Some(n @ 0..=100) => effects.frost = Some(n),
                        _ => errors.push(value.error("Enter a percentage.", "0% through 100%")),
                    },
                    "blur" => match value.text.parse() {
                        Ok(n) => effects.blur = Some(n),
                        Err(_) => {
                            errors.push(value.error("Enter a blur radius.", "0 through 65535"))
                        }
                    },

                    _ => {}
                }
            }
        }
        effects
    }
}
