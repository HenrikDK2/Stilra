//! Recording of one blur pass.

use super::*;

/// Pass 1 push constants: `size` cells from `first`, written into an
/// image whose texel (0, 0) is cell `origin`.
#[inline]
pub fn vertical(
    origin: [i32; 2],
    first: [i32; 2],
    size: [i32; 2],
    base: shaders::Blur,
) -> shaders::Blur {
    shaders::Blur {
        dst_origin: origin,
        src_origin: [first[0], first[1] - base.reach],
        src_size: [size[0], size[1] + 2 * base.reach],
        ..base
    }
}

#[inline]
pub fn image_ref(canvas: &Canvas, index: usize) -> &EffectImage {
    canvas.effects.get(index)
}

pub fn origin_area(size: [i32; 2]) -> Rect2D {
    Rect2D {
        offset: Offset2D::default(),
        extent: Extent2D {
            width: size[0] as u32,
            height: size[1] as u32,
        },
    }
}

/// Records one float pass over `area` of `image`, sampling `source`. The
/// viewport spans the whole image, so fragment coordinates are texels.
/// # Safety
/// `source` is a live set sampling another image of `canvas`, already written and barriered.
pub unsafe fn record(
    canvas: &Canvas,
    image: &EffectImage,
    area: Rect2D,
    source: Handle,
    push: &shaders::Blur,
    stage: Stage,
) {
    let graphics = &canvas.graphics;
    let functions = &graphics.functions();
    let command = canvas.slot.command();

    // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
    unsafe {
        image.barrier(command, stage);
    };

    // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
    unsafe {
        begin(
            canvas,
            graphics.float_pass(),
            image.storage.framebuffer(),
            area,
        )
    };

    let viewport = Viewport {
        width: image.width as f32,
        height: image.height as f32,
        max_depth: 1.0,
        ..Default::default()
    };

    // SAFETY: the float pass is active on this image's framebuffer and the
    // scissor equals its render area; the source set samples another image
    // already written and barriered; the push matches the BLUR layout range.
    unsafe {
        (functions.viewport)(command, 0, 1, &viewport);
        (functions.scissor)(command, 0, 1, &area);
        (functions.bind_pipeline)(
            command,
            VK_PIPELINE_BIND_POINT_GRAPHICS,
            graphics.float_blur(),
        );
        graphics.bind_sets(command, graphics.layout(), &[source]);
        graphics.push_fragment(command, graphics.layout(), push);
        (functions.draw)(command, QUAD_VERTEX_COUNT, 1, 0, 0);
        (functions.end_pass)(command);
    }

    // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
    unsafe {
        image.barrier(command, Stage::Written);
    };
}
