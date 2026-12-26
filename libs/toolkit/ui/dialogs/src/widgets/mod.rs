use crate::{Brush, Widgets};
use stilra_ui_controls::widgets::{Avatar, BUTTON, Badge, Button, Clock, Kind, Tooltip};
use stilra_ui_core::widgets::TextField;
mod confirm;
mod credential;
mod destination_dialog;
mod dialog;
mod dialog_controls;
mod dialog_form;
mod form;
mod indicator;
mod modal;
mod notification;
pub mod sign_in;
/// Confirmation dialog body and its decision.
pub use confirm::{ConfirmDialog, Decision};
/// Credential prompt dialog with secret field and actions.
pub use credential::CredentialDialog;
/// Destination chooser dialog for save and move flows.
pub use destination_dialog::DestinationDialog;
/// Dialog frame (title, content, footer) and progress bar.
pub use dialog::{DialogFrame, progress_bar};
/// Dialog heading and action button row.
pub use dialog_controls::{DialogActions, DialogHeading};
/// Label plus control row inside a dialog form.
pub use dialog_form::FormRow;
/// Labeled input, form notice and operation progress.
pub use form::{FormNotice, LabeledInput, OperationProgress};
/// Status indicator icon with optional badge.
pub use indicator::Indicator;
/// Modal surface geometry and shared dialog text styles.
pub use modal::{Modal, ModalDrag};
/// Notification text styles.
pub use notification::{APP as NOTICE_APP, BODY as NOTICE_BODY, TITLE as NOTICE_TITLE};
/// Notification action, artwork and body types.
pub use notification::{Action as NoticeAction, Art as NoticeArt, Body as NoticeBody};
/// Notification card, more-card, action and body line painting.
pub use notification::{
    NotificationCard, more_card, paint_action, paint_body_line, timer_fill, wrap_body,
};
