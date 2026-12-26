use super::activate_rail;
use crate::dashboard::details::{CardFocus, Prompt};
use crate::dashboard::drawer::SliderKey;
use stilra_app::text_field::ClipboardCommand;
use stilra_input::keys::{
    KEY_COMPOSE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_ESC, KEY_F10, KEY_HOME, KEY_KEYPAD_ENTER,
    KEY_LEFT, KEY_MENU, KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_RIGHT, KEY_SPACE, KEY_T, KEY_TAB, KEY_UP,
};
use stilra_wlclient::KeyEvent;

/// Applies one key press to the screen that has keyboard focus.
pub fn press(screen: &mut crate::Screen, event: KeyEvent, serial: u32) {
    let key = event.key;

    if key == KEY_ESC && screen.cancel_tray_press() {
        return;
    }

    if screen.app_menu.is_some() {
        screen.app_menu_key(key);
        return;
    }

    if is_menu_key(&event) && screen.menu_for_focus(serial) {
        return;
    }

    if screen.options.reply.is_some() {
        screen.reply_key(event);
        return;
    }

    if screen.detail == Some(crate::dashboard::popup::Detail::Calendar) {
        calendar_key(screen, event);
        return;
    }

    if screen.options.control == Some(crate::dashboard::popup::Control::Ethernet)
        && screen.options.focus == CardFocus::Row
        && !event.repeated
        && matches!(
            ClipboardCommand::for_key(event.sym, event.mods),
            Some(ClipboardCommand::Copy)
        )
    {
        screen.choose();
        return;
    }
    if switch_key(screen, event) {
        return;
    }

    if screen.detail
        == Some(crate::dashboard::popup::Detail::Status(
            crate::dashboard::popup::Control::Volume,
        ))
        && matches!(key, KEY_LEFT | KEY_RIGHT)
        && screen.options.focus != CardFocus::Row
    {
        screen.options.focus = CardFocus::AudioTab;
        screen.audio_tab(key == KEY_RIGHT);
        screen.damage_detail();
        return;
    }

    if !event.mods.shift() && slider_key(screen, key) {
        return;
    }

    if key == KEY_TAB
        && event.mods.shift()
        && screen.options.control == Some(crate::dashboard::popup::Control::Volume)
        && screen.options.focus == CardFocus::Row
        && screen.options.selected == screen.options.first_selectable()
    {
        screen.options.focus = CardFocus::AudioTab;
        screen.damage_detail();
        return;
    }

    if screen.detail.is_some() && !screen.options.rows.is_empty() {
        match key {
            KEY_UP => screen.options.selected = screen.options.step(screen.options.selected, false),
            KEY_TAB if screen.options.focus != CardFocus::Row => {
                screen.options.selected = screen.options.first_selectable()
            }
            KEY_TAB if event.mods.shift() => {
                screen.options.selected = screen.options.step(screen.options.selected, false)
            }
            KEY_DOWN | KEY_TAB => {
                screen.options.selected = screen.options.step(screen.options.selected, true)
            }
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE => {
                if screen.options.control == Some(crate::dashboard::popup::Control::Ethernet)
                    && (screen.options.focus != CardFocus::Row || event.repeated)
                {
                    return;
                }
                screen.choose();
                return;
            }
            _ => {}
        }

        if matches!(key, KEY_UP | KEY_DOWN | KEY_TAB) {
            screen.options.scroll = None;
            screen.reveal_history();
            screen.options.focus = CardFocus::Row;
            screen.damage_detail();
            return;
        }
    }

    if super::rail::activate_tray(screen, key, serial) {
        return;
    }

    navigate(screen, key, event.mods.shift());
}

fn switch_key(screen: &mut crate::Screen, event: KeyEvent) -> bool {
    if !screen.drawer_card().is_some_and(|card| card.has_switch()) {
        return false;
    }

    let options = &mut screen.options;
    let first = options.first_selectable();
    let has_rows = options
        .rows
        .get(first)
        .is_some_and(crate::dashboard::details::Row::selectable);
    match (event.key, options.focus == CardFocus::Switch) {
        (KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE, true) => {
            screen.click_card(crate::dashboard::drawer::CardHit::Switch)
        }
        (KEY_TAB, true) if has_rows => {
            options.focus = CardFocus::Row;
            options.selected = first;
        }
        (KEY_TAB, false)
            if options.focus != CardFocus::Row
                || event.mods.shift() && options.selected == first =>
        {
            options.focus = CardFocus::Switch;
        }

        (KEY_TAB, true) => {}
        _ => return false,
    }

    screen.reveal_history();
    screen.damage_detail();

    true
}

/// The Menu key, or Shift+F10.
fn is_menu_key(event: &KeyEvent) -> bool {
    matches!(event.key, KEY_COMPOSE | KEY_MENU) || (event.key == KEY_F10 && event.mods.shift())
}

/// Calendar captures navigation until it closes.
fn calendar_key(screen: &mut crate::Screen, event: KeyEvent) {
    match event.key {
        KEY_ESC => screen.detail = None,
        KEY_LEFT | KEY_PAGE_UP => screen.calendar.month.step(-1),
        KEY_RIGHT | KEY_PAGE_DOWN => screen.calendar.month.step(1),
        KEY_HOME | KEY_T => screen.calendar.month.show_today(),
        KEY_TAB => screen.calendar.tab(event.mods.shift()),
        KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if screen.calendar.focus.is_some() => {
            screen.calendar.click(screen.calendar.focus);
        }
        _ => return,
    }

    screen.calendar.keep_focus_visible();

    if let Some(popup) = &mut screen.popup {
        popup.dirty = true;
    }
}

fn navigate(screen: &mut crate::Screen, key: u32, shift: bool) {
    let Some(rail) = &screen.rail else { return };

    if key == KEY_ESC
        && matches!(
            screen.drawer,
            Some(crate::dashboard::drawer::View::Section(_))
        )
        && matches!(
            screen.detail,
            None | Some(crate::dashboard::popup::Detail::Status(_))
        )
    {
        screen.close_drawer();
        return;
    }

    if key == KEY_ESC && screen.detail.take().is_some() {
        if screen.drawer.is_some() {
            screen.dirty[rail.widgets.len() + 3] = true;
        }

        return;
    }

    if key == KEY_ESC && screen.drawer.is_some() {
        screen.close_drawer();
        return;
    }

    if screen.drawer.is_some() {
        let current = screen.drawer_input.focus.current();
        let Some(index) = current.or_else(|| screen.drawer_step(None, true)) else {
            return;
        };

        if key == KEY_TAB && screen.step_media(!shift) {
            return;
        }
        if matches!(key, KEY_UP | KEY_DOWN | KEY_LEFT) {
            screen.playback.focus = Default::default();
        }

        let change = match key {
            KEY_TAB if shift => screen
                .drawer_input
                .focus
                .set(screen.drawer_step(current, false)),
            KEY_UP | KEY_LEFT => screen
                .drawer_input
                .focus
                .set(screen.drawer_step(current, false)),
            KEY_RIGHT => {
                screen.drawer_detail(index);
                return;
            }
            KEY_DOWN | KEY_TAB => screen
                .drawer_input
                .focus
                .set(screen.drawer_step(current, true)),
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE => {
                screen.activate_control(index, None);
                return;
            }
            _ => return,
        };

        screen.mark_drawer(change);
        return;
    }

    if matches!(key, KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE) {
        activate_rail(
            screen,
            screen.rail.as_ref().and_then(|rail| rail.focus.current()),
            None,
        );
        return;
    }

    if key == KEY_TAB && shift && rail.focus.current().is_none() {
        let last = rail.widgets.iter().rposition(|widget| !widget.invisible());
        screen.focus_rail(last);
        return;
    }

    let pos = rail.focus.current().unwrap_or(0);

    let index = match key {
        KEY_UP | KEY_DOWN | KEY_LEFT | KEY_RIGHT | KEY_TAB if rail.focus.current().is_none() => {
            Some(0)
        }
        KEY_TAB if shift => Some(pos.saturating_sub(1)),
        KEY_UP | KEY_LEFT => Some(pos.saturating_sub(1)),
        KEY_DOWN | KEY_RIGHT | KEY_TAB => Some((pos + 1).min(rail.widgets.len() - 1)),
        KEY_ESC => None,
        _ => return,
    };

    // Skip hidden widgets in the direction of travel; stay put at either end.
    let index = match index {
        Some(mut index) => {
            let forward = index >= pos;

            while rail.widgets[index].invisible() {
                match (forward, index) {
                    (true, i) if i + 1 < rail.widgets.len() => index += 1,
                    (false, i) if i > 0 => index -= 1,
                    _ => return,
                }
            }

            Some(index)
        }
        None => None,
    };

    screen.focus_rail(index)
}

mod reply;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use tests::test_screen;

fn slider_key(screen: &mut crate::Screen, key: u32) -> bool {
    use crate::dashboard::drawer::STEP_PERCENT;
    let slider = match key {
        KEY_LEFT => Some(SliderKey::Step(-STEP_PERCENT)),
        KEY_RIGHT => Some(SliderKey::Step(STEP_PERCENT)),
        KEY_DOWN if screen.detail.is_none() => Some(SliderKey::Step(-STEP_PERCENT)),
        KEY_UP if screen.detail.is_none() => Some(SliderKey::Step(STEP_PERCENT)),
        KEY_PAGE_UP => Some(SliderKey::Step(2 * STEP_PERCENT)),
        KEY_PAGE_DOWN => Some(SliderKey::Step(-2 * STEP_PERCENT)),
        KEY_HOME => Some(SliderKey::Minimum),
        KEY_END => Some(SliderKey::Maximum),
        _ => None,
    };

    slider.is_some_and(|key| screen.adjust_slider(key))
}
