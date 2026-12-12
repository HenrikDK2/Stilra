use super::*;

pub(super) fn layout(
    bar: &mut PathBar,
    area: Rect,
    path: &Path,
    home: Option<&Path>,
    text: &mut Text,
    scale: Scale,
) {
    // Under Home, replace the entire home prefix. Elsewhere keep the
    // absolute path (including the drive) after the Home shortcut.
    let home = home.filter(|path| path.is_absolute());
    let paths = path
        .ancestors()
        .take_while(|ancestor| Some(*ancestor) != home)
        .chain(home);
    bar.crumbs
        .layout(area, scale, text, paths, |path| crumb_label(path, home));
}

fn crumb_label<'a>(path: &'a Path, home: Option<&Path>) -> Crumb<'a> {
    if Some(path) == home {
        Crumb::Icon(IconKind::Home)
    } else if path == Path::new("/") {
        Crumb::Icon(IconKind::Drive)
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
    fn home_and_root_clicks_match_drop_targets() {
        let home = Path::new("/users/me");
        let mut bar = PathBar::default();
        let mut text = Text::new("Inter", "monospace");
        let area = Rect::new(0, 0, 800, 32);
        for (path, expected) in [
            ("/users/me", vec![home]),
            ("/users/me/docs", vec![home, Path::new("/users/me/docs")]),
            ("/", vec![home, Path::new("/")]),
            ("/users", vec![home, Path::new("/"), Path::new("/users")]),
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
