use super::*;

pub(super) fn layout(
    bar: &mut PathBar,
    area: Rect,
    path: &Path,
    home: Option<&Path>,
    text: &mut Text,
    scale: Scale,
) {
    // Replace the Home prefix only when it belongs to this path.
    let home = home.filter(|home| home.is_absolute() && path.starts_with(home));
    let paths = path
        .ancestors()
        .take_while(|ancestor| Some(*ancestor) != home)
        .chain(home);
    bar.crumbs
        .layout(area, scale, text, paths, |path| crumb_label(path, home));
}

fn crumb_label<'a>(path: &'a Path, home: Option<&Path>) -> Crumb<'a> {
    if path == Path::new("/") {
        Crumb::Icon(IconKind::Drive)
    } else if Some(path) == home {
        Crumb::Icon(IconKind::Home)
    } else {
        Crumb::Text(
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_keeps_the_drive_icon_even_when_home_is_root() {
        let root = Path::new("/");
        assert!(matches!(
            crumb_label(root, Some(root)),
            Crumb::Icon(IconKind::Drive)
        ));
    }

    #[test]
    fn home_and_root_clicks_match_drop_targets() {
        let home = Path::new("/users/me");
        let mut bar = PathBar::default();
        let mut text = Text::new("Inter", "monospace");
        let area = Rect::new(0, 0, 800, 32);
        for (path, expected) in [
            ("/users/me", vec![home]),
            ("/users/me/docs", vec![home, Path::new("/users/me/docs")]),
            ("/", vec![Path::new("/")]),
            ("/users", vec![Path::new("/"), Path::new("/users")]),
            (
                "/users/me-too",
                vec![
                    Path::new("/"),
                    Path::new("/users"),
                    Path::new("/users/me-too"),
                ],
            ),
            (
                "/usr/share",
                vec![Path::new("/"), Path::new("/usr"), Path::new("/usr/share")],
            ),
        ] {
            layout(
                &mut bar,
                area,
                Path::new(path),
                Some(home),
                &mut text,
                Scale::ONE,
            );
            let mut targets = Vec::new();
            for x in 0..area.width {
                if let Some((hit, target)) = bar.drop_target(x, 16)
                    && x == hit.x
                {
                    targets.push(target.to_owned());
                    bar.crumbs.button(x, 16, true, 1);
                    assert_eq!(bar.crumbs.button(x, 16, false, 2).2, targets.last());
                }
            }
            assert_eq!(targets, expected);
        }
    }
}
