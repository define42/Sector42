use super::{Texture, int, name, range, records};

pub(super) fn decode(data: &[u8], palette: Option<&[u8]>) -> Result<Vec<Texture>, String> {
    let count = int(range(data, 0, 4)?, 0);
    if !(0..=4096).contains(&count) {
        return Err("Invalid BSP texture count".into());
    }
    let offsets = records::<4>(range(data, 4, count as usize * 4)?)?;
    let mut textures = Vec::with_capacity(offsets.len());
    let mut pixels_left = 16_777_216_usize;
    for offset in offsets {
        let start = int(offset, 0);
        if start == -1 {
            // Keep the index available even if this slot is not embedded.
            textures.push(Texture {
                name: "missing".into(),
                width: 1,
                height: 1,
                rgba: vec![128, 128, 128, 255],
            });
            continue;
        }
        let bytes = data.get(start as usize..).ok_or("Invalid miptex offset")?;
        let header = range(bytes, 0, 40)?;
        let width = int(header, 16) as u32;
        let height = int(header, 20) as u32;
        if !(1..=2048).contains(&width) || !(1..=2048).contains(&height) {
            return Err("Unsupported BSP texture dimensions".into());
        }
        let len = (width * height) as usize;
        pixels_left = pixels_left
            .checked_sub(len)
            .ok_or("Map textures too large")?;
        let base = int(header, 24);
        if base < 40 {
            return Err("Missing BSP texture pixels".into());
        }
        let mut rgba = Vec::with_capacity(len * 4);
        for &index in range(bytes, base as usize, len)? {
            if let Some(colors) = palette {
                let rgb = usize::from(index) * 3;
                rgba.extend_from_slice(&colors[rgb..rgb + 3]);
            } else {
                rgba.extend_from_slice(&[index; 3]);
            }
            rgba.push(255);
        }
        textures.push(Texture {
            name: name(&header[..16]),
            width,
            height,
            rgba,
        });
    }
    Ok(textures)
}
