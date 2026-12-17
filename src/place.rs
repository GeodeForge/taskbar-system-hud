pub const CPU: usize = 0;
pub const GPU: usize = 2;
pub const NET: usize = 3;
pub const NAMES: [&str; 4] = ["CPU", "RAM", "GPU", "Net"];

pub const TEXT: [i32; 4] = [50, 66, 66, 70];
pub const COMPACT: [i32; 4] = [34, 34, 34, 74];
pub const GRAPH_GAP: i32 = 6;
pub const GAP: i32 = 12;
pub const MARGIN: i32 = 12;
const GRAPH_MOST: i32 = 67;
const GRAPH_LEAST: i32 = 24;
const FULL_HEIGHT: i32 = 42;
const COMPACT_HEIGHT: i32 = 30;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Modules(pub u8);

impl Modules {
    pub const ALL: Modules = Modules(0b1111);

    pub fn from_saved(saved: Option<u32>) -> Modules {
        match saved.map(|s| s as u8 & Modules::ALL.0) {
            Some(bits) if bits != 0 => Modules(bits),
            _ => Modules::ALL,
        }
    }
    pub fn has(self, module: usize) -> bool {
        self.0 & (1 << module) != 0
    }
    pub fn toggled(self, module: usize) -> Option<Modules> {
        let next = self.0 ^ (1 << module);
        (next != 0).then_some(Modules(next))
    }
    pub fn shown(self) -> impl Iterator<Item = usize> {
        (0..NAMES.len()).filter(move |m| self.has(*m))
    }
}

impl Default for Modules {
    fn default() -> Self {
        Modules::ALL
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layout {
    Full(i32),
    Compact,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gap {
    pub from: i32,
    pub to: i32,
    pub beside_tray: bool,
}

pub fn gaps(taken: &[(i32, i32)], tray: i32) -> Vec<Gap> {
    let mut taken: Vec<_> = taken.iter().copied().filter(|t| t.0 < tray && t.1 > t.0).collect();
    taken.sort_unstable();
    let mut found = Vec::new();
    let mut free_from = 0;
    for (from, to) in taken {
        if from > free_from {
            found.push(Gap { from: free_from, to: from, beside_tray: false });
        }
        free_from = free_from.max(to);
    }
    if tray > free_from {
        found.push(Gap { from: free_from, to: tray, beside_tray: true });
    }
    found
}

pub fn width(layout: Layout, modules: Modules) -> i32 {
    let cells: i32 = match layout {
        Layout::Full(graph) => modules.shown().map(|m| TEXT[m] + GRAPH_GAP + graph).sum(),
        Layout::Compact => modules.shown().map(|m| COMPACT[m]).sum(),
        Layout::Hidden => return 0,
    };
    cells + GAP * (modules.shown().count() as i32 - 1) + MARGIN * 2
}

fn choose(room: i32, height: i32, modules: Modules) -> Layout {
    let graph = (room - width(Layout::Full(0), modules)) / modules.shown().count() as i32;
    if graph >= GRAPH_LEAST && height >= FULL_HEIGHT {
        Layout::Full(graph.min(GRAPH_MOST))
    } else if room >= width(Layout::Compact, modules) && height >= COMPACT_HEIGHT {
        Layout::Compact
    } else {
        Layout::Hidden
    }
}

pub fn place(gaps: &[Gap], height: i32, modules: Modules) -> (i32, Layout) {
    let options: Vec<_> = gaps.iter().map(|g| (g, choose(g.to - g.from, height, modules))).collect();
    let best = options
        .iter()
        .find(|o| matches!(o.1, Layout::Full(_)))
        .or_else(|| options.iter().find(|o| o.1 == Layout::Compact));
    match best {
        Some((gap, layout)) if gap.beside_tray => (gap.to - width(*layout, modules), *layout),
        Some((gap, layout)) => (gap.from, *layout),
        None => (0, Layout::Hidden),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: (i32, i32) = (627, 1293);
    const TRAY: i32 = 1610;

    fn at(taken: &[(i32, i32)], modules: Modules) -> (i32, Layout) {
        place(&gaps(taken, TRAY), 48, modules)
    }

    #[test]
    fn centred_icons_leave_the_left_corner() {
        assert_eq!(at(&[APPS], Modules::ALL), (0, Layout::Full(GRAPH_MOST)));
    }

    #[test]
    fn the_windows_widgets_button_keeps_its_corner() {
        let (x, layout) = at(&[(0, 150), APPS], Modules::ALL);
        assert_eq!(x, 150);
        assert!(matches!(layout, Layout::Full(_)));
        assert!(x + width(layout, Modules::ALL) <= APPS.0);
    }

    #[test]
    fn left_aligned_icons_put_the_meters_beside_the_tray() {
        let (x, layout) = at(&[(0, 45), (48, 268), (270, 700)], Modules::ALL);
        assert_eq!(layout, Layout::Full(GRAPH_MOST));
        assert_eq!(x + width(layout, Modules::ALL), TRAY);
    }

    #[test]
    fn a_full_left_side_moves_them_to_free_space_on_the_right() {
        let (x, layout) = at(&[(0, 150), (300, 1000)], Modules::ALL);
        assert!(matches!(layout, Layout::Full(_)));
        assert!(x >= 1000);
    }

    #[test]
    fn nothing_is_ever_covered() {
        for bits in 1..=15 {
            let modules = Modules(bits);
            for start in (0..1600).step_by(7) {
                for widgets in [0, 48, 150, 260] {
                    let taken = [(0, widgets), (start.max(widgets), (start + 500).min(1600))];
                    for height in [28, 32, 40, 48] {
                        let (x, layout) = place(&gaps(&taken, TRAY), height, modules);
                        let end = x + width(layout, modules);
                        if layout != Layout::Hidden {
                            assert!(x >= 0 && end <= TRAY);
                            assert!(taken.iter().all(|t| t.1 <= t.0 || end <= t.0 || x >= t.1));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_small_taskbar_gets_the_short_form() {
        let free = gaps(&[APPS], TRAY);
        assert_eq!(place(&free, 32, Modules::ALL).1, Layout::Compact);
        assert_eq!(place(&free, 24, Modules::ALL).1, Layout::Hidden);
    }

    #[test]
    fn the_last_meter_cannot_be_turned_off() {
        let only_net = Modules(1 << NET);
        assert_eq!(only_net.toggled(NET), None);
        assert_eq!(only_net.toggled(0), Some(Modules(0b1001)));
        assert_eq!(Modules::from_saved(Some(0)), Modules::ALL);
        assert_eq!(Modules::from_saved(None), Modules::ALL);
        assert_eq!(Modules::from_saved(Some(0b0101)), Modules(0b0101));
    }
}
