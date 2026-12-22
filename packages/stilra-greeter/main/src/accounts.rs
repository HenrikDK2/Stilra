//! Account selection and manual usernames before an authentication conversation.

use super::{App, choices::User, input::cycle};

use stilra_input::keys::{KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_TAB, KEY_UP};
use stilra_lock_screen::sign_in::{
    AccountAction, AccountMotion, AccountRow, AccountsMenu, Control,
};

use stilra_app::{
    text_field::{self, Paste},
    ui::TextEdit,
    wl::monotonic_ns,
};

use stilra_wlclient::KeyEvent;

pub(super) enum Picker {
    List {
        filter: TextEdit,
        matches: Vec<usize>,
        cursor: usize,
    },
    Manual(TextEdit),
}

impl Picker {
    pub fn field(&mut self) -> &mut TextEdit {
        match self {
            Self::List { filter, .. } | Self::Manual(filter) => filter,
        }
    }

    pub fn field_ref(&self) -> &TextEdit {
        match self {
            Self::List { filter, .. } | Self::Manual(filter) => filter,
        }
    }

    fn refresh(&mut self, users: &[User]) {
        if let Self::List {
            filter,
            matches,
            cursor,
        } = self
        {
            let query = filter.value().to_lowercase();
            matches.clear();
            matches.extend(users.iter().enumerate().filter_map(|(index, user)| {
                (user.name.to_lowercase().contains(&query)
                    || user.label.to_lowercase().contains(&query))
                .then_some(index)
            }));
            *cursor = 0;
        }
    }

    pub fn paste(&mut self, paste: Paste, users: &[User]) -> bool {
        let manual = matches!(self, Self::Manual(_));
        let edit = self.field();

        if !paste.apply_if(
            edit,
            |text| !manual || text.chars().all(valid_name_character),
            256,
        ) {
            return false;
        }
        self.refresh(users);

        true
    }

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

/// The accounts to sign in with and which one is chosen.
pub(super) struct Accounts {
    pub users: Vec<User>,
    /// Text of each user in the account list.
    pub labels: Vec<String>,
    /// The chosen user, behind a manually entered one.
    pub selected: usize,
    pub other: Option<User>,
    pub picker: Option<Picker>,
    pub motion: AccountMotion,
}

impl Accounts {
    pub fn new(users: Vec<User>, selected: usize) -> Self {
        let labels = users
            .iter()
            .map(|user| {
                if user.label == user.name {
                    user.label.clone()
                } else {
                    format!("{} · {}", user.label, user.name)
                }
            })
            .collect();

        Self {
            users,
            labels,
            selected,
            other: None,
            picker: None,
            motion: AccountMotion::new(selected),
        }
    }

    pub fn current(&self) -> Option<&User> {
        self.other
            .as_ref()
            .or_else(|| self.users.get(self.selected))
    }
}

impl App {
    pub(super) fn selected_user(&self) -> Option<&User> {
        self.accounts.current()
    }

    pub(super) fn open_accounts(&mut self) {
        self.accounts.picker = Some(if self.accounts.users.len() <= AccountRow::CAPACITY {
            Picker::Manual(TextEdit::default())
        } else {
            Picker::List {
                filter: TextEdit::default(),
                matches: (0..self.accounts.users.len()).collect(),
                cursor: if self.accounts.other.is_some() {
                    self.accounts.users.len()
                } else {
                    self.accounts.selected
                },
            }
        });
    }

    pub(super) fn account_action(&mut self, action: AccountAction) {
        match action {
            AccountAction::Back => self.accounts.picker = None,
            AccountAction::Select(index) => self.select_account(index, None),
            AccountAction::Other => {
                self.accounts.picker = Some(Picker::Manual(TextEdit::default()))
            }
            AccountAction::Continue => {
                if let Some(Picker::Manual(name)) = &self.accounts.picker
                    && !name.is_empty()
                {
                    if let Some(index) = self
                        .accounts
                        .users
                        .iter()
                        .position(|user| user.name == name.value())
                    {
                        self.select_account(index, None);
                    } else {
                        let user = User {
                            name: name.value().to_owned(),
                            label: name.value().to_owned(),
                            shown: name.value().to_owned(),
                            home: None,
                            uid: None,
                        };

                        self.select_account(self.accounts.selected, Some(user));
                    }
                }
            }
        }

        self.screens.invalidate();
    }

    pub(super) fn move_account(&mut self, offset: isize) {
        if self.accounts.other.is_some()
            && self.accounts.users.get(self.accounts.selected).is_some()
        {
            self.select_account(self.accounts.selected, None);
        } else if let Some(index) = self.accounts.selected.checked_add_signed(offset)
            && index < self.accounts.users.len()
        {
            self.switch_account(index);
        }
    }

    pub(super) fn switch_account(&mut self, index: usize) {
        if index != self.accounts.selected {
            self.select_account(index, None);
        }
    }

    fn select_account(&mut self, index: usize, other: Option<User>) {
        let name = other
            .as_ref()
            .unwrap_or_else(|| &self.accounts.users[index])
            .name
            .as_str();
        self.sessions.recall(self.remember.session(name));
        // Only a listed account has a destination in the carousel.
        self.accounts
            .motion
            .select(index, monotonic_ns(), other.is_none());
        self.accounts.selected = index;
        self.accounts.other = other;
        self.choose();
        self.load_wallpaper();
    }

    pub(super) fn accounts_key(&mut self, event: KeyEvent) {
        let Some(picker) = &mut self.accounts.picker else {
            return;
        };

        if matches!(event.key, KEY_ESC | KEY_TAB) {
            self.accounts.picker = None;
            self.focus = Control::User;

            if event.key == KEY_TAB {
                self.traverse(event.mods.shift());
            }

            self.screens.invalidate();
            return;
        }

        if let Some(clipboard) = &mut self.clipboard
            && clipboard.key(&self.queue, self.seat.serial(), picker.field(), event, true)
        {
            picker.refresh(&self.accounts.users);
            self.screens.invalidate();
            return;
        }

        let action = match picker {
            Picker::List {
                filter,
                matches,
                cursor,
            } => match event.key {
                KEY_ENTER | KEY_KEYPAD_ENTER => Some(
                    matches
                        .get(*cursor)
                        .map_or(AccountAction::Other, |&index| AccountAction::Select(index)),
                ),
                KEY_UP | KEY_DOWN => {
                    cycle(
                        cursor,
                        matches.len() + 1,
                        if event.key == KEY_UP { -1 } else { 1 },
                    );
                    None
                }
                _ => {
                    if !edit_text(filter, event, true) {
                        return;
                    }

                    picker.refresh(&self.accounts.users);
                    None
                }
            },
            Picker::Manual(name) => match event.key {
                KEY_ENTER | KEY_KEYPAD_ENTER => Some(AccountAction::Continue),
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

fn edit_text(value: &mut TextEdit, event: KeyEvent, filter: bool) -> bool {
    if let Some(letter) = event
        .text
        .filter(|letter| !letter.is_control() && !event.mods.ctrl())
        && ((!filter && !valid_name_character(letter))
            || value.value().len() - value.selection().len() + letter.len_utf8() > 256)
    {
        return false;
    }

    text_field::key(value, event)
}

fn valid_name_character(letter: char) -> bool {
    !letter.is_whitespace() && !letter.is_control() && letter != '/'
}
