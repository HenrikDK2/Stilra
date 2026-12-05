//! Account selection and manual usernames before an authentication conversation.

use super::{
    App,
    choices::User,
    input::{BACKSPACE, DOWN, ENTER, ESCAPE, KEYPAD_ENTER, TAB, UP, cycle},
};

use stilra_app::{
    lock_screen::sign_in::{AccountAction, AccountRow, AccountsMenu, Control},
    wl::monotonic_ns,
};

use stilra_wlclient::KeyEvent;

pub(super) enum Picker {
    List {
        filter: String,
        matches: Vec<usize>,
        cursor: usize,
    },
    Manual(String),
}

impl Picker {
    pub fn view<'a>(&'a self, labels: &'a [String]) -> AccountsMenu<'a> {
        match self {
            Self::List {
                filter,
                matches,
                cursor,
            } => AccountsMenu::List {
                labels,
                matches,
                filter,
                cursor: *cursor,
            },
            Self::Manual(name) => AccountsMenu::Manual { name },
        }
    }
}

impl App {
    pub(super) fn selected_user(&self) -> Option<&User> {
        self.other.as_ref().or_else(|| self.users.get(self.user))
    }

    pub(super) fn open_accounts(&mut self) {
        self.picker = Some(if self.users.len() <= AccountRow::CAPACITY {
            Picker::Manual(String::new())
        } else {
            Picker::List {
                filter: String::new(),
                matches: (0..self.users.len()).collect(),
                cursor: if self.other.is_some() {
                    self.users.len()
                } else {
                    self.user
                },
            }
        });
    }

    pub(super) fn account_action(&mut self, action: AccountAction) {
        match action {
            AccountAction::Back => self.picker = None,
            AccountAction::Select(index) => self.select_account(index, None, false),
            AccountAction::Other => self.picker = Some(Picker::Manual(String::new())),
            AccountAction::Continue => {
                if let Some(Picker::Manual(name)) = &self.picker
                    && !name.is_empty()
                {
                    if let Some(index) = self.users.iter().position(|user| user.name == *name) {
                        self.select_account(index, None, false);
                    } else {
                        let user = User {
                            name: name.clone(),
                            label: name.clone(),
                            home: None,
                        };

                        self.select_account(self.user, Some(user), false);
                    }
                }
            }
        }

        self.screens.invalidate();
    }

    pub(super) fn move_account(&mut self, offset: isize) {
        if self.other.is_some() && self.users.get(self.user).is_some() {
            self.select_account(self.user, None, false);
        } else if let Some(index) = self.user.checked_add_signed(offset)
            && index < self.users.len()
        {
            self.switch_account(index);
        }
    }

    pub(super) fn switch_account(&mut self, index: usize) {
        if index != self.user {
            self.select_account(index, None, true);
        }
    }

    fn select_account(&mut self, index: usize, other: Option<User>, animate: bool) {
        let name = other
            .as_ref()
            .unwrap_or_else(|| &self.users[index])
            .name
            .as_str();
        self.session = self
            .remember
            .session(name)
            .and_then(|id| self.sessions.iter().position(|session| session.id == id))
            .unwrap_or(0);
        self.motion.select(index, monotonic_ns(), animate);
        self.user = index;
        self.other = other;
        self.choose();
        self.load_wallpaper();
    }

    pub(super) fn accounts_key(&mut self, event: KeyEvent) {
        let Some(picker) = &mut self.picker else {
            return;
        };

        if matches!(event.key, ESCAPE | TAB) {
            self.picker = None;
            self.focus = Control::User;

            if event.key == TAB {
                self.traverse(event.mods.shift());
            }

            self.screens.invalidate();
            return;
        }

        let action = match picker {
            Picker::List {
                filter,
                matches,
                cursor,
            } => match event.key {
                ENTER | KEYPAD_ENTER => Some(
                    matches
                        .get(*cursor)
                        .map_or(AccountAction::Other, |&index| AccountAction::Select(index)),
                ),
                UP | DOWN => {
                    cycle(
                        cursor,
                        matches.len() + 1,
                        if event.key == UP { -1 } else { 1 },
                    );
                    None
                }
                _ => {
                    if !edit_text(filter, event, true) {
                        return;
                    }

                    let query = filter.to_lowercase();
                    matches.clear();
                    matches.extend(self.users.iter().enumerate().filter_map(|(index, user)| {
                        (user.name.to_lowercase().contains(&query)
                            || user.label.to_lowercase().contains(&query))
                        .then_some(index)
                    }));
                    *cursor = 0;
                    None
                }
            },
            Picker::Manual(name) => match event.key {
                ENTER | KEYPAD_ENTER => Some(AccountAction::Continue),
                _ if edit_text(name, event, false) => None,
                _ => return,
            },
        };

        if let Some(action) = action {
            self.account_action(action);
        } else {
            self.screens.invalidate();
        }
    }
}

fn edit_text(value: &mut String, event: KeyEvent, filter: bool) -> bool {
    if event.key == BACKSPACE {
        return value.pop().is_some();
    }

    if let Some(letter) = event.text
        && !event.mods.ctrl()
        && !letter.is_control()
        && (filter || (!letter.is_whitespace() && letter != '/'))
        && value.len() + letter.len_utf8() <= 256
    {
        value.push(letter);
        return true;
    }

    false
}
