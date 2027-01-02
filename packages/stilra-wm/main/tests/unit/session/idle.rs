pub(crate) mod blank;
pub(crate) mod evaluate_tests;
pub(crate) mod inhibit_tests;
pub(crate) mod lifecycle_tests;
pub(crate) mod lock_stage_tests;
pub(crate) mod notification_tests;
pub(crate) mod test_client;

use wm_seat_model::idle::NANOS_PER_MILLISECOND;
use wm_session::idle::stage;
