use std::time::{Duration, Instant};

use desktop_organizer_platform::desktop_click::DoubleClickDetector;

#[test]
fn double_click_detector_respects_interval_distance_and_triple_click_debounce() {
    let mut det = DoubleClickDetector::new(Duration::from_millis(400), 8);
    let t0 = Instant::now();

    assert!(!det.register_click(100, 100, t0));
    // Within 400ms and <= 8px Manhattan distance -> triggers double-click.
    assert!(det.register_click(103, 102, t0 + Duration::from_millis(180)));
    // Immediate third click must NOT trigger a second double-click.
    assert!(!det.register_click(103, 102, t0 + Duration::from_millis(260)));

    // Too far apart -> does not trigger.
    assert!(!det.register_click(200, 200, t0 + Duration::from_millis(320)));

    // Too slow (> 400ms) -> does not trigger.
    assert!(!det.register_click(200, 200, t0 + Duration::from_millis(850)));
    // Subsequent fast click at same spot -> triggers cleanly.
    assert!(det.register_click(201, 200, t0 + Duration::from_millis(1050)));
}
