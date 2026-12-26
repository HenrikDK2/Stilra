pub(super) enum Note {
    Info(String),
    Failure(String),
}
impl Note {
    pub(super) fn text(&self) -> &str {
        match self {
            Self::Info(text) | Self::Failure(text) => text,
        }
    }
    pub(super) fn failed(&self) -> bool {
        matches!(self, Self::Failure(_))
    }
}
#[test]
fn settled_failure_survives_translation_without_motion() {
    assert!(Note::Failure("Feil passord".into()).failed());
    assert!(!Note::Info("Wrong password".into()).failed());
}
