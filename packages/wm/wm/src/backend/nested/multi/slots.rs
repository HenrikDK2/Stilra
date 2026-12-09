//! Shm buffer allocation and damage copies for nested output windows.

use super::*;
use stilra_wlclient::ShmPool;

impl Window {
    pub(super) fn attach(
        &mut self,
        state: &State,
        shm: &wl_shm::WlShm,
        queue: &QueueHandle<State>,
        index: usize,
        head: &HeadEvents,
    ) -> Result<()> {
        let area = self.area;

        if self.slots.is_none() {
            self.slots = Some([
                create_slot(shm, queue, area, self.hdr, (self.token, head.generation, 0))?,
                create_slot(shm, queue, area, self.hdr, (self.token, head.generation, 1))?,
            ]);
        }

        let slots = self.slots.as_mut().unwrap();

        for rect in head.damage.iter() {
            damage_host_buffer(&self.surface, rect);

            for slot in &mut *slots {
                slot.dirty.add(rect);
            }
        }

        let slot = &mut slots[index];
        let pq = self
            .hdr
            .then(|| &state.output_color.as_ref().unwrap().pixels);
        let alpha = state.veil_areas(area).next().map_or(0, |(_, alpha)| alpha);

        for rect in slot.dirty.iter() {
            for y in rect.y..rect.y + rect.h {
                let source = ((area.y + y) * state.w + area.x + rect.x) as usize;
                let target = (y * area.w + rect.x) as usize;
                let end = source + rect.w as usize;

                if let Some(pixels) = pq {
                    let mut row = &pixels[source..end];

                    if alpha != 0 {
                        self.shade_pq.clear();
                        self.shade_pq.extend_from_slice(row);
                        crate::session::idle::shade_pq(
                            &mut self.shade_pq,
                            &state.shown_frame()[source * 4..end * 4],
                            alpha,
                            state.output_color.as_ref().unwrap(),
                        );
                        row = &self.shade_pq;
                    }

                    slot.memory.copy_pixels(target, row);
                } else {
                    let mut row = &state.shown_frame()[source * 4..end * 4];

                    if alpha != 0 {
                        slot.shade_row.clear();
                        slot.shade_row.extend_from_slice(row);
                        crate::session::idle::shade_rgb(&mut slot.shade_row, alpha);
                        row = &slot.shade_row;
                    }

                    slot.memory.copy(target * 4, row)?;
                }
            }
        }

        state
            .capture
            .indicator
            .paint_memory(&mut slot.memory, area, pq.is_some());
        slot.dirty.clear();
        self.surface.attach(Some(&slot.buffer), 0, 0);
        Ok(())
    }
}

fn create_slot(
    shm: &wl_shm::WlShm,
    queue: &QueueHandle<State>,
    area: Rect,
    hdr: bool,
    tag: (u64, u64, usize),
) -> io::Result<Slot> {
    let bytes = area.w * area.h * 4;
    let (memory, pool) = ShmPool::mapped(shm, queue, bytes as usize)?;

    let format = if hdr {
        wl_shm::Format::Xrgb2101010
    } else {
        wl_shm::Format::Xrgb8888
    };
    let buffer = pool.packed_buffer((area.w, area.h), format, tag);
    drop(pool);

    Ok(Slot {
        buffer,
        pq: None,
        memory,
        dirty: Damage::full(area.w, area.h),
        shade_row: Vec::new(),
    })
}
