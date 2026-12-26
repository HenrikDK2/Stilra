//! Showing dma-bufs in the client's window.
use super::*;

/// The client's window while it shows dma-bufs.
pub(super) struct Window<'a> {
    pub(super) mode: &'a str,
    pub(super) client: &'a mut Client,
    pub(super) queue: &'a mut wayland_client::EventQueue<Client>,
    pub(super) manager: &'a manager::ZwpLinuxDmabufV1,
}

impl Window<'_> {
    fn wait_for_frame(&mut self) -> Result<()> {
        while !self.client.done {
            self.queue.blocking_dispatch(self.client)?;
        }

        Ok(())
    }

    /// Fill the first dma-buf and wait until it is on screen.
    pub(super) fn show_first(
        &mut self,
        params: &params::ZwpLinuxBufferParamsV1,
        mut backing: OutputMemory,
        fd: BorrowedFd<'_>,
        role: Option<&xdg_toplevel::XdgToplevel>,
    ) -> Result<()> {
        let pixels = (0..SIZE / 4)
            .flat_map(|i| [i as u8, (i / 320) as u8, 95, 255])
            .collect::<Vec<_>>();
        backing.copy(0, &pixels)?;
        let acquire = export_sync_file(fd, Access::Read)?;
        import_sync_file(fd, Access::Write, acquire.as_fd())?;

        if self.mode == "dma-fence" {
            import_sync_file(fd, Access::Write, std::io::stdout().as_fd())?;
        }

        if self.mode == "dma-fullscreen" || self.mode == "dma-fullscreen-fence" {
            // An output-sized opaque dma-buf on a fullscreen window can be presented directly.
            role.ok_or("dma-fullscreen needs a toplevel")?
                .set_fullscreen(None);
            self.queue.roundtrip(self.client)?;
        }

        params.add(fd, 0, 0, STRIDE, 0, 0);
        params.create(320, 240, XR24, params::Flags::empty());
        let import = params.data::<Import>().ok_or("missing import request")?;
        while import.get().is_none() {
            self.queue.blocking_dispatch(self.client)?;
        }

        params.destroy();
        self.client.buffer = import.get().ok_or("missing import result")?.clone()?;
        let q = &self.queue.handle();
        let client = &mut *self.client;
        client.surface.attach(Some(&client.buffer), 0, 0);
        client.surface.damage(0, 0, 320, 240);
        client.surface.frame(q, ());
        client.done = false;
        client.surface.commit();
        self.queue.roundtrip(client)?;
        eprintln!("dma commit");
        self.wait_for_frame()?;
        eprintln!("dma frame");

        Ok(())
    }

    /// Leave both live params and a committed buffer for disconnect cleanup.
    pub(super) fn wait_with_live_params(&mut self, fd: BorrowedFd<'_>) -> Result<()> {
        let abandoned = self.manager.create_params(&self.queue.handle(), ());
        abandoned.add(fd, 0, 0, STRIDE, 0, 0);
        self.queue.roundtrip(self.client)?;
        eprintln!("dma live");
        std::io::stdin().read_exact(&mut [0])?;

        Ok(())
    }

    /// Swap in a second dma-buf that differs from the first in one pixel.
    pub(super) fn replace(
        &mut self,
    ) -> Result<(params::ZwpLinuxBufferParamsV1, wl_buffer::WlBuffer, OwnedFd)> {
        let q = &self.queue.handle();
        let params = self.manager.create_params(q, ());
        let (mut backing, mem) = OutputMemory::wayland_pool(SIZE)?;
        let fd = Udmabuf::open()?.create(mem.as_fd(), 0, SIZE as u64)?;
        params.add(fd.as_fd(), 0, 0, STRIDE, 0, 0);
        let replacement = params.create_immed(320, 240, XR24, params::Flags::empty(), q, ());
        backing.copy(1280 * 10 + 40, &[21, 22, 23, 255])?;
        let fenced = self.mode == "dma-fullscreen-fence";
        let surface = &self.client.surface;

        if fenced {
            // The replacement's acquire fence stays pending until the flow signals it.
            import_sync_file(fd.as_fd(), Access::Write, std::io::stdout().as_fd())?;
            surface.frame(q, ());
            self.client.done = false;
        }

        surface.attach(Some(&replacement), 0, 0);
        surface.damage(10, 10, 1, 1);
        surface.commit();
        self.queue.roundtrip(self.client)?;

        if fenced {
            self.wait_for_frame()?;
        }

        eprintln!("dma replaced");

        Ok((params, replacement, fd))
    }

    /// Switch storage types without changing ARGB format or dimensions.
    pub(super) fn switch_storage(
        &mut self,
        globals: &GlobalList,
        fd: BorrowedFd<'_>,
    ) -> Result<()> {
        let q = &self.queue.handle();
        let params = self.manager.create_params(q, ());
        params.add(fd, 0, 0, STRIDE, 0, 0);
        let dma = params.create_immed(320, 240, AR24, params::Flags::empty(), q, ());
        let surface = self.client.surface.clone();
        surface.attach(Some(&dma), 0, 0);
        surface.damage(0, 0, 320, 240);
        surface.commit();
        self.queue.roundtrip(self.client)?;

        let shm: wl_shm::WlShm = globals.bind(q, 1..=1, ())?;
        let (mut pixels, file) = OutputMemory::wayland_pool(SIZE)?;
        pixels.copy(20 * STRIDE as usize, [[1, 2, 3, 255]; 320].as_flattened())?;
        let pool = shm.create_pool(file.as_fd(), SIZE as i32, q, ());
        let format = wl_shm::Format::Argb8888;
        let memory = pool.create_buffer(0, 320, 240, STRIDE as i32, format, q, ());

        // Establish a uniform row, then partially replace it using import scratch.
        for width in [320, 1] {
            surface.attach(Some(&memory), 0, 0);
            surface.damage(0, 20, width, 1);
            surface.commit();
            self.queue.roundtrip(self.client)?;
        }

        eprintln!("shm patch shown");
        std::io::stdin().read_exact(&mut [0])?;

        Ok(())
    }
}
