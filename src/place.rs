pub const CPU: usize = 0;
pub const RAM: usize = 1;
pub const GPU: usize = 2;
pub const NET: usize = 3;
/// This computer's four meters, then another computer's CPU, RAM, GPU and Net (see remote.rs).
pub const NAMES: [&str; 8] = ["CPU", "RAM", "GPU", "Net", "CPU", "RAM", "GPU", "Net"];
/// How many of the meters are this computer's own, the ones the menu turns on and off.
pub const OWN: usize = 4;

/// The text column of each meter with graphs: a name over a value, or for Net the two speeds.
pub const TEXT: [i32; 8] = [34, 34, 34, 60, 34, 34, 34, 60];
/// The text column of a meter that also shows a temperature after its name.
pub const WARM_TEXT: i32 = 62;
/// Each meter in the short form, without graphs.
pub const COMPACT: [i32; 8] = [34, 34, 34, 60, 34, 34, 34, 60];
pub const GRAPH_GAP: i32 = 4;
pub const GAP: i32 = 12;
/// The room before another computer's meters, which holds the line that sets them apart.
pub const GROUP_GAP: i32 = 16;
pub const MARGIN: i32 = 8;
pub const GRAPH_MOST: i32 = 28;
const GRAPH_LEAST: i32 = 16;
const FULL_HEIGHT: i32 = 36;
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
        module < 8 && self.0 & (1 << module) != 0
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

/// What the meters are asked to show: which meters, which of them have a temperature after the name, and whether
/// graphs are wanted at all.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Want {
    pub modules: Modules,
    pub warm: u8,
    pub graphs: bool,
}

impl Want {
    #[cfg(test)]
    pub fn of(modules: Modules) -> Want {
        Want { modules, warm: 0, graphs: true }
    }
    fn with(self, modules: Modules) -> Want {
        Want { modules, ..self }
    }
    fn text(self, m: usize) -> i32 {
        if self.warm & (1 << m) != 0 {
            WARM_TEXT
        } else {
            TEXT[m]
        }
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

/// Where one meter sits, in pixels at 100% from the left edge of the meters: its text and its graph.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cell {
    pub meter: usize,
    pub text: i32,
    pub text_width: i32,
    /// The graph's left edge and width; zero width in the short form.
    pub graph: i32,
    pub graph_width: i32,
    /// Where the line before another computer's meters goes, for the first of them.
    pub divider: Option<i32>,
}

/// Every shown meter's place. The painter, the hover notes and the width all come from here.
pub fn cells(layout: Layout, want: Want) -> Vec<Cell> {
    let mut found = Vec::new();
    let mut x = MARGIN;
    let mut before: Option<usize> = None;
    for m in want.modules.shown() {
        let mut divider = None;
        if let Some(b) = before {
            if b < OWN && m >= OWN {
                divider = Some(x + GROUP_GAP / 2);
                x += GROUP_GAP;
            } else {
                x += GAP;
            }
        }
        let cell = match layout {
            Layout::Full(graph) => {
                let text_width = want.text(m);
                Cell { meter: m, text: x, text_width, graph: x + text_width + GRAPH_GAP, graph_width: graph, divider }
            }
            _ => Cell { meter: m, text: x, text_width: COMPACT[m], graph: x + COMPACT[m], graph_width: 0, divider },
        };
        x = cell.graph + cell.graph_width;
        found.push(cell);
        before = Some(m);
    }
    found
}

pub fn width(layout: Layout, want: Want) -> i32 {
    if layout == Layout::Hidden {
        return 0;
    }
    cells(layout, want).last().map_or(0, |c| c.graph + c.graph_width) + MARGIN
}

fn choose(room: i32, height: i32, want: Want) -> Layout {
    let count = want.modules.shown().count() as i32;
    let graph = (room - width(Layout::Full(0), want)) / count.max(1);
    if want.graphs && graph >= GRAPH_LEAST && height >= FULL_HEIGHT {
        Layout::Full(graph.min(GRAPH_MOST))
    } else if room >= width(Layout::Compact, want) && height >= COMPACT_HEIGHT {
        Layout::Compact
    } else {
        Layout::Hidden
    }
}

pub fn place(gaps: &[Gap], height: i32, want: Want) -> (i32, Layout) {
    let options: Vec<_> = gaps.iter().map(|g| (g, choose(g.to - g.from, height, want))).collect();
    let best = options
        .iter()
        .find(|o| matches!(o.1, Layout::Full(_)))
        .or_else(|| options.iter().find(|o| o.1 == Layout::Compact));
    match best {
        Some((gap, layout)) if gap.beside_tray => (gap.to - width(*layout, want), *layout),
        Some((gap, layout)) => (gap.from, *layout),
        None => (0, Layout::Hidden),
    }
}

/// Places the meters asked for, and if they fit nowhere, this computer's own without another computer's, so that saving
/// an address never hides the whole bar. Gives the meters that are shown.
pub fn place_some(gaps: &[Gap], height: i32, want: Want) -> (i32, Layout, Modules) {
    let (x, layout) = place(gaps, height, want);
    let own = Modules(want.modules.0 & Modules::ALL.0);
    if layout == Layout::Hidden && own != want.modules && own.0 != 0 {
        let (x, layout) = place(gaps, height, want.with(own));
        return (x, layout, own);
    }
    (x, layout, want.modules)
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: (i32, i32) = (627, 1293);
    const TRAY: i32 = 1610;

    fn at(taken: &[(i32, i32)], modules: Modules) -> (i32, Layout) {
        place(&gaps(taken, TRAY), 48, Want::of(modules))
    }

    const SEVEN: Modules = Modules(0b1011_1111);

    /// The slim layout's widths, as designed.
    #[test]
    fn the_slim_layout_is_as_wide_as_designed() {
        let warm = 1 << CPU | 1 << GPU | 1 << 4;
        let four = Want { modules: Modules::ALL, warm, graphs: true };
        let seven = Want { modules: SEVEN, warm, graphs: true };
        assert_eq!(width(Layout::Full(GRAPH_MOST), four), 398);
        assert_eq!(width(Layout::Full(GRAPH_MOST), seven), 690);
        assert_eq!(width(Layout::Compact, four), 214);
        assert_eq!(width(Layout::Compact, seven), 382);
        // The divider sits in the middle of the room before the other computer's first meter.
        let c = cells(Layout::Compact, seven);
        assert_eq!(c[4].meter, 4);
        assert_eq!(c[4].divider, Some(c[3].graph + GROUP_GAP / 2));
        assert!(c.iter().take(4).all(|c| c.divider.is_none()));
        // With graphs turned off, the short form is used even where graphs would fit.
        let plain = Want { graphs: false, ..four };
        assert_eq!(place(&gaps(&[APPS], TRAY), 48, plain).1, Layout::Compact);
        // A 40-pixel taskbar keeps its graphs now (the old layout needed 42).
        assert!(matches!(place(&gaps(&[APPS], TRAY), 40, four).1, Layout::Full(_)));
    }

    #[test]
    fn graphs_shrink_before_they_go() {
        let four = Want::of(Modules::ALL);
        let tight = width(Layout::Full(20), four);
        assert_eq!(place(&gaps(&[], tight), 48, four).1, Layout::Full(20));
        let too_tight = width(Layout::Full(15), four);
        assert_eq!(place(&gaps(&[], too_tight), 48, four).1, Layout::Compact);
    }

    /// A 1280-pixel taskbar with centred icons fits this computer's four meters in the short
    /// form but not seven; the four must still show.
    #[test]
    fn seven_that_do_not_fit_leave_the_local_four() {
        let free = gaps(&[(0, 150), (415, 865)], 1030);
        let seven = Want::of(SEVEN);
        assert_eq!(place(&free, 48, seven).1, Layout::Hidden);
        let (_, layout, shown) = place_some(&free, 48, seven);
        assert_eq!((layout, shown), (Layout::Compact, Modules::ALL));
        // Where the seven fit, they are all shown, and on a 1920-pixel taskbar now with their graphs.
        let wide = gaps(&[(0, 150), (735, 1185)], 1650);
        assert_eq!(place_some(&wide, 48, seven).2, SEVEN);
        assert!(matches!(place_some(&wide, 48, seven).1, Layout::Full(_)));
        // Nothing fits at all: hidden, as before.
        assert_eq!(place_some(&gaps(&[], 100), 48, seven).1, Layout::Hidden);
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
        assert!(x + width(layout, Want::of(Modules::ALL)) <= APPS.0);
    }

    #[test]
    fn left_aligned_icons_put_the_meters_beside_the_tray() {
        let (x, layout) = at(&[(0, 45), (48, 268), (270, 700)], Modules::ALL);
        assert_eq!(layout, Layout::Full(GRAPH_MOST));
        assert_eq!(x + width(layout, Want::of(Modules::ALL)), TRAY);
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
            let modules = Want::of(Modules(bits));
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
        assert_eq!(place(&free, 32, Want::of(Modules::ALL)).1, Layout::Compact);
        assert_eq!(place(&free, 24, Want::of(Modules::ALL)).1, Layout::Hidden);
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
