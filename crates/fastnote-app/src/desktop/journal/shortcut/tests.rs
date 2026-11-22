use super::*;

fn date(value: &str) -> NaiveDate {
    value.parse().unwrap()
}

#[test]
fn test_today_intent_opens_and_focuses_only_once_after_matching_editor_is_ready() {
    let today = date("2026-11-22");
    let route = Route::Journal { date: today };
    let mut request = JournalShortcut::default();
    request.request(today);
    assert!(request.pending());
    assert_eq!(request.take_focus(route, true, false, Some(today)), None);
    assert_eq!(request.take_open(route, true, false), Some(today));
    assert_eq!(request.take_open(route, true, false), None);
    assert_eq!(request.take_focus(route, true, false, None), None);
    assert_eq!(
        request.take_focus(route, true, false, Some(today)),
        Some(today)
    );
    assert_eq!(request.take_focus(route, true, false, Some(today)), None);
    assert!(!request.pending());
}

#[test]
fn test_hidden_unready_modal_or_other_route_preserves_unconsumed_intent_without_focusing() {
    let today = date("2026-11-22");
    let mut request = JournalShortcut::default();
    request.request(today);
    for (route, visible, blocked) in [
        (Route::Journal { date: today }, false, false),
        (Route::Journal { date: today }, true, true),
        (Route::Today, true, false),
        (
            Route::Journal {
                date: date("2026-11-21"),
            },
            true,
            false,
        ),
    ] {
        let before = request;
        assert_eq!(request.take_open(route, visible, blocked), None);
        assert_eq!(
            request.take_focus(route, visible, blocked, Some(today)),
            None
        );
        assert_eq!(request, before);
    }
}

#[test]
fn test_later_navigation_and_hide_reset_prevent_late_editor_focus() {
    let today = date("2026-11-22");
    let route = Route::Journal { date: today };
    let mut request = JournalShortcut::default();
    request.request(today);
    request.retain_navigation(&route.to_action());
    assert_eq!(request.take_open(route, true, false), Some(today));
    assert_eq!(request.take_focus(route, false, false, Some(today)), None);
    assert_eq!(request.take_focus(route, true, true, Some(today)), None);
    assert_eq!(
        request.take_focus(route, true, false, Some(date("2026-11-21"))),
        None
    );
    request.retain_navigation("navigate:日历");
    assert!(!request.pending());
    assert_eq!(request.take_focus(route, true, false, Some(today)), None);
    request.request(today);
    request.retain_navigation("back");
    assert!(!request.pending());
    request.request(today);
    request = JournalShortcut::default();
    assert_eq!(request.take_open(route, true, false), None);
}

#[test]
fn test_failed_old_date_cannot_cancel_a_new_date_intent() {
    let first = date("2026-12-31");
    let second = date("2027-01-01");
    let mut request = JournalShortcut::default();
    request.request(first);
    request.request(first);
    request.request(second);
    request.fail(first);
    assert_eq!(
        request.take_open(Route::Journal { date: first }, true, false),
        None
    );
    assert_eq!(
        request.take_open(Route::Journal { date: second }, true, false),
        Some(second)
    );
    request.fail(second);
    assert!(!request.pending());
    assert_eq!(
        request.take_focus(Route::Journal { date: second }, true, false, Some(second)),
        None
    );
}
