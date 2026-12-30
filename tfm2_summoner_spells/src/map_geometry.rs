//! Match geometry for TFM2 0.8.1. Map mods can change the game's coordinate-to-cell conversion.
use crate::hooks::{self, GAME_BASE};

const CELLS: usize = 30;
const VANILLA: i64 = 960_000;
/// World slot holding the pointer to the shared map tables (0.8.1; it used to be a per-World cache of Vecs).
const MAP_TABLES: usize = 0xef30;
const CELL_INSTRUCTION: usize = 0x18aa104;

pub struct Geometry {
    extent: (i64, i64),
    conversion: Option<(u8, u64, i64)>,
    walls: Vec<u8>,
    live_walls: bool,
}

impl Geometry {
    pub fn load() -> Self {
        let mut geometry = Self {
            extent: (VANILLA, VANILLA),
            conversion: None,
            walls: Vec::new(),
            live_walls: false,
        };
        geometry.conversion = Self::host_conversion();
        if let Some((_, _, extent)) = geometry.conversion {
            geometry.extent = (extent, extent);
        }
        // This static file describes the stock map only.
        if geometry.extent == (VANILLA, VANILLA) {
            geometry.walls = hooks::mod_file("map.txt")
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|s| {
                    s.trim()
                        .bytes()
                        .map(|b| u8::from(b == b'1'))
                        .collect::<Vec<_>>()
                })
                .filter(|cells| cells.len() == CELLS * CELLS)
                .unwrap_or_default();
        }
        geometry
    }

    fn host_conversion() -> Option<(u8, u64, i64)> {
        let base = GAME_BASE.load(std::sync::atomic::Ordering::Relaxed);
        let mut instruction = [0; 17];
        if base == 0 || !hooks::read_bytes(base + CELL_INSTRUCTION, &mut instruction) {
            return None;
        }
        Self::decode(instruction)
    }

    fn decode(op: [u8; 17]) -> Option<(u8, u64, i64)> {
        if op[..3] != [0x48, 0xc1, 0xe8]
            || op[4..6] != [0x48, 0xb9]
            || op[14..] != [0x48, 0xf7, 0xe1]
        {
            return None;
        }
        let shift = op[3];
        let multiplier = u64::from_le_bytes(op[6..14].try_into().ok()?);
        if shift > 32 || multiplier == 0 {
            return None;
        }
        let cell = 2f64.powi(64 + shift as i32) / multiplier as f64;
        (1000.0..1_000_000.0).contains(&cell).then_some((
            shift,
            multiplier,
            (cell * CELLS as f64) as i64,
        ))
    }

    pub fn prepare(&mut self, world: Option<usize>, bounds: Option<(i64, i64)>) {
        if let Some(bounds) = bounds {
            if !self.live_walls && bounds != (VANILLA, VANILLA) && self.extent == (VANILLA, VANILLA)
            {
                self.walls.clear();
            }
            if self.extent != bounds {
                self.extent = bounds;
                self.conversion = Self::host_conversion();
            }
        }
        if self.live_walls {
            return;
        }
        let Some(world) = world else { return };
        // 0.8.1: the list of cells visible from each cell is one u16 array, with a u32 end index per cell.
        // Wall cells have an empty list. Same tables the Wards mod reads.
        let Some(tables) = hooks::read_word(world + MAP_TABLES).filter(|&p| p >= 0x10000) else { return };
        let word = |offset: usize| hooks::read_word(tables + offset).unwrap_or(0);
        let (pointer, count, total) = (word(0x18), word(0x20), word(0x38));
        let mut ends = [0; CELLS * CELLS * 4];
        if count != CELLS * CELLS || pointer < 0x10000 || total == 0 || !hooks::read_bytes(pointer, &mut ends) {
            return;
        }
        let mut walls = Vec::with_capacity(CELLS * CELLS);
        let mut start = 0;
        for end in ends.chunks_exact(4) {
            let end = u32::from_le_bytes(end.try_into().unwrap()) as usize;
            if end < start || end > total || end - start > CELLS * CELLS {
                return;
            }
            walls.push(u8::from(end == start));
            start = end;
        }
        if walls.contains(&0) {
            self.walls = walls;
            self.live_walls = true;
        }
    }

    pub fn contains(&self, x: i64, y: i64) -> bool {
        (0..self.extent.0).contains(&x) && (0..self.extent.1).contains(&y)
    }

    pub fn in_inset(&self, x: i64, y: i64, inset: i64) -> bool {
        (inset..=self.extent.0 - inset).contains(&x) && (inset..=self.extent.1 - inset).contains(&y)
    }

    pub fn clamp_inset(&self, x: f64, y: f64, inset: i64) -> (i64, i64) {
        let clamp = |pos: f64, limit: i64| {
            let inset = inset.min(limit / 2);
            pos.clamp(inset as f64, (limit - inset) as f64) as i64
        };
        (clamp(x, self.extent.0), clamp(y, self.extent.1))
    }

    fn cell(&self, at: i64, extent: i64) -> usize {
        // Use the host's integer cell conversion when it matches the map axis.
        // Rectangular maps or a replaced conversion instruction use the axis size.
        let index = match self.conversion {
            Some((shift, multiplier, span)) if (span - extent).abs() <= CELLS as i64 => {
                (((at as u64 >> shift) as u128 * multiplier as u128) >> 64) as usize
            }
            _ => ((at * CELLS as i64) / extent) as usize,
        };
        index.min(CELLS - 1)
    }

    pub fn walkable(&self, x: i64, y: i64) -> bool {
        if !self.contains(x, y) {
            return false;
        }
        let cell = self.cell(y, self.extent.1) * CELLS + self.cell(x, self.extent.0);
        self.walls
            .get(cell)
            .map_or(self.extent == (VANILLA, VANILLA), |&wall| wall == 0)
    }

    #[cfg(test)]
    pub fn fixture(extent: i64, blocked: (usize, usize)) -> Self {
        let mut walls = vec![0; CELLS * CELLS];
        walls[blocked.1 * CELLS + blocked.0] = 1;
        let conversion = Some((8, 0x0103_c847_9676_a2eb, extent));
        Self {
            extent: (extent, extent),
            conversion,
            walls,
            live_walls: true,
        }
    }
}
