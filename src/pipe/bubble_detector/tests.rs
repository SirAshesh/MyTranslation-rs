use super::*;
use crate::model::LineInfo;

fn bubble_at(x1: f32, y1: f32, x2: f32, y2: f32) -> Bubble {
    Bubble {
        id: 1,
        x1,
        y1,
        x2,
        y2,
        cx: (x1 + x2) / 2.0,
        cy: (y1 + y2) / 2.0,
        w: x2 - x1,
        h: y2 - y1,
        oriented_w: x2 - x1,
        oriented_h: y2 - y1,
        angle_rad: 0.0,
        is_left_aligned: false,
        source_text: String::new(),
        lines: Vec::new(),
    }
}

fn zones() -> BubbleZones {
    BubbleZones {
        bubbles: vec![[0.0, 0.0, 100.0, 100.0]],
        text_in_bubble: vec![[20.0, 20.0, 80.0, 80.0]],
        text_free: vec![[200.0, 0.0, 300.0, 50.0], [0.0, 90.0, 100.0, 100.0]],
    }
}

fn bubble_with_line(x1: f32, y1: f32, x2: f32, y2: f32) -> Bubble {
    let mut bubble = bubble_at(x1, y1, x2, y2);
    bubble.lines.push(LineInfo {
        quad: [[x1, y1], [x2, y1], [x2, y2], [x1, y2]],
        x1,
        y1,
        x2,
        y2,
        cx: (x1 + x2) / 2.0,
        cy: (y1 + y2) / 2.0,
        w: x2 - x1,
        h: y2 - y1,
        true_w: x2 - x1,
        true_h: y2 - y1,
        angle_rad: 0.0,
        text: String::new(),
        score: 1.0,
    });
    bubble
}

#[test]
fn reports_text_zones_without_enough_line_coverage() {
    let zones = zones();
    assert_eq!(zones.uncovered_text(&[], f32::MAX), vec![[20.0, 20.0, 80.0, 80.0]]);
    assert!(zones
        .uncovered_text(&[bubble_with_line(20.0, 20.0, 80.0, 70.0)], f32::MAX)
        .is_empty());
    assert_eq!(
        zones
            .uncovered_text(&[bubble_with_line(20.0, 20.0, 80.0, 40.0)], f32::MAX)
            .len(),
        1
    );
}

#[test]
fn skips_text_zones_larger_than_the_area_cap() {
    assert!(zones().uncovered_text(&[], 100.0).is_empty());
}

#[test]
fn holds_text_inside_bubble_zones() {
    assert!(zones().holds(&bubble_at(30.0, 30.0, 70.0, 70.0)));
}

#[test]
fn rejects_text_in_free_zone_or_outside_everything() {
    assert!(!zones().holds(&bubble_at(210.0, 10.0, 290.0, 40.0)));
    assert!(!zones().holds(&bubble_at(500.0, 500.0, 600.0, 600.0)));
    assert!(!zones().holds(&bubble_at(10.0, 92.0, 90.0, 98.0)));
}
