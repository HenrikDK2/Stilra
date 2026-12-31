pub use panel_render::screen::Screen;

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
pub(crate) fn dock() -> Screen {
    let mut screen = Screen::default();
    let plan = crate::rail::widgets::Plan {
        apps: vec![stilra_desktop::AppGroup {
            key: "app".into(),
            name: "App".into(),
            ids: vec![],
            installed: true,
            missing: None,
            bookmarked: true,
        }],
        ..Default::default()
    };
    screen.scale = stilra_ui::Scale::from_units(168);
    screen.rail = Some(crate::rail::widgets::Rail::new(
        1080,
        plan,
        &panel_session::Desktop::default(),
        &panel_session::providers::Demo,
    ));
    screen.dirty = vec![false; screen.rail.as_ref().unwrap().widgets.len() + 1];
    screen
}
