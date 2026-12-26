use super::*;

#[test]
fn strokes_hit_visible_edges_only() {
    for (tool, edge, clear) in [
        (Tool::Highlighter, (50, 68), (50, 72)),
        (Tool::Arrow, (46, 70), (46, 78)),
    ] {
        let mut marks = Annotations::default();
        marks.begin(tool, (10, 50), Rgba::BLACK, 10);
        marks.motion((80, 50));
        marks.finish(String::new());
        assert!(marks.select(edge).is_some());
        assert!(marks.select(clear).is_none());
    }
}

#[test]
fn effects_cover_both_drag_endpoints() {
    for end in [99, 149] {
        let mut marks = Annotations::default();
        marks.begin(Tool::Pixelate, (end - 3, end - 3), Rgba::BLACK, 4);
        marks.motion((end, end));
        marks.finish(String::new());
        let area = marks.marks[0].area();
        assert!(area.contains(end, end));
        assert!(!area.contains(end + 1, end));
    }
}
