use super::Key;
use stilra_ui_core::Theme;
use wm_desktop_model::focus::WORKSPACES;
use wm_state::anim::overview::{Cards, chrome::Chrome};

#[test]
fn release_drops_chrome_buffers_and_keeps_generation() {
    let mut chrome = Chrome::default();
    let output = stilra_ui_core::Rect::new(0, 0, 1280, 720);
    let cards = Cards {
        grid: stilra_ui_core::widgets::WorkspaceGrid::new(output, 2, 1.0),
        workspaces: [0; WORKSPACES],
        count: 2,
    };
    let key = Key {
        cards,
        states: [[0; 3]; WORKSPACES],
        enabled: true,
        theme: [0; 7],
    };
    let theme = Theme::default();
    chrome.prepare(key, &theme);

    let (rect, bytes, first_gen) = chrome.pixels().expect("prepared chrome");
    assert!(rect.w > 0 && rect.h > 0);
    assert_eq!(bytes.len(), chrome.argb.len() * 4);
    assert_eq!(bytes, stilra_sys::memory::pixel_bytes(&chrome.argb));
    assert!(chrome.text.is_some());
    assert!(chrome.argb.capacity() > 0);

    chrome.release();
    assert!(chrome.pixels().is_none());
    assert!(chrome.key.is_none());
    assert!(chrome.text.is_none());
    assert_eq!(chrome.argb.capacity(), 0);
    assert_eq!(chrome.generation, first_gen);
}
