use super::*;

#[test]
fn small_and_normal_content_preserves_readable_bounds_without_overlap() {
    for (width, height) in [(480.0, 680.0), (680.0, 480.0), (1164.0, 760.0)] {
        let layout = content_layout(width, height);
        assert!(layout.width >= 900.0 && layout.height >= 660.0);
        assert_eq!(layout.left, (layout.width * 0.38).clamp(200.0, 440.0));
        for &(id, x, y, w, h) in &layout.controls {
            assert!(x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0);
            assert!(x + w <= layout.width && y + h <= layout.height);
            for &(other, ox, oy, ow, oh) in &layout.controls {
                if id >= other {
                    continue;
                }
                assert!(
                    x + w <= ox || ox + ow <= x || y + h <= oy || oy + oh <= y,
                    "Controls {id} and {other} overlap at {width}x{height}"
                );
            }
        }
    }
}

#[test]
fn scrolling_and_keyboard_focus_reach_every_control_at_small_viewports() {
    for (width, height) in [(480.0, 680.0), (680.0, 480.0), (1164.0, 760.0)] {
        let layout = content_layout(width, height);
        for &(id, x, y, w, h) in &layout.controls {
            for (start, length, page, extent) in
                [(x, w, width, layout.width), (y, h, height, layout.height)]
            {
                let max_scroll = (extent - page).max(0.0) as i32;
                let focused = reveal_offset(0, start, length, page).clamp(0, max_scroll);
                assert!(
                    start >= focused as f64 && start < focused as f64 + page,
                    "Control {id} cannot receive visible focus at {width}x{height}"
                );
                if length < page {
                    assert!(start + length <= focused as f64 + page);
                }
                for point in [start, start + length - 1.0] {
                    let scroll = reveal_offset(0, point, 1.0, page).clamp(0, max_scroll);
                    assert!(
                        point >= scroll as f64 && point < scroll as f64 + page,
                        "Control {id} is unreachable at {width}x{height}"
                    );
                }
                if extent <= page {
                    assert_eq!(max_scroll, 0);
                }
            }
        }
    }
}

#[test]
fn details_include_effect_caution_requirements_and_source() {
    let mut tweak = crate::catalog::all().remove(0);
    tweak.admin = true;
    tweak.restart = true;
    let text = tweak_details(&tweak);
    for expected in [
        tweak.name,
        tweak.description,
        tweak.caution,
        tweak.source,
        tweak.risk.label(),
        "Administrator: required",
        "required; see caution",
    ] {
        assert!(text.contains(expected), "Missing detail: {expected}");
    }
    tweak.admin = false;
    tweak.restart = false;
    let text = tweak_details(&tweak);
    assert!(text.contains("Administrator: not required"));
    assert!(text.contains("not marked as required"));
}

#[test]
fn review_text_explains_ready_skipped_and_unavailable_rows() {
    let tweak = crate::catalog::all().remove(0);
    let rows: Vec<_> = [
        PlanStatus::Change,
        PlanStatus::AlreadySet,
        PlanStatus::Unavailable("Component is not installed".into()),
    ]
    .into_iter()
    .map(|status| PlanRow {
        tweak: tweak.clone(),
        before: None,
        after: None,
        status,
    })
    .collect();
    let text = review_details(&rows);
    for expected in [
        "REVIEW: 1 changes ready",
        "Nothing has been applied",
        "Ready to change",
        "Already set - skipped",
        "Unavailable - skipped: Component is not installed",
        "Current value",
        "Intended value",
        tweak.source,
        tweak.caution,
    ] {
        assert!(text.contains(expected), "Missing review text: {expected}");
    }
}

#[test]
fn selection_replaces_overlapping_power_values_and_plan_batches() {
    let catalog = crate::catalog::all();
    let minimums: Vec<_> = catalog
        .iter()
        .filter(|t| {
            matches!(t.operation,
        Operation::PowerValue { setting, .. } if setting == crate::power::PROCTHROTTLEMIN)
        })
        .collect();
    assert!(minimums.len() >= 2);
    let plan = catalog
        .iter()
        .find(|t| matches!(t.operation, Operation::PowerPlan { .. }))
        .unwrap();
    let mut selected = BTreeSet::new();
    toggle_selection(&mut selected, &catalog, minimums[0]);
    toggle_selection(&mut selected, &catalog, minimums[1]);
    assert_eq!(selected, BTreeSet::from([minimums[1].id]));
    toggle_selection(&mut selected, &catalog, plan);
    assert_eq!(selected, BTreeSet::from([plan.id]));
    toggle_selection(&mut selected, &catalog, minimums[0]);
    assert_eq!(selected, BTreeSet::from([minimums[0].id]));
    toggle_selection(&mut selected, &catalog, minimums[0]);
    assert!(selected.is_empty());
}
