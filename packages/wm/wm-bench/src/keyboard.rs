//! Virtual keyboard injection: `key COMBO...` taps keys, `stream` reads combos from stdin.
use super::*;

/// Keymap format 1 is `xkb_v1` in `wl_keyboard`.
const KEYMAP_FORMAT_XKB_V1: u32 = 1;

const MASK_SHIFT: u32 = 1;
const MASK_CAPS: u32 = 1 << 1;
const MASK_CTRL: u32 = 4;
const MASK_ALT: u32 = 8;
const MASK_SUPER: u32 = 64;

const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_BACKSLASH: u32 = 43;
const KEY_SPACE: u32 = 57;
/// `F1` is this code plus one; `F1` through `F10` are consecutive.
const KEY_F0: u32 = 58;
const KEY_F11: u32 = 87;
const KEY_F12: u32 = 88;
/// `Print` (evdev `KEY_SYSRQ`).
const KEY_PRINT: u32 = 99;
const MASK_NUM: u32 = 1 << 4;
const KEY_NUMLOCK: u32 = 69;
const KEY_RIGHT_CTRL: u32 = 97;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_PAGE_UP: u32 = 104;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_END: u32 = 107;
const KEY_DOWN: u32 = 108;
const KEY_PAGE_DOWN: u32 = 109;

/// US keyboard letter rows with the key code of their first key.
const CHARACTER_ROWS: [(&str, u32); 4] = [
    ("1234567890-=", 2),
    ("qwertyuiop[]", 16),
    ("asdfghjkl;'\x60", 30),
    ("zxcvbnm,./", 44),
];

/// Which half of a key press a command sends.
#[derive(PartialEq, Eq)]
enum Edge {
    Tap,
    Down,
    Up,
}

impl Edge {
    fn parse(text: &str) -> Result<Self> {
        match text {
            "tap" => Ok(Self::Tap),
            "down" => Ok(Self::Down),
            "up" => Ok(Self::Up),
            _ => Err("expected down: or up:".into()),
        }
    }
}

fn modifier_mask(name: &str) -> Result<u32> {
    match name.to_ascii_lowercase().as_str() {
        "super" => Ok(MASK_SUPER),
        "alt" => Ok(MASK_ALT),
        "ctrl" => Ok(MASK_CTRL),
        "shift" => Ok(MASK_SHIFT),
        "num" => Ok(MASK_NUM),
        "caps" => Ok(MASK_CAPS),
        _ => Err(format!("unknown modifier {name}").into()),
    }
}

/// Key code of a single printable character, if the US layout has it.
fn character_key(lowercase_key: &str) -> Option<u32> {
    if lowercase_key.len() != 1 {
        return None;
    }

    CHARACTER_ROWS.iter().find_map(|(row, first_code)| {
        let column = row.find(lowercase_key)?;
        Some(first_code + column as u32)
    })
}

fn named_key(key: &str) -> Result<u32> {
    let code = match key.to_ascii_lowercase().as_str() {
        "return" | "enter" => KEY_ENTER,
        "space" => KEY_SPACE,
        "up" => KEY_UP,
        "down" => KEY_DOWN,
        "left" => KEY_LEFT,
        "right" => KEY_RIGHT,
        "home" => KEY_HOME,
        "end" => KEY_END,
        "page-up" => KEY_PAGE_UP,
        "page-down" => KEY_PAGE_DOWN,
        "f11" => KEY_F11,
        "f12" => KEY_F12,
        "print" => KEY_PRINT,
        "numlock" => KEY_NUMLOCK,
        "right-ctrl" => KEY_RIGHT_CTRL,
        function if function.starts_with('f') => match function[1..].parse::<u32>()? {
            number @ 1..=10 => KEY_F0 + number,
            _ => return Err("unknown function key".into()),
        },
        "tab" => KEY_TAB,
        "esc" | "escape" => KEY_ESC,
        "backspace" => KEY_BACKSPACE,
        "\\" => KEY_BACKSLASH,
        // Raw evdev code, for keys without a name here (media keys).
        raw if raw.starts_with("code") => raw[4..].parse::<u32>()?,
        _ => return Err(format!("unknown key {key}").into()),
    };

    Ok(code)
}

/// Parse `Mod+Mod+Key` into an evdev key code and a modifier mask.
fn combo(text: &str) -> Result<(u32, u32)> {
    let mut parts = text.rsplit('+');
    let key = parts.next().unwrap();
    let mut mask = 0;

    for modifier in parts {
        mask |= modifier_mask(modifier)?;
    }

    let lowercase_key = key.to_ascii_lowercase();

    if let Some(code) = character_key(&lowercase_key) {
        return Ok((code, mask));
    }

    Ok((named_key(key)?, mask))
}

/// Send one `[tap:|down:|up:]combo` command and print its send timestamp.
fn send_command(
    virtual_keyboard: &ZwpVirtualKeyboardV1,
    conn: &Connection,
    command: &str,
) -> Result<()> {
    let (edge, combo_text) = command.split_once(':').unwrap_or(("tap", command));
    let edge = Edge::parse(edge)?;
    let (key, mask) = combo(combo_text)?;

    let locked = MASK_NUM | MASK_CAPS;
    virtual_keyboard.modifiers(mask & !locked, 0, mask & locked, 0);
    let sent_at_nanos = monotonic_ns();
    let protocol_time_ms = (sent_at_nanos / 1_000_000) as u32;

    if edge != Edge::Up {
        virtual_keyboard.key(protocol_time_ms, key, 1)
    }

    if edge != Edge::Down {
        virtual_keyboard.key(protocol_time_ms, key, 0)
    }

    virtual_keyboard.modifiers(0, 0, 0, 0);
    conn.flush()?;

    println!("{sent_at_nanos}");
    io::stdout().flush()?;
    Ok(())
}

/// Upload the keymap through an unlinked file in the runtime directory.
fn upload_keymap(virtual_keyboard: &ZwpVirtualKeyboardV1) -> Result<()> {
    let runtime = PathBuf::from(env::var("XDG_RUNTIME_DIR")?);
    let path = runtime.join(format!(".wm-keymap-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .read(true)
        .mode(0o600)
        .open(&path)?;
    fs::remove_file(path)?;
    // `wl_keyboard` requires the keymap text NUL-terminated.
    let keymap = format!("{}\0", stilra_keymap::US_XKB);
    file.write_all(keymap.as_bytes())?;
    virtual_keyboard.keymap(KEYMAP_FORMAT_XKB_V1, file.as_fd(), keymap.len() as u32);

    Ok(())
}

/// With `stream`, print `ready` and send one command per stdin line.
/// Otherwise send each of `args`.
pub(super) fn run(args: &[String], stream: bool) -> Result<()> {
    let conn = private_connection()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let queue_handle = queue.handle();
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&queue_handle, 1..=1, ())?;
    let manager = globals.bind::<ZwpVirtualKeyboardManagerV1, _, _>(&queue_handle, 1..=1, ())?;
    let virtual_keyboard = manager.create_virtual_keyboard(&seat, &queue_handle, ());
    upload_keymap(&virtual_keyboard)?;
    queue.roundtrip(&mut State)?;

    if stream {
        println!("ready");

        for line in io::stdin().lock().lines() {
            send_command(&virtual_keyboard, &conn, &line?)?;
        }

        return Ok(());
    }

    if args.is_empty() {
        return Err("key needs a combo".into());
    }

    for arg in args {
        send_command(&virtual_keyboard, &conn, arg)?;
    }

    queue.roundtrip(&mut State)?;

    Ok(())
}
