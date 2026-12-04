// Audit helper only. Feed file paths on stdin and count identifier tokens.
use std::{fs,io::{self,BufRead}};
fn main() {
    for name in io::stdin().lock().lines().map(Result::unwrap) {
        let bytes=fs::read(&name).unwrap();
        let text=String::from_utf8_lossy(&bytes);
        let mut start=0;
        let mut count=0;
        for token in rustc_lexer::tokenize(&text) {
            let end=start+token.len;
            if token.kind==rustc_lexer::TokenKind::Ident && &text[start..end]=="unsafe" { count+=1; }
            start=end;
        }
        if count>0 { println!("{count}\t{name}"); }
    }
}
