use super::*;

use crate::secret_agent::test_support as support;

#[test]
fn one_cancel_finishes_exact_duplicates_of_the_visible_request() {
    let (_listener, mut agent) = support::agent("registration");
    let settings = eap("account", 1, None);
    agent.active = Some(job(&settings, profile::EAP));
    assert!(agent.prompt().is_some());
    agent.enqueue(job(&settings, profile::EAP));

    assert_eq!(agent.active.as_ref().unwrap().calls.len(), 2);
    assert!(agent.queue.is_empty());
    agent.cancel_prompt().unwrap();
    assert!(agent.active.is_none());
    assert!(agent.queue.is_empty());
    assert!(agent.prompt().is_none());
}

#[test]
fn changed_context_queues_while_exact_queued_requests_share() {
    let (_listener, mut agent) = support::agent("registration");
    agent.active = Some(job(&eap("account", 1, None), profile::EAP));
    let changed = eap("second-account", 1, None);
    agent.enqueue(job(&changed, profile::EAP));
    agent.enqueue(job(&changed, profile::EAP));

    assert_eq!(agent.active.as_ref().unwrap().calls.len(), 1);
    assert_eq!(agent.queue.len(), 1);
    assert_eq!(agent.queue[0].calls.len(), 2);
}

#[test]
fn restoring_identity_delays_the_first_form_and_user_edits_stay_busy() {
    let (_listener, mut agent) = support::agent("registration");
    agent.active = Some(job(&eap("", 1, None), profile::EAP));
    agent.restore_identity("restored-account".into()).unwrap();
    assert!(agent.prompt().is_none());

    // Model completion of the asynchronous profile update before exposing the
    // first form, then submit an ordinary identity edit through the owner API.
    agent.clear_identity_update().unwrap();
    agent.active_get().unwrap().identity = Some("restored-account".into());
    let first = agent.prompt().unwrap();
    assert_eq!(first.identity, Some("restored-account"));
    let id = first.id;
    agent
        .update_identity("edited-account".into(), Secrets::new(), false)
        .unwrap();
    let updating = agent.prompt().unwrap();
    assert_eq!(updating.id, id);
    assert!(updating.busy);
    assert_eq!(updating.identity, Some("restored-account"));

    agent.identity_timeout().unwrap();
    assert!(!agent.prompt().unwrap().busy);
}
