//! Unprivileged helper used only on the private flow bus.
use std::io::{self, BufRead};

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let mut lines = io::stdin().lock().lines().map_while(Result::ok);
    let Some(cookie) = args.get(1).cloned().or_else(|| lines.next()) else {
        return;
    };

    println!("PAM_TEXT_INFO Authorize this change");
    println!("PAM_PROMPT_ECHO_OFF Password:");
    let correct = lines.next().as_deref() == Some("secret");

    if cookie == "otp" && correct {
        println!("PAM_PROMPT_ECHO_ON Verification code:");

        if lines.next().as_deref() != Some("otp") {
            println!("FAILURE");
            return;
        }
    }

    if cookie == "identity" && args.first().is_none_or(|user| user == "root") {
        println!("FAILURE");
        return;
    }

    if correct {
        println!("SUCCESS");
    } else {
        println!("PAM_ERROR_MSG Incorrect password");
        println!("FAILURE");
    }
}
