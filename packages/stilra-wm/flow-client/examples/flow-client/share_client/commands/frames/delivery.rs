use super::*;
use std::time::{Duration, Instant};

impl Driver {
    pub(in crate::share_client::commands) fn wait(
        &mut self,
        name: &str,
        dump: bool,
    ) -> Outcome<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let delivery = loop {
            if let Some(delivery) = self.take_delivery(name) {
                break delivery;
            }

            let Some(stream) = self.state.streams.get(name) else {
                return Ok(format!("error unknown session {name}"));
            };
            if let Some(reason) = stream.stopped {
                return Ok(format!("stopped {name} reason={reason}"));
            }

            if stream.pool.is_none() {
                return Ok(format!("error no pool {name}"));
            }

            if !self.dispatch_before(deadline)? {
                return Ok(format!("error timeout {name}"));
            }
        };

        let slot = delivery.slot;
        if delivery.generation != self.current_pool(name)?.generation {
            return Ok(format!("error stale frame {name} slot={slot}"));
        }

        let frame = match delivery.frame {
            Ok(frame) => frame,
            Err(reason) => return Ok(format!("failed {name} slot={slot} reason={reason}")),
        };

        if dump {
            let rgb = self.read_rgb(name, slot, frame.crop)?;
            std::fs::write(self.directory.join(format!("{name}.rgb")), rgb)?;
        }

        Ok(ready_line(name, slot, &frame))
    }

    pub(super) fn dispatch_before(&mut self, deadline: Instant) -> Outcome<bool> {
        if Instant::now() >= deadline {
            return Ok(false);
        }

        if self.queue.dispatch_pending(&mut self.state)? > 0 {
            return Ok(true);
        }

        self.queue.flush()?;
        if let Some(reader) = self.queue.prepare_read() {
            if !stilra_sys::event::wait_readable(
                reader.connection_fd(),
                deadline.saturating_duration_since(Instant::now()),
            )? {
                return Ok(false);
            }

            reader.read()?;
            self.queue.dispatch_pending(&mut self.state)?;
        }

        Ok(true)
    }

    /// Remove the oldest delivery for `name` and its `poll` token.
    fn take_delivery(&mut self, name: &str) -> Option<Delivery> {
        let state = &mut self.state;

        let index = state
            .deliveries
            .iter()
            .position(|delivery| delivery.session == name)?;

        let delivery = state.deliveries.remove(index)?;

        let kind = if delivery.frame.is_ok() {
            "ready"
        } else {
            "failed"
        };
        let token = format!("{kind}:{name}:{}", delivery.slot);

        if let Some(listed) = state.events.iter().position(|event| *event == token) {
            state.events.remove(listed);
        }

        Some(delivery)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::share_client::{
        Portal, Size, Stream,
        protocol::{
            wm_share_pool_v1::{self as pool, WmSharePoolV1},
            wm_share_session_v1::WmShareSessionV1,
            wm_share_v1::WmShareV1,
        },
    };
    use std::os::unix::net::UnixStream;
    use wayland_client::{Connection, Dispatch, Proxy};

    fn fixture() -> (Driver, Connection, UnixStream) {
        let (client, peer) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(client).unwrap();
        let backend = conn.backend().downgrade();
        let mut state = Portal::default();
        let mut stream = Stream::new(WmShareSessionV1::inert(backend.clone()));
        stream.pool = Some(Pool {
            object: WmSharePoolV1::inert(backend.clone()),
            generation: 2,
            slots: BTreeMap::new(),
            dmabufs: BTreeMap::new(),
            allocation: Allocation::Ready(
                Size {
                    width: 3,
                    height: 2,
                },
                XR24,
            ),
            damage: Vec::new(),
        });
        state.streams.insert("left".into(), stream);
        let driver = Driver::new(
            conn.new_event_queue(),
            state,
            WmShareV1::inert(backend),
            Default::default(),
        );
        (driver, conn, peer)
    }

    #[test]
    fn stopped_and_unknown_streams_never_block() {
        let (mut driver, _conn, _peer) = fixture();
        assert_eq!(
            driver.wait("missing", false).unwrap(),
            "error unknown session missing"
        );
        assert!(!driver.dispatch_before(Instant::now()).unwrap());
        assert!(
            !driver
                .dispatch_before(Instant::now() + Duration::from_millis(2))
                .unwrap()
        );
        driver.state.streams.get_mut("left").unwrap().stopped = Some(7);
        assert_eq!(driver.wait("left", false).unwrap(), "stopped left reason=7");
    }

    #[test]
    fn replacement_never_consumes_old_pixels_or_damage() {
        let (mut driver, conn, _peer) = fixture();
        let object = WmSharePoolV1::inert(conn.backend().downgrade());
        let handle = driver.queue.handle();
        let event = |driver: &mut Driver, generation, event| {
            let tag = PoolTag {
                session: "left".into(),
                generation,
            };
            Portal::event(&mut driver.state, &object, event, &tag, &conn, &handle);
        };
        let damage = || pool::Event::Damage {
            x: 1,
            y: 0,
            width: 1,
            height: 1,
        };
        let ready = || pool::Event::Ready {
            slot: 0,
            crop_x: 0,
            crop_y: 0,
            crop_width: 3,
            crop_height: 2,
            pts_hi: 0,
            pts_lo: 0,
            seq: 4,
        };
        event(&mut driver, 1, damage());
        event(&mut driver, 1, ready());
        assert!(driver.state.deliveries.is_empty());
        event(&mut driver, 2, ready());
        assert_eq!(
            driver.wait("left", false).unwrap(),
            "ready left slot=0 crop=0,0,3,2 seq=4 rects="
        );

        event(&mut driver, 2, damage());
        event(&mut driver, 2, ready());
        driver
            .state
            .streams
            .get_mut("left")
            .unwrap()
            .pool
            .as_mut()
            .unwrap()
            .generation = 3;
        assert_eq!(
            driver.wait("left", true).unwrap(),
            "error stale frame left slot=0"
        );
        assert!(driver.state.events.is_empty());
    }

    #[test]
    fn stale_failures_are_filtered_before_queueing_and_checked_again_at_wait() {
        let (mut driver, conn, _peer) = fixture();
        let object = WmSharePoolV1::inert(conn.backend().downgrade());
        let handle = driver.queue.handle();
        let fail = |driver: &mut Driver, generation| {
            let tag = PoolTag {
                session: "left".into(),
                generation,
            };
            let event = pool::Event::CaptureFailed {
                slot: 1,
                reason: wayland_client::WEnum::Unknown(7),
            };
            Portal::event(&mut driver.state, &object, event, &tag, &conn, &handle);
        };

        fail(&mut driver, 1);
        assert!(driver.state.events.is_empty());
        assert!(driver.state.deliveries.is_empty());
        fail(&mut driver, 2);
        assert_eq!(
            driver.wait("left", false).unwrap(),
            "failed left slot=1 reason=7"
        );

        fail(&mut driver, 2);
        let stream = driver.state.streams.get_mut("left").unwrap();
        stream.pool.as_mut().unwrap().generation = 3;
        assert_eq!(
            driver.wait("left", false).unwrap(),
            "error stale frame left slot=1"
        );
        assert!(driver.state.events.is_empty());
        assert!(driver.state.deliveries.is_empty());
    }
}
