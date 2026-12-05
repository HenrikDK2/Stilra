//! Driver cycle over plain byte regions, checked field by field against
//! libpipewire 1.6.11 `node_ready` / `trigger_target_v1` semantics.

use stilra_pipewire::abi::{activation, clock, position, status};
use stilra_pipewire::activation::{
    Activation, ClockUpdate, CycleStart, Driver, Fraction, TargetState,
};

use stilra_pipewire::shm::SharedWords;

const DRIVER_ID: u32 = 42;

const CLOCK: usize = activation::POSITION + position::CLOCK;

const FRAME_RATE: Fraction = Fraction { num: 1, denom: 60 };

fn activation_region(status: u32) -> Vec<u8> {
    let mut region = vec![0; activation::SIZE];
    region.store_u32(activation::SERVER_VERSION, 1).unwrap();
    region.store_u32(activation::STATUS, status).unwrap();

    region
}

fn driver_region() -> Vec<u8> {
    let mut region = activation_region(activation::STATUS_FINISHED);
    region.store_u32(CLOCK + clock::ID, DRIVER_ID).unwrap();
    region.store_u64(CLOCK + clock::POSITION, 100).unwrap();
    region.store_u64(CLOCK + clock::DURATION, 1).unwrap();

    region
}

fn target_region(status: u32, active_driver_id: u32) -> Vec<u8> {
    let mut region = activation_region(status);
    region.store_i32(activation::STATE0_REQUIRED, 1).unwrap();
    region
        .store_u32(activation::ACTIVE_DRIVER_ID, active_driver_id)
        .unwrap();
    region.store_u64(activation::SIGNAL_TIME, 7).unwrap();

    region
}

fn update(nsec: u64) -> ClockUpdate {
    ClockUpdate {
        nsec,
        next_nsec: nsec + 1000,
        duration: 1,
        rate: FRAME_RATE,
    }
}

fn begin(driver: &mut Driver, own: &mut Vec<u8>, nsec: u64) -> CycleStart {
    let mut view = Activation::new(own.as_mut_slice(), 0).unwrap();
    driver.begin_cycle(&mut view, &update(nsec)).unwrap()
}

fn prepare(driver: &mut Driver, target: &mut Vec<u8>) -> TargetState {
    let mut view = Activation::new(target.as_mut_slice(), 0).unwrap();
    driver.prepare_target(&mut view).unwrap()
}

fn commit(driver: &mut Driver, own: &mut Vec<u8>) {
    let mut view = Activation::new(own.as_mut_slice(), 0).unwrap();
    driver.commit(&mut view).unwrap();
}

fn trigger(target: &mut Vec<u8>, nsec: u64) -> bool {
    let mut view = Activation::new(target.as_mut_slice(), 0).unwrap();
    view.trigger(nsec).unwrap()
}

/// Clock after one cycle from `driver_region`: position advanced by the
/// previous duration, cycle bumped.
fn assert_own_clock_published(own: &[u8]) {
    assert_eq!(own.load_u64(CLOCK + clock::NSEC).unwrap(), 5000);
    assert_eq!(own.load_u32(CLOCK + clock::RATE).unwrap(), 1);
    assert_eq!(own.load_u32(CLOCK + clock::RATE + 4).unwrap(), 60);
    assert_eq!(own.load_u64(CLOCK + clock::POSITION).unwrap(), 101);
    assert_eq!(own.load_u64(CLOCK + clock::DURATION).unwrap(), 1);
    assert_eq!(own.load_f64(CLOCK + clock::RATE_DIFF).unwrap(), 1.0);
    assert_eq!(own.load_u64(CLOCK + clock::NEXT_NSEC).unwrap(), 6000);
    assert_eq!(own.load_u32(CLOCK + clock::CYCLE).unwrap(), 1);
}

#[test]
fn driver_cycle_publishes_clock_and_triggers_ready_targets() {
    let mut own = driver_region();
    let mut ready = target_region(activation::STATUS_FINISHED, DRIVER_ID);
    let mut inactive = target_region(activation::STATUS_INACTIVE, DRIVER_ID);
    let mut waiting = target_region(activation::STATUS_FINISHED, 9);
    let mut driver = Driver::new();

    let start = begin(&mut driver, &mut own, 5000);
    assert_eq!(start.recovered_from, None);

    assert_eq!(
        prepare(&mut driver, &mut ready),
        TargetState::Scheduled { xrun: false }
    );
    assert_eq!(prepare(&mut driver, &mut inactive), TargetState::Inactive);
    assert_eq!(
        prepare(&mut driver, &mut waiting),
        TargetState::WaitingForDriver
    );
    commit(&mut driver, &mut own);

    assert_own_clock_published(&own);

    // Own pending counts the one scheduled non-async target.
    assert_eq!(own.load_i32(activation::STATE0_PENDING).unwrap(), 1);
    assert_eq!(
        own.load_u64(activation::SYNC_TIMEOUT).unwrap(),
        0,
        "min of target sync_timeout (0) and the 5 s default"
    );

    // Prepared target: pending reset to required, NOT_TRIGGERED.
    assert_eq!(ready.load_u32(activation::DRIVER_ID).unwrap(), DRIVER_ID);
    assert_eq!(ready.load_i32(activation::STATE0_PENDING).unwrap(), 1);
    assert_eq!(
        ready.load_u32(activation::STATUS).unwrap(),
        activation::STATUS_NOT_TRIGGERED
    );
    assert_eq!(ready.load_u64(activation::PREV_SIGNAL_TIME).unwrap(), 7);

    assert!(trigger(&mut ready, 5000));
    assert!(!trigger(&mut inactive, 5000));
    assert!(!trigger(&mut waiting, 5000));

    assert_eq!(
        ready.load_u32(activation::STATUS).unwrap(),
        activation::STATUS_TRIGGERED
    );
    assert_eq!(ready.load_i32(activation::STATE0_PENDING).unwrap(), 0);
    assert_eq!(ready.load_u64(activation::SIGNAL_TIME).unwrap(), 5000);

    // Inactive target: pending reset and decremented, status untouched.
    assert_eq!(
        inactive.load_u32(activation::STATUS).unwrap(),
        activation::STATUS_INACTIVE
    );
    assert_eq!(inactive.load_i32(activation::STATE0_PENDING).unwrap(), 0);
    assert_eq!(inactive.load_u64(activation::SIGNAL_TIME).unwrap(), 7);

    // Waiting target keeps its status; driver_id points at the new driver.
    assert_eq!(
        waiting.load_u32(activation::STATUS).unwrap(),
        activation::STATUS_FINISHED
    );
    assert_eq!(waiting.load_u32(activation::DRIVER_ID).unwrap(), DRIVER_ID);
}

#[test]
fn target_with_two_inputs_waits_for_both_signals() {
    let mut target = target_region(activation::STATUS_FINISHED, DRIVER_ID);
    target.store_i32(activation::STATE0_REQUIRED, 2).unwrap();
    let mut own = driver_region();
    let mut driver = Driver::new();

    begin(&mut driver, &mut own, 10);
    prepare(&mut driver, &mut target);
    commit(&mut driver, &mut own);

    assert!(!trigger(&mut target, 10));
    assert!(trigger(&mut target, 11));
    assert_eq!(target.load_u64(activation::SIGNAL_TIME).unwrap(), 11);
}

#[test]
fn unfinished_target_counts_an_xrun() {
    let mut own = driver_region();
    let mut target = target_region(activation::STATUS_AWAKE, DRIVER_ID);
    let mut driver = Driver::new();

    begin(&mut driver, &mut own, 3_000_000);

    assert_eq!(
        prepare(&mut driver, &mut target),
        TargetState::Scheduled { xrun: true }
    );
    assert_eq!(target.load_u32(activation::XRUN_COUNT).unwrap(), 1);
    assert_eq!(target.load_u64(activation::XRUN_TIME).unwrap(), 3000);
    assert_eq!(
        target.load_u32(activation::STATUS).unwrap(),
        activation::STATUS_NOT_TRIGGERED
    );
}

#[test]
fn async_target_is_not_counted_in_own_pending() {
    let mut own = driver_region();
    let mut target = target_region(activation::STATUS_FINISHED, DRIVER_ID);
    target
        .store_u32(activation::FLAGS, activation::FLAG_ASYNC)
        .unwrap();
    let mut driver = Driver::new();

    begin(&mut driver, &mut own, 1);
    prepare(&mut driver, &mut target);
    commit(&mut driver, &mut own);

    assert_eq!(own.load_i32(activation::STATE0_PENDING).unwrap(), 0);
}

#[test]
fn start_command_runs_after_targets_drop_pending_sync() {
    let mut own = driver_region();
    own.store_u32(activation::COMMAND, activation::COMMAND_START)
        .unwrap();
    own.store_u64(activation::SYNC_TIMEOUT, 1_000_000_000)
        .unwrap();
    let mut target = target_region(activation::STATUS_FINISHED, DRIVER_ID);
    let mut driver = Driver::new();

    begin(&mut driver, &mut own, 1);
    prepare(&mut driver, &mut target);
    commit(&mut driver, &mut own);

    let sync_bits = activation::BIT_PENDING_SYNC | activation::BIT_PENDING_NEW_POS;
    assert_eq!(
        own.load_u32(activation::COMMAND).unwrap(),
        activation::COMMAND_NONE
    );
    assert_eq!(
        own.load_u32(activation::POSITION + position::STATE)
            .unwrap(),
        position::STATE_STARTING
    );
    assert_eq!(target.load_u32(activation::BITS).unwrap(), sync_bits);

    // 1 s timeout at 1/60 s per cycle, minus the first cycle.
    assert_eq!(own.load_u64(activation::SYNC_LEFT).unwrap(), 59);

    // The follower acknowledges the new position.
    target.store_u32(activation::BITS, 0).unwrap();
    target
        .store_u32(activation::STATUS, activation::STATUS_FINISHED)
        .unwrap();

    begin(&mut driver, &mut own, 2);
    prepare(&mut driver, &mut target);
    commit(&mut driver, &mut own);

    assert_eq!(
        own.load_u32(activation::POSITION + position::STATE)
            .unwrap(),
        position::STATE_RUNNING
    );

    // offset = clock.position (102) - elapsed (one RUNNING duration).
    assert_eq!(
        own.load_i64(activation::POSITION + position::OFFSET)
            .unwrap(),
        101
    );
}

#[test]
fn unfinished_graph_is_recovered_and_completion_records_times() {
    let mut own = driver_region();
    own.store_u32(activation::STATUS, activation::STATUS_AWAKE)
        .unwrap();
    let mut driver = Driver::new();

    let start = begin(&mut driver, &mut own, 100);
    assert_eq!(start.recovered_from, Some(activation::STATUS_AWAKE));
    assert_eq!(
        own.load_u32(activation::STATUS).unwrap(),
        activation::STATUS_FINISHED
    );
    commit(&mut driver, &mut own);

    // Followers finished and triggered the driver's own activation.
    own.store_u32(activation::STATUS, activation::STATUS_TRIGGERED)
        .unwrap();
    let mut view = Activation::new(own.as_mut_slice(), 0).unwrap();
    let have_data = status::HAVE_DATA as i32;

    assert!(
        driver
            .complete_cycle(&mut view, 150, 160, have_data)
            .unwrap()
    );
    assert!(
        !driver
            .complete_cycle(&mut view, 170, 180, have_data)
            .unwrap()
    );

    assert_eq!(view.status().unwrap(), activation::STATUS_FINISHED);
    assert_eq!(view.awake_time().unwrap(), 150);
    assert_eq!(view.finish_time().unwrap(), 160);
    assert_eq!(view.signal_time().unwrap(), 100);
    assert_eq!(view.process_status().unwrap(), have_data);
}
