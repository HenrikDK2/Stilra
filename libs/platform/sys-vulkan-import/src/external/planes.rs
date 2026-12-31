//! Plane validation and layout of imported dma-bufs, and memory binding of
//! disjoint Y'CbCr images whose planes live in separate dma-bufs.
use super::constants::MAX_MODIFIER_PLANES;
use super::per_plane::PerPlane;
use super::*;
use std::fs::{File, Metadata};
use std::os::unix::fs::MetadataExt;

/// `VK_IMAGE_CREATE_DISJOINT_BIT`.
pub(super) const VK_IMAGE_CREATE_DISJOINT_BIT: u32 = 0x200;

/// `VK_FORMAT_FEATURE_DISJOINT_BIT`.
pub(super) const VK_FORMAT_FEATURE_DISJOINT_BIT: u32 = 0x0040_0000;

/// `VK_IMAGE_ASPECT_PLANE_0_BIT`; plane `n` is this bit shifted left by `n`.
const VK_IMAGE_ASPECT_PLANE_0_BIT: u32 = 0x10;

/// The dma-buf behind each plane, with its metadata.
pub(super) struct PlaneFiles {
    pub files: PerPlane<File>,
    pub metas: PerPlane<Metadata>,
    /// The planes do not all share one dma-buf.
    pub disjoint: bool,
}

impl PlaneFiles {
    /// Each distinct backing store carries independent implicit fences.
    pub(super) fn storage_fds(&self) -> Result<Storage> {
        let mut fds = PerPlane::default();
        for (index, (file, meta)) in self.files.iter().zip(self.metas.iter()).enumerate() {
            if !self
                .metas
                .iter()
                .take(index)
                .any(|other| (other.dev(), other.ino()) == (meta.dev(), meta.ino()))
            {
                fds.push(file.as_fd().try_clone_to_owned()?)?;
            }
        }
        Ok(Storage(fds))
    }

    pub(super) fn new(planes: &[Plane<'_>]) -> Result<Self> {
        let mut files = PerPlane::default();
        let mut metas = PerPlane::default();

        for plane in planes {
            let file = File::from(plane.fd.try_clone_to_owned()?);
            metas.push(file.metadata()?)?;
            files.push(file)?;
        }

        let first = metas
            .iter()
            .next()
            .map(|meta| (meta.dev(), meta.ino()))
            .ok_or_else(|| Error::other("no dma-buf planes"))?;
        let disjoint = metas.iter().any(|meta| (meta.dev(), meta.ino()) != first);

        Ok(Self {
            files,
            metas,
            disjoint,
        })
    }

    /// Image create flags these planes need.
    pub(super) fn create_flags(&self) -> u32 {
        if self.disjoint {
            VK_IMAGE_CREATE_DISJOINT_BIT
        } else {
            0
        }
    }

    /// Describe each plane's layout within its own memory. Separate dma-bufs are
    /// accepted only for one buffer per Y'CbCr format plane.
    pub(super) fn layouts(
        &self,
        size: &ImageSize,
        format: Format,
        planes: &[Plane<'_>],
    ) -> Result<[SubresourceLayout; MAX_MODIFIER_PLANES]> {
        let shapes = format.planes();

        if self.disjoint && (!format.is_ycbcr() || planes.len() != shapes.len()) {
            return Err(Error::other("planes span several dma-bufs"));
        }

        // Subsampled planes are defined for even dimensions only; flooring them
        // would shrink the bounds checks below the real allocation.
        if (format == Format::YUYV && !size.width.is_multiple_of(2))
            || shapes
                .iter()
                .any(|shape| shape.x_div > 1 || shape.y_div > 1)
                && (!size.width.is_multiple_of(2) || !size.height.is_multiple_of(2))
        {
            return Err(Error::other("odd size for subsampled format"));
        }

        // Residual: for tiled modifiers the plane's byte extent depends on the
        // driver's tiling, so only the first row is checked here and the driver's
        // `req.size <= file_len` backs the rest. Linear planes get the full
        // `offset + rows * stride` check in `check_linear_bounds`.
        if planes.len() > MAX_MODIFIER_PLANES {
            return Err(Error::other("unsupported copy modifier or plane count"));
        }

        let mut layouts = [SubresourceLayout::default(); MAX_MODIFIER_PLANES];

        for (index, (plane, meta)) in planes.iter().zip(self.metas.iter()).enumerate() {
            // Auxiliary planes beyond the format's own have no known row size.
            let row = shapes
                .get(index)
                .map_or(1, |shape| shape.row_bytes(size.width));
            let first_row_end = plane.offset.checked_add(u64::from(plane.stride));

            if plane.stride == 0
                || u64::from(plane.stride) < row
                || first_row_end.is_none_or(|end| end > meta.len())
            {
                return Err(Error::other("invalid modifier plane"));
            }

            layouts[index] = SubresourceLayout {
                offset: plane.offset,
                row_pitch: plane.stride.into(),
                ..Default::default()
            };
        }

        Ok(layouts)
    }

    /// Check that each linear plane holds its rows within its dma-buf.
    pub(super) fn check_linear_bounds(
        &self,
        size: &ImageSize,
        format: Format,
        planes: &[Plane<'_>],
    ) -> Result<()> {
        let shapes = format.planes();

        if planes.len() != shapes.len() {
            return Err(Error::other("linear plane count mismatch"));
        }

        for ((plane, shape), meta) in planes.iter().zip(shapes).zip(self.metas.iter()) {
            let row = shape.row_bytes(size.width);
            let rows = shape.rows(size.height);
            let last_row_end = || {
                plane
                    .offset
                    .checked_add(u64::from(rows.saturating_sub(1)) * u64::from(plane.stride))
                    .and_then(|n| n.checked_add(row))
            };

            // The last row is computed only once the stride is known to fit a row.
            if u64::from(plane.stride) < row || last_row_end().is_none_or(|end| end > meta.len()) {
                return Err(Error::other("linear plane exceeds allocation"));
            }
        }

        Ok(())
    }
}

/// Most planes of a [`Format`].
const MAX_PLANES: usize = 3;

/// One copy region per plane, held inline: every dma-buf copy builds them.
pub(super) struct Regions {
    items: [BufferImageCopy; MAX_PLANES],
    len: usize,
}

impl std::ops::Deref for Regions {
    type Target = [BufferImageCopy];

    fn deref(&self) -> &[BufferImageCopy] {
        &self.items[..self.len]
    }
}

/// Buffer regions of a tightly packed host copy of every plane, in order.
pub(super) fn copy_regions(format: Format, size: &ImageSize) -> Regions {
    let shapes = format.planes();
    let mut offset = 0;
    let mut regions = Regions {
        items: [BufferImageCopy::default(); MAX_PLANES],
        len: shapes.len(),
    };

    for (index, shape) in shapes.iter().enumerate() {
        let aspect = if shapes.len() == 1 {
            VK_IMAGE_ASPECT_COLOR_BIT
        } else {
            VK_IMAGE_ASPECT_PLANE_0_BIT << index
        };

        regions.items[index] = BufferImageCopy {
            buffer_offset: offset,
            image_subresource: ImageSubresourceLayers {
                aspect_mask: aspect,
                layer_count: 1,
                ..Default::default()
            },
            image_extent: Extent3D {
                width: size.width / shape.x_div,
                height: shape.rows(size.height),
                depth: 1,
            },
            ..Default::default()
        };

        offset += shape.row_bytes(size.width) * u64::from(shape.rows(size.height));
    }

    regions
}

impl Work {
    /// Import each plane's dma-buf as its own memory and bind it to that plane
    /// of the disjoint `image`. Ownership of each file moves to Vulkan once its
    /// import succeeds.
    pub(super) fn bind_disjoint_memory(&mut self, planes: PlaneFiles) -> Result<()> {
        let mut binds = [BindImagePlaneMemoryInfo::default(); 3];
        let mut infos = [BindImageMemoryInfo::default(); 3];
        let count = planes.files.len();

        if count > self.plane_mem.len() {
            return Err(Error::other("too many disjoint planes"));
        }

        for (index, (file, meta)) in planes
            .files
            .into_iter()
            .zip(planes.metas.iter())
            .enumerate()
        {
            let aspect = VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT << index;
            let memory = self.import_plane(file, meta.len(), aspect)?;
            self.plane_mem[index] = memory;
            binds[index].plane_aspect = aspect;
        }

        for index in 0..count {
            infos[index] = BindImageMemoryInfo {
                p_next: from_ref(&binds[index]).cast(),
                image: self.image,
                memory: self.plane_mem[index],
                ..Default::default()
            };
        }

        // SAFETY: each plane has compatible memory at offset zero, owned by this
        // work until image destruction; the bind chains live on this frame.
        unsafe {
            check(
                (self.functions.bind_images)(self.dev.device(), count as u32, infos.as_ptr()),
                "vkBindImageMemory2",
            )
        }
    }

    /// Allocate memory importing `file` for the memory plane `aspect`.
    fn import_plane(&mut self, file: File, file_len: u64, aspect: u32) -> Result<Handle> {
        let mut props = MemoryFdPropertiesKHR::default();
        let plane = ImagePlaneMemoryRequirementsInfo {
            plane_aspect: aspect,
            ..Default::default()
        };

        let info = ImageMemoryRequirementsInfo2 {
            p_next: from_ref(&plane).cast(),
            image: self.image,
            ..Default::default()
        };

        let mut req = MemoryRequirements2::default();

        // SAFETY: query this disjoint image's plane and a live dma-buf fd; the
        // input and output chains live on this frame.
        unsafe {
            check(
                (self.functions.fd_props)(
                    self.dev.device(),
                    VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
                    file.as_raw_fd(),
                    &mut props,
                ),
                "vkGetMemoryFdPropertiesKHR",
            )?;
            (self.functions.plane_req)(self.dev.device(), &info, &mut req);
        }

        let mut req = req.memory_requirements;

        if req.size > file_len {
            return Err(Error::other("image plane exceeds dma-buf size"));
        }

        req.memory_type_bits &= props.memory_type_bits;

        let import = ImportMemoryFdInfoKHR {
            handle_type: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            fd: file.as_raw_fd(),
            ..Default::default()
        };

        // Disjoint images take no dedicated allocation.
        let memory = self.allocate(req, 0, from_ref(&import).cast())?;
        let _driver_owned = file.into_raw_fd();

        Ok(memory)
    }
}
