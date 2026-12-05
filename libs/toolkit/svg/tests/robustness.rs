//! Damaged SVG text fails cleanly or renders something: no panic, hang or huge allocation.

use stilra_svg::render;
use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const DOCUMENT: &str = r##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 32 32">
  <style>.a { fill: #336699; stroke: red }</style>
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#ff0000"/>
      <stop offset="1" stop-color="rgb(0,0,255)" stop-opacity="0.5"/>
    </linearGradient>
  </defs>
  <g transform="translate(2 2) rotate(10) scale(1.5)" opacity="0.8">
    <rect class="a" x="1" y="1" width="10" height="10" rx="2"/>
    <circle cx="20" cy="10" r="5" fill="url(#g)"/>
    <ellipse cx="10" cy="24" rx="6" ry="3" fill="lime"/>
    <path d="M2 28 C 6 20, 12 20, 16 28 S 24 30 28 22 A 4 4 0 0 1 30 26 Z"
          fill="none" stroke="#000"/>
    <polygon points="4,4 8,4 6,8" fill="olive"/>
    <line x1="0" y1="0" x2="30" y2="30" stroke="blue" stroke-width="2"/>
  </g>
</svg>"##;

#[test]
fn renderer_survives_damaged_documents() {
    robustness("svg", &[DOCUMENT.as_bytes()], |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let _ = render(&text, 16, 16);
    });
}
