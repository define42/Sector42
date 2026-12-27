//! Pack each face's static light samples into a single-channel atlas.
//! Vertices initially hold light coordinates in the BSP's 16-unit sample grid.

use crate::Vertex;

const WIDTH: usize = 2048;

pub(super) struct Atlas {
    pub pixels: Vec<u8>,
    // Open shelf (next x, row y) for each possible rectangle height.
    shelves: Vec<(usize, usize)>,
}

impl Atlas {
    pub fn new() -> Self {
        Self {
            pixels: vec![128; WIDTH],
            shelves: vec![(WIDTH, 0); WIDTH + 1],
        }
    }

    fn insert(&mut self, width: usize, height: usize, data: &[u8]) -> Option<[f32; 2]> {
        if width > WIDTH || height > WIDTH {
            return None;
        }
        let rows = data.get(..width * height)?.chunks_exact(width);
        let shelf = &mut self.shelves[height];
        if shelf.0 + width > WIDTH {
            let y = self.pixels.len() / WIDTH;
            if y + height > WIDTH {
                return None;
            }
            *shelf = (0, y);
            self.pixels.resize((y + height) * WIDTH, 128);
        }
        let (x, y) = *shelf;
        shelf.0 += width;
        for (dy, row) in rows.enumerate() {
            let start = (y + dy) * WIDTH + x;
            self.pixels[start..start + width].copy_from_slice(row);
        }
        Some([x as f32 + 0.5, y as f32 + 0.5])
    }

    pub fn bake(&mut self, vertices: &mut [Vertex], samples: &[u8], styles: &[u8]) {
        if vertices.is_empty() {
            return;
        }
        let [mut left, mut top] = vertices[0].light_uv;
        let (mut right, mut bottom) = (left, top);
        for vertex in vertices.iter() {
            let [u, v] = vertex.light_uv;
            left = left.min(u);
            top = top.min(v);
            right = right.max(u);
            bottom = bottom.max(v);
        }
        // The BSP stores one sample at both ends of each rounded-out extent.
        let (left, top) = (left.floor(), top.floor());
        let w = (right.ceil() - left) as usize + 1;
        let h = (bottom.ceil() - top) as usize + 1;
        // Styles occupy consecutive rectangles. Prefer the steady contribution
        // (style zero), or freeze the first style if that is all the map has.
        let offset = styles
            .iter()
            .take_while(|&&id| id != 255)
            .position(|&id| id == 0)
            .unwrap_or(0);
        let origin = if styles[0] != 255 && w <= WIDTH && h <= WIDTH {
            samples
                .get(offset * w * h..)
                .and_then(|data| self.insert(w, h, data))
        } else {
            None
        };
        for vertex in vertices {
            vertex.light_uv = if let Some([x, y]) = origin {
                let [u, v] = vertex.light_uv;
                [x + (u - left), y + (v - top)]
            } else {
                // Missing samples, unlit materials and atlas overflow.
                [0.5; 2]
            };
        }
    }
}
