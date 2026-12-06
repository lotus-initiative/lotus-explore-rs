// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: Contributors to the lotus-explore-rs project

const SOURCE: &str = include_str!("../virtualization_controller.rs");

/// A frame must not outlive its closure.
///
/// The measurement is queued with `request_animation_frame`, and the browser keeps a
/// handle to call. Holding the closure in a component-owned signal looks like the tidy
/// answer -- it ties the closure's lifetime to the component's. It is the wrong
/// answer: unmounting the table drops the closure while the queued frame survives,
/// and every frame afterwards throws "closure invoked recursively or after being
/// dropped". The closure is forgotten on purpose.
///
/// This gate exists because the opposite was tried, and it replaced one panic with
/// another.
#[test]
fn the_measurement_closure_is_reclaimable_and_never_dropped_early() {
    assert!(
        SOURCE.contains("request_reclaimable_animation_frame"),
        "measurement frames must go through request_reclaimable_animation_frame so completed callbacks are reclaimed"
    );
    let forget_call = concat!(".for", "get()");
    assert!(
        !SOURCE.contains(forget_call),
        "measurement frames must reclaim completed closures instead of leaking via .forget()"
    );
}

/// A frame callback outlives the signal it writes, so the write cannot panic.
#[test]
fn the_measurement_write_survives_a_dropped_signal() {
    let try_write = concat!("row_height_px.try_", "write()");
    assert!(
        SOURCE.contains(try_write),
        "the measurement write must be fallible: a frame in flight when the table \
         unmounts arrives after the signal is gone"
    );
    let closure_body = SOURCE
        .split_once("request_reclaimable_animation_frame")
        .map_or("", |(_, rest)| rest);
    assert!(
        !closure_body.is_empty(),
        "expected request_reclaimable_animation_frame in source"
    );
    let unguarded = concat!("row_height_px.", "set(");
    assert!(
        !closure_body.contains(unguarded),
        "an unguarded write on the measurement signal inside the async frame closure \
         is the panic this replaced"
    );
}
