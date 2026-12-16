use super::*;

const PASSWD: &str = "root:x:0:0:root:/root:/bin/sh\n\
ada:x:1000:100:Ada Lovelace,,,:/home/ada:/bin/sh\n\
ada2:x:1001:100:Ada Lovelace:/home/ada2:/bin/sh\n\
bob:x:1002:100::/home/bob:/bin/sh\n\
bad line\n";

fn offered(uids: &[u32]) -> Vec<Account> {
    accounts(
        PASSWD,
        &uids.iter().copied().collect(),
        &BTreeSet::new(),
        &BTreeSet::new(),
    )
}

#[test]
fn current_user_is_preselected_even_when_it_is_not_first() {
    let users = offered(&[0, 1000, 1002]);
    assert_eq!(users[default_index(&users, 1002)].login, "bob");
    assert_eq!(users[default_index(&users, 1000)].login, "ada");
}

#[test]
fn root_then_first_account_are_the_fallbacks() {
    let users = offered(&[1000, 0, 1002]);
    assert_eq!(users[default_index(&users, 4242)].login, "root");
    let users = offered(&[1002, 1000]);
    assert_eq!(users[default_index(&users, 4242)].login, "ada");
    assert_eq!(default_index(&[], 1), 0);
}

#[test]
fn shared_display_names_show_the_login() {
    let users = offered(&[0, 1000, 1001, 1002]);
    let shown: Vec<_> = users.iter().map(|u| u.display.as_str()).collect();
    assert_eq!(
        shown,
        ["root", "Ada Lovelace (ada)", "Ada Lovelace (ada2)", "bob"]
    );
}
