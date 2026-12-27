use super::*;

#[test]
fn draw_wrapped_paints_up_to_the_requested_line_limit() {
    let mut text = Text::hermetic();
    let style = Style::new(14, 400);
    let area = Rect::new(0, 0, 64, 48);
    let color = Rgba::opaque(255, 255, 255);
    let second_line = 64 * style.line() as usize;

    for (max_lines, expected_height, paints_second_line) in
        [(1, style.line(), false), (2, 2 * style.line(), true)]
    {
        let mut pixels = [0; 64 * 48];
        let mut canvas = Canvas::new(&mut pixels, 64, 48, 64);
        let height = text.draw_wrapped(&mut canvas, "ABC\nDEF", style, (area, max_lines), color);

        assert_eq!(height, expected_height);
        assert!(pixels[..second_line].iter().any(|pixel| *pixel != 0));
        assert_eq!(
            pixels[second_line..].iter().any(|pixel| *pixel != 0),
            paints_second_line
        );
    }
}
