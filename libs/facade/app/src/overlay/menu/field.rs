use super::{Credential, TextEdit, TextStorage};

/// A menu editor with independent keyboard focus and clipboard permissions.
/// Copy and cut are blocked unless the caller explicitly enables export.
///
/// ```
/// use stilra_app::{overlay::ActiveField, text_field::Credential};
/// let mut answer = Credential::field(64);
/// let field = ActiveField::new(&mut answer).editing(true);
/// ```
pub struct ActiveField<'a, B: TextStorage = Credential> {
    pub(super) edit: &'a mut TextEdit<B>,
    pub(super) editing: bool,
    pub(super) export: bool,
}

impl<'a, B: TextStorage> ActiveField<'a, B> {
    pub fn new(edit: &'a mut TextEdit<B>) -> Self {
        Self {
            edit,
            editing: false,
            export: false,
        }
    }

    /// Whether keyboard input, caret and pending paste belong to this field.
    pub fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }

    /// Enable copy and cut only for text the caller permits exporting.
    pub fn allow_export(mut self, export: bool) -> Self {
        self.export = export;
        self
    }
}

#[test]
fn focus_never_grants_export() {
    let mut answer = Credential::field(64);
    let field = ActiveField::new(&mut answer).editing(true);
    assert!(field.editing && !field.export);
    let field = field.allow_export(true).editing(false);
    assert!(field.export && !field.editing);
}
