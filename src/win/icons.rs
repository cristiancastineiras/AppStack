#![allow(unsafe_op_in_unsafe_fn)]

use super::shell::{failure, wide};
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    mem::size_of,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, Imaging::*},
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::PCWSTR,
};

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Spec {
    pub paths: Vec<String>,
    pub composite: bool,
    pub mosaic: bool,
    pub stack: bool,
    pub grayscale: bool,
    /// A file in a folder stack: its thumbnail, as Explorer shows it, kept out of the disk cache.
    pub thumbnail: bool,
    pub size: u32,
}

impl Spec {
    pub fn key(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        hash.finish()
    }
}

pub struct Icon(pub usize);

impl Icon {
    pub fn handle(&self) -> HICON {
        HICON(self.0 as *mut _)
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.handle());
        }
    }
}

/// AppStack's own icon at `size` pixels, the stand-in for icons that are loading or missing.
pub fn brand(size: i32) -> Result<Icon, String> {
    unsafe {
        let module = GetModuleHandleW(None).map_err(failure)?;
        let name = PCWSTR(std::ptr::without_provenance(1));
        LoadImageW(
            Some(module.into()),
            name,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
        .map(|icon| Icon(icon.0 as usize))
        .or_else(|_| {
            // Tests run in an executable without the resource.
            let icon = LoadIconW(None, IDI_APPLICATION).map_err(failure)?;
            CopyIcon(icon)
                .map(|icon| Icon(icon.0 as usize))
                .map_err(failure)
        })
    }
}

pub fn cache_path(spec: &Spec, root: &Path) -> PathBuf {
    let mut hash = DefaultHasher::new();
    3u32.hash(&mut hash);
    crate::LOGO_REVISION.hash(&mut hash);
    spec.hash(&mut hash);
    for path in &spec.paths {
        if let Ok(metadata) = std::fs::metadata(path) {
            metadata.len().hash(&mut hash);
            if let Ok(modified) = metadata.modified() {
                modified.hash(&mut hash);
            }
        }
    }
    root.join(format!("{:016x}.ico", hash.finish()))
}

/// A square of top-down BGRA pixels with straight alpha.
#[derive(Clone)]
pub struct Canvas {
    size: u32,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(size: u32) -> Self {
        Self {
            size,
            pixels: vec![0; size as usize * size as usize * 4],
        }
    }

    /// Blends a `width`-wide BGRA image over the canvas; whatever falls outside is dropped.
    fn overlay(&mut self, image: &[u8], width: u32, left: u32, top: u32) {
        for (row, line) in image.chunks_exact(width as usize * 4).enumerate() {
            for (column, source) in line.chunks_exact(4).enumerate() {
                let (x, y) = (left as usize + column, top as usize + row);
                if x >= self.size as usize || y >= self.size as usize || source[3] == 0 {
                    continue;
                }
                let start = (y * self.size as usize + x) * 4;
                let target = &mut self.pixels[start..start + 4];
                let over = u32::from(source[3]);
                let under = u32::from(target[3]) * (255 - over) / 255;
                let alpha = over + under;
                for channel in 0..3 {
                    target[channel] = ((u32::from(source[channel]) * over
                        + u32::from(target[channel]) * under)
                        / alpha) as u8;
                }
                target[3] = alpha as u8;
            }
        }
    }

    fn desaturate(&mut self) {
        for pixel in self.pixels.chunks_exact_mut(4) {
            let [blue, green, red] = [pixel[0], pixel[1], pixel[2]].map(u32::from);
            pixel[..3].fill(((red * 54 + green * 183 + blue * 19) / 256) as u8);
        }
    }

    /// The 1-bit mask rows icons carry beside their alpha, each padded to `align` bytes.
    fn mask(&self, align: usize) -> Vec<u8> {
        let side = self.size as usize;
        let stride = side.div_ceil(align * 8) * align;
        let mut mask = vec![0u8; stride * side];
        for (index, pixel) in self.pixels.chunks_exact(4).enumerate() {
            if pixel[3] == 0 {
                mask[index / side * stride + index % side / 8] |= 0x80 >> (index % side % 8);
            }
        }
        mask
    }

    pub fn icon(&self) -> Result<Icon, String> {
        unsafe {
            let side = self.size as i32;
            let color = CreateBitmap(side, side, 1, 32, Some(self.pixels.as_ptr().cast()));
            let mask = CreateBitmap(side, side, 1, 1, Some(self.mask(2).as_ptr().cast()));
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            });
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.map(|icon| Icon(icon.0 as usize)).map_err(failure)
        }
    }

    /// A single-image .ico file, for shortcuts and the disk cache.
    fn ico(&self) -> Vec<u8> {
        let side = self.size as usize;
        let mask = self.mask(4);
        let length = 40 + self.pixels.len() + mask.len();
        let mut file = Vec::with_capacity(22 + length);
        // ICONDIR and its one ICONDIRENTRY, where a side of 0 stands for 256.
        file.extend([0, 0, 1, 0, 1, 0, self.size as u8, self.size as u8, 0, 0]);
        file.extend([1, 0, 32, 0]);
        file.extend((length as u32).to_le_bytes());
        file.extend(22u32.to_le_bytes());
        // BITMAPINFOHEADER, whose height counts the image and its mask; both are bottom-up.
        for value in [
            40,
            self.size,
            self.size * 2,
            1 | (32 << 16),
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            file.extend(value.to_le_bytes());
        }
        for row in self.pixels.chunks_exact(side * 4).rev() {
            file.extend(row);
        }
        for row in mask.chunks_exact(mask.len() / side).rev() {
            file.extend(row);
        }
        file
    }
}

pub fn load(spec: &Spec, root: &Path) -> Result<(Icon, PathBuf), String> {
    let size = spec.size.clamp(16, 256);
    if let (true, Some(source)) = (spec.thumbnail, spec.paths.first()) {
        let canvas = unsafe { shell_image(source, size, SIIGBF_RESIZETOFIT) }
            .or_else(|_| decode_icon(source, size))?;
        return Ok((canvas.icon()?, PathBuf::new()));
    }
    let path = cache_path(spec, root);
    if path.exists() {
        if let Ok(icon) = load_file(&path, spec.size) {
            return Ok((icon, path));
        }
    }
    std::fs::create_dir_all(root).map_err(failure)?;
    let mut canvas = Canvas::new(size);
    let paths: Vec<_> = spec
        .paths
        .iter()
        .filter(|path| !path.is_empty())
        .take(match (spec.composite, spec.stack) {
            (false, _) => 1,
            (true, false) => 4,
            // More than three cards would leave too little of each one showing.
            (true, true) => 3,
        })
        .collect();
    if paths.is_empty() {
        canvas = render_icon(brand(size as i32)?.handle(), size)?;
    } else if spec.stack {
        let tile = stack_tile(paths.len() as u32, size);
        // Back to front, so the first application sits on top.
        for (index, source) in paths.iter().enumerate().rev() {
            let decoded = decode_icon(source, tile)
                .or_else(|_| render_icon(brand(tile as i32)?.handle(), tile))?;
            let (left, top) = stack_position(index as u32, paths.len() as u32, tile, size);
            canvas.overlay(&decoded.pixels, tile, left, top);
        }
    } else {
        for (index, source) in paths.iter().enumerate() {
            let cell = if spec.composite && paths.len() > 1 {
                (size - 4) / 2
            } else {
                size
            };
            // Mosaic shrinks the top-right/bottom-left pair: large, small, small, large.
            let tile = if spec.mosaic && cell < size && (index == 1 || index == 2) {
                cell * 2 / 3
            } else {
                cell
            };
            let decoded = decode_icon(source, tile)
                .or_else(|_| render_icon(brand(tile as i32)?.handle(), tile))?;
            let (left, top) = mosaic_position(index as u32, cell, tile, size);
            canvas.overlay(&decoded.pixels, tile, left, top);
        }
    }
    if spec.grayscale {
        canvas.desaturate();
    }
    let temporary = path.with_extension(format!("{}.tmp", appstack::model::new_id()));
    std::fs::write(&temporary, canvas.ico()).map_err(failure)?;
    if std::fs::rename(&temporary, &path).is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    Ok((canvas.icon()?, path))
}

/// Top-left corner of a tile centered in its 2x2 grid cell; a full-size tile fills the canvas.
fn mosaic_position(index: u32, cell: u32, tile: u32, size: u32) -> (u32, u32) {
    if cell == size {
        return (0, 0);
    }
    let center = (cell - tile) / 2;
    (
        (index % 2) * (cell + 4) + center,
        (index / 2) * (cell + 4) + center,
    )
}

/// Side of each card in a stack: one icon fills the canvas, more shrink so all fit.
fn stack_tile(count: u32, size: u32) -> u32 {
    if count <= 1 { size } else { size * 7 / 10 }
}

/// Top-left corner of card `index` (0 in front) in a stack of `count`: the front card sits at
/// the bottom left and each one behind it steps up and to the right.
fn stack_position(index: u32, count: u32, tile: u32, size: u32) -> (u32, u32) {
    if count <= 1 {
        return (0, 0);
    }
    let step = (size - tile) / (count - 1);
    (index * step, size - tile - index * step)
}

fn load_file(path: &Path, size: u32) -> Result<Icon, String> {
    unsafe {
        LoadImageW(
            None,
            PCWSTR(wide(path).as_ptr()),
            IMAGE_ICON,
            size as i32,
            size as i32,
            LR_LOADFROMFILE,
        )
        .map(|handle| Icon(handle.0 as usize))
        .map_err(failure)
    }
}

fn decode_icon(path: &str, size: u32) -> Result<Canvas, String> {
    let extension = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if ["png", "jpg", "jpeg", "bmp", "ico"]
        .iter()
        .any(|value| extension.eq_ignore_ascii_case(value))
    {
        return unsafe { decode_image(path, size) }.map_err(failure);
    }
    unsafe {
        // The Shell's image factory picks the best size a program ships, so large tiles stay
        // sharp; the classic call only knows the system's large icon, 32 pixels at 100%.
        shell_image(path, size, SIIGBF_ICONONLY).or_else(|error| {
            let mut info = SHFILEINFOW::default();
            if SHGetFileInfoW(
                PCWSTR(wide(path).as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut info),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            ) == 0
            {
                return Err(error);
            }
            // The structure is packed on x86, so its fields are only ever copied out.
            let icon = info.hIcon;
            if icon.is_invalid() {
                return Err(error);
            }
            render_icon(Icon(icon.0 as usize).handle(), size)
        })
    }
}

/// Decodes an image file with Windows' own codecs and fits it into a square.
unsafe fn decode_image(path: &str, size: u32) -> windows::core::Result<Canvas> {
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let decoder = factory.CreateDecoderFromFilename(
        PCWSTR(wide(path).as_ptr()),
        None,
        GENERIC_READ,
        WICDecodeMetadataCacheOnDemand,
    )?;
    // An .ico holds several sizes: the smallest one that covers the target, or the largest.
    let mut best: Option<((u32, u32), IWICBitmapFrameDecode, u32, u32)> = None;
    for index in 0..decoder.GetFrameCount()?.min(64) {
        let frame = decoder.GetFrame(index)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let rank = if width >= size {
            (0, width)
        } else {
            (1, u32::MAX - width)
        };
        if best.as_ref().is_none_or(|(current, ..)| rank < *current) {
            best = Some((rank, frame, width, height));
        }
    }
    let Some((_, frame, width, height)) = best else {
        return Err(E_FAIL.into());
    };
    let longest = width.max(height);
    if width.min(height) == 0 || longest > 16_384 {
        return Err(E_FAIL.into());
    }
    let fit = |side: u32| (side * size / longest).max(1);
    let (width, height) = (fit(width), fit(height));
    // Scaling needs premultiplied colors, or transparent edges would bleed into the image.
    let premultiplied = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)?;
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(
        &premultiplied,
        width,
        height,
        WICBitmapInterpolationModeHighQualityCubic,
    )?;
    let straight = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &scaler)?;
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    straight.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
    let mut canvas = Canvas::new(size);
    canvas.overlay(&pixels, width, (size - width) / 2, (size - height) / 2);
    Ok(canvas)
}

/// What Explorer shows for a path or Shell identifier: its icon, or with `SIIGBF_RESIZETOFIT`
/// its thumbnail when it has one.
unsafe fn shell_image(path: &str, size: u32, flags: SIIGBF) -> Result<Canvas, String> {
    let factory: IShellItemImageFactory =
        SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()), None).map_err(failure)?;
    let side = size as i32;
    let bitmap = factory
        .GetImage(SIZE { cx: side, cy: side }, flags)
        .map_err(failure)?;
    let result = bitmap_pixels(bitmap, size);
    let _ = DeleteObject(bitmap.into());
    result
}

unsafe fn bitmap_pixels(bitmap: HBITMAP, size: u32) -> Result<Canvas, String> {
    let mut shape = BITMAP::default();
    GetObjectW(
        bitmap.into(),
        size_of::<BITMAP>() as i32,
        Some((&mut shape as *mut BITMAP).cast()),
    );
    let (width, height) = (shape.bmWidth, shape.bmHeight.abs());
    // Thumbnails keep their proportions, so one side may be shorter; none is larger.
    if !(1..=size as i32).contains(&width) || !(1..=size as i32).contains(&height) {
        return Err("Unexpected icon bitmap size".into());
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(None);
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    let count = GetDIBits(
        dc,
        bitmap,
        0,
        height as u32,
        Some(pixels.as_mut_ptr().cast()),
        &mut info,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(dc);
    if count == 0 {
        return Err("Could not read icon bitmap".into());
    }
    straighten(&mut pixels);
    let mut canvas = Canvas::new(size);
    canvas.overlay(
        &pixels,
        width as u32,
        (size - width as u32) / 2,
        (size - height as u32) / 2,
    );
    Ok(canvas)
}

/// Turns GDI's premultiplied pixels into straight alpha; a bitmap without alpha is opaque
/// wherever it is not black.
fn straighten(pixels: &mut [u8]) {
    let has_alpha = pixels.chunks_exact(4).any(|pixel| pixel[3] != 0);
    for pixel in pixels.chunks_exact_mut(4) {
        if !has_alpha {
            pixel[3] = if pixel[..3].iter().any(|value| *value != 0) {
                255
            } else {
                0
            };
        } else if pixel[3] != 0 && pixel[3] != 255 {
            let alpha = u32::from(pixel[3]);
            for value in &mut pixel[..3] {
                *value = (u32::from(*value) * 255 / alpha).min(255) as u8;
            }
        }
    }
}

pub fn render_icon(icon: HICON, size: u32) -> Result<Canvas, String> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(failure)?;
        let previous = SelectObject(dc, bitmap.into());
        let mut canvas = Canvas::new(size);
        std::ptr::write_bytes(bits.cast::<u8>(), 0, canvas.pixels.len());
        let result = DrawIconEx(dc, 0, 0, icon, size as i32, size as i32, 0, None, DI_NORMAL)
            .map_err(failure);
        let _ = GdiFlush();
        let length = canvas.pixels.len();
        canvas
            .pixels
            .copy_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), length));
        SelectObject(dc, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        result?;
        straighten(&mut canvas.pixels);
        Ok(canvas)
    }
}

pub fn prune_cache(root: &Path) {
    let Ok(files) = std::fs::read_dir(root) else {
        return;
    };
    let mut files: Vec<_> = files
        .filter_map(Result::ok)
        .filter_map(|file| {
            let metadata = file.metadata().ok()?;
            (metadata.is_file()
                && file
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "ico"))
            .then(|| (metadata.modified().ok(), file.path(), metadata.len()))
        })
        .collect();
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut size: u64 = files.iter().map(|(_, _, size)| size).sum();
    let mut count = files.len();
    for (_, path, length) in files {
        if count <= 1024 && size <= 64 * 1024 * 1024 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            count -= 1;
            size = size.saturating_sub(length);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mosaic_alternates_large_and_small_tiles_without_overlap() {
        let (size, cell) = (64, 30);
        let small = cell * 2 / 3;
        assert_eq!(mosaic_position(0, cell, cell, size), (0, 0));
        assert_eq!(mosaic_position(3, cell, cell, size), (34, 34));
        // Small tiles stay centered inside their own cells.
        assert_eq!(mosaic_position(1, cell, small, size), (34 + 5, 5));
        assert_eq!(mosaic_position(2, cell, small, size), (5, 34 + 5));
        assert_eq!(mosaic_position(0, size, size, size), (0, 0));
    }

    #[test]
    fn stack_cards_step_diagonally_and_stay_inside_the_canvas() {
        let size = 64;
        assert_eq!(stack_position(0, 1, stack_tile(1, size), size), (0, 0));
        for count in 2..=3 {
            let tile = stack_tile(count, size);
            assert!(tile < size);
            // Front card at the bottom left, last card at the top right corner.
            assert_eq!(stack_position(0, count, tile, size), (0, size - tile));
            let (left, top) = stack_position(count - 1, count, tile, size);
            assert!(left + tile <= size && top < size - tile);
            assert!(
                size - tile - left <= count,
                "the back card reaches the right edge"
            );
        }
    }
}
