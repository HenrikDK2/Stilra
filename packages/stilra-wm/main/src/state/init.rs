//! `State::new`: every field's initial value in one place.

use super::*;

impl State {
    pub fn new(
        w: i32,
        h: i32,
        programs: Programs,
        trace: Trace,
        binding_mod: u32,
        layouts: Vec<Layout>,
    ) -> io::Result<Self> {
        let (keymap, keymap_size) = crate::input::sealed_us_keymap()?;
        Ok(Self {
            trace,
            diagnostics: Default::default(),
            surfaces: Vec::new(),
            model: Desktop::new(layouts, w, h),
            next_id: 1,
            focused: None,
            demand_focus: None,
            drag: None,
            scratch: Default::default(),
            cleanup: Default::default(),
            style: Default::default(),
            w,
            h,
            scale: crate::scale::Scale::ONE,
            outputs: vec![Output::new(1, w, h)],
            displays: Default::default(),
            hdr: Default::default(),
            clock: Default::default(),
            render: renderer()?,
            direct: Default::default(),
            views: Default::default(),
            frame: PixelStorage::default(),
            dirty: Damage::full(w, h),
            callbacks: Default::default(),
            overlays: crate::config::overlays::Overlays::new()?,
            shm: Default::default(),
            sync: buffer_sync::BufferSync::new()?,
            serial: 1,
            seat: crate::input::seat::new(keymap, keymap_size, binding_mod),
            pointer: Default::default(),
            ime: Default::default(),
            selection: Default::default(),
            shell: Default::default(),
            panel: Default::default(),
            x: Default::default(),
            capture: Default::default(),
            consent: crate::capture::consent::Consent::load(),
            session: crate::session::SessionState::new(programs)?,
        })
    }
}

fn renderer() -> io::Result<super::Renderer> {
    Ok(super::Renderer {
        gpu: None,
        gpu_recovery: None,
        copier: Default::default(),
        sdr_output: None,
        sdr_source: None,
        sdr_hardware: Default::default(),
        output_color: None,
        color_control: Default::default(),
        anim: Default::default(),
        effects_enabled: false,
        night: crate::render::night_light::Night::new()?,
    })
}
