use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Request {
    Exit,
    Select(usize),
    Copy,
    Damage,
    Region(i32, i32, i32, i32),
}

impl Request {
    pub(super) fn parse(text: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let words: Vec<_> = text.split_whitespace().collect();
        Ok(match words.as_slice() {
            ["x"] => Self::Exit,
            ["s", slot] => Self::Select(slot.parse()?),
            ["c"] => Self::Copy,
            ["f"] => Self::Damage,
            ["r", x, y, w, h] => {
                let (x, y): (i32, i32) = (x.parse()?, y.parse()?);
                let (w, h) = (w.parse()?, h.parse()?);
                if w <= 0 || h <= 0 || x.checked_add(w).is_none() || y.checked_add(h).is_none() {
                    return Err("invalid capture region".into());
                }
                Self::Region(x, y, w, h)
            }
            _ => return Err(format!("invalid capture request {text:?}").into()),
        })
    }
}

impl Screencopy {
    pub(super) fn dimensions(
        &self,
        mode: &str,
        probe: bool,
    ) -> Result<(u32, u32), Box<dyn std::error::Error>> {
        let (width, height) = match mode {
            "screencopy-small" if !probe => (16, 16),
            "screencopy-dmabuf" => {
                let (_, w, h) = self.dmabuf.ok_or("missing XR24 dma-buf")?;
                (w, h)
            }
            _ => {
                let offer = if mode == "screencopy-hdr" && (!probe || self.hdr.is_some()) {
                    self.hdr
                } else {
                    self.shm
                };

                let Layout {
                    width: w,
                    height: h,
                    stride,
                } = offer.ok_or("requested shm format missing")?;
                if w.checked_mul(4) != Some(stride) {
                    return Err("expected tightly packed capture stride".into());
                }
                (w, h)
            }
        };

        harness::image_bytes(width as i32, height as i32)?;
        Ok((width, height))
    }
}

#[test]
fn commands_are_exact_and_whitespace_independent() {
    assert_eq!(Request::parse("  c  ").unwrap(), Request::Copy);
    assert_eq!(
        Request::parse(" r  -1 0 2 3").unwrap(),
        Request::Region(-1, 0, 2, 3)
    );
    for text in [
        "s",
        "c 1",
        "r 1",
        "r x 1 1 1",
        "r 0 0 0 1",
        "r 2147483647 0 1 1",
    ] {
        assert!(Request::parse(text).is_err());
    }
}

#[test]
fn selected_shm_format_has_its_own_geometry_and_stride() {
    let mut state = Screencopy {
        hdr: Some(Layout {
            width: 30,
            height: 20,
            stride: 120,
        }),
        ..Default::default()
    };
    assert_eq!(state.dimensions("screencopy-hdr", true).unwrap(), (30, 20));
    state.shm = Some(Layout {
        width: 10,
        height: 20,
        stride: 44,
    });
    assert!(state.dimensions("screencopy-shm", false).is_err());
    assert_eq!(state.dimensions("screencopy-hdr", false).unwrap(), (30, 20));
    state.hdr = None;
    state.shm = Some(Layout {
        width: 10,
        height: 20,
        stride: 40,
    });
    assert!(state.dimensions("screencopy-hdr", true).is_ok());
    assert!(state.dimensions("screencopy-hdr", false).is_err());
}

impl Held {
    pub(super) fn select(
        slots: &mut std::collections::BTreeMap<usize, Self>,
        number: usize,
        size: (u32, u32),
        allocate: impl FnOnce() -> Result<Self, Box<dyn std::error::Error>>,
    ) -> Result<&Self, Box<dyn std::error::Error>> {
        if slots.get(&number).is_none_or(|buffer| buffer.size != size) {
            slots.insert(number, allocate()?);
        }

        Ok(&slots[&number])
    }
}

#[test]
fn resizing_releases_only_the_previous_size_after_successful_allocation() {
    use wayland_client::Proxy;
    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue::<Screencopy>();
    let handle = &queue.handle();
    let shm = harness::test_shm(&conn, handle);

    let mut slots = std::collections::BTreeMap::new();
    let mut previous = None::<wl_buffer::WlBuffer>;

    for width in 1..=64 {
        let size = (width, 1);
        let selected = Held::select(&mut slots, 1, size, || {
            let file = harness::shm_file(width as usize * 4)?;
            let format = wl_shm::Format::Xrgb8888;
            let buffer = harness::packed_buffer(&shm, handle, &file, width, 1, format)?;
            Ok(Held { file, buffer, size })
        })
        .unwrap();

        if let Some(old) = previous.replace(selected.buffer.clone()) {
            assert!(!old.is_alive());
        }

        assert_eq!(slots.len(), 1);
        assert!(Held::select(&mut slots, 1, (width + 1, 2), || Err("failed".into())).is_err());
        let retained =
            Held::select(&mut slots, 1, size, || panic!("duplicate allocation")).unwrap();
        assert!(retained.buffer.is_alive());
        assert_eq!(Some(&retained.buffer), previous.as_ref());
    }
}
