//! `opt_switches` export of the `test-switches` build: each switch entered in this process with
//! its state, gate hits and `opt_active!` counts. Existing fields keep their names; readers of
//! older dumps ignore `active` and `active_startup`.

use super::json_string;
use std::io::{self, Write};

/// Write `"opt_switches":[...]` (no leading comma). Empty without `test-switches`.
pub fn write_array(out: &mut impl Write) -> io::Result<()> {
    out.write_all(br#""opt_switches":["#)?;
    stilra_sys::test_only!({
        for (index, site) in stilra_sys::opt::report().iter().enumerate() {
            let sep = if index == 0 { "" } else { "," };
            write!(out, r#"{sep}{{"name":"#)?;
            json_string(out, site.name)?;
            write!(out, r#","file":"#)?;
            json_string(out, site.file)?;
            write!(
                out,
                r#","line":{},"on":{},"hits":{},"startup":{},"active":{},"active_startup":{}}}"#,
                site.line, site.on, site.hits, site.startup, site.active, site.active_startup
            )?;
        }
    });
    out.write_all(b"]")
}

/// `{"process":"<component>","opt_switches":[...]}` for a component's own `.opt.json` dump.
pub fn write_component(out: &mut impl Write, component: &str) -> io::Result<()> {
    out.write_all(br#"{"process":"#)?;
    json_string(out, component)?;
    out.write_all(b",")?;
    write_array(out)?;
    out.write_all(b"}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_dump_is_one_json_object() {
        let mut out = Vec::new();
        write_component(&mut out, "panel").unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with(r#"{"process":"panel","opt_switches":["#));
        assert!(text.trim_end().ends_with("]}"));
    }

    #[test]
    fn rows_carry_active_fields() {
        stilra_sys::test_only!({
            let _ = stilra_sys::opt!("motion-with-callbacks");
            stilra_sys::opt_active!("motion-with-callbacks");
            let mut out = Vec::new();
            write_array(&mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert!(text.contains(r#""name":"motion-with-callbacks""#));
            assert!(text.contains(r#""active":"#) && text.contains(r#""active_startup":"#));
        });
    }
}
