pub const CPU: usize = 0;
pub const RAM: usize = 1;
pub const GPU: usize = 2;
pub const NET: usize = 3;
/// How many of the meters are this computer's own, the ones the menu turns on and off.
pub const OWN: usize = 4;
/// This computer's four meters, then each other computer's CPU, RAM, GPU and Net, four to a computer (see remote.rs).
pub const METERS: usize = OWN + 4 * crate::pack::OTHERS;
const _: () = assert!(METERS <= 128);
const NAMES: [&str; 4] = ["CPU", "RAM", "GPU", "Net"];

/// Which of CPU, RAM, GPU and Net a meter is.
pub fn kind(m: usize) -> usize {
    m % 4
}

/// Whose a meter is: 0 for this computer, k + 1 for other computer k.
pub fn computer(m: usize) -> usize {
    m / 4
}

pub fn name(m: usize) -> &'static str {
    NAMES[kind(m)]
}

/// The text column of each meter with graphs: a name over a value, or for Net the two speeds.
pub fn text_of(m: usize) -> i32 {
    if kind(m) == NET {
        60
    } else {
        34
    }
}
/// The text column of a meter that also shows a temperature after its name.
pub const WARM_TEXT: i32 = 62;
/// Each meter in the short form, without graphs.
pub fn compact_of(m: usize) -> i32 {
    text_of(m)
}
pub const GRAPH_GAP: i32 = 4;
pub const GAP: i32 = 12;
/// The room before each other computer's meters, which holds the line that sets them apart.
pub const GROUP_GAP: i32 = 16;
pub const MARGIN: i32 = 8;
/// With other computers on the taskbar, each computer's meters sit on a tile of their own with its name first, so
/// they are told apart at a glance, but for mini bars. The room inside a tile's edge, the room between tiles, the name's column and the
/// room after it.
pub const TILE_PAD: i32 = 6;
pub const TILE_GAP: i32 = 6;
/// Mini bars have no tile drawn behind them, so they need less room at their sides.
const MINI_PAD: i32 = 2;
pub const LABEL: i32 = 64;
pub const LABEL_GAP: i32 = 8;
pub const GRAPH_MOST: i32 = 28;
const GRAPH_LEAST: i32 = 16;
/// The mini bars of one computer: each bar's width, the room between bars, the width of the last one, which download
/// and upload share, and the block that holds the bars and the start of the name under them.
pub const MINI_BAR: i32 = 7;
pub const MINI_GAP: i32 = 1;
pub const MINI_NET: i32 = 8;
pub const MINI_BLOCK: i32 = 50;
/// Graphs widen and narrow in steps this wide, so a few pixels' change on the taskbar (the clock, a badge) does not
/// move the meters.
const GRAPH_STEP: i32 = 4;
/// Room kept free beside graphs that stretch to fit: about one taskbar button. The meters look at the taskbar every
/// two seconds; without it, a button that opens in between sits under them until the next look, and they shrink and
/// move each time one opens or closes.
pub const RESERVE: i32 = 48;
const FULL_HEIGHT: i32 = 36;
/// A taskbar at least this tall at 100% (the standard one is 48) puts a temperature on a line of its own, between the
/// name and the value, so the meter is no wider than one without; a shorter one puts it after the name.
const TALL_HEIGHT: i32 = 46;

pub fn tall(height: i32) -> bool {
    height >= TALL_HEIGHT
}
const COMPACT_HEIGHT: i32 = 30;

#[derive(Clone, Copy, PartialEq, Debug)]
/// One bit for each meter: this computer's four, then four for each of sixteen other computers.
pub struct Modules(pub u128);

impl Modules {
    pub const ALL: Modules = Modules(0b1111);

    pub fn from_saved(saved: Option<u32>) -> Modules {
        match saved.map(|s| s as u128 & Modules::ALL.0) {
            Some(bits) if bits != 0 => Modules(bits),
            _ => Modules::ALL,
        }
    }
    pub fn has(self, module: usize) -> bool {
        module < METERS && self.0 & (1 << module) != 0
    }
    pub fn toggled(self, module: usize) -> Option<Modules> {
        let next = self.0 ^ (1 << module);
        (next != 0).then_some(Modules(next))
    }
    pub fn shown(self) -> impl Iterator<Item = usize> {
        (0..METERS).filter(move |m| self.has(*m))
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
    pub warm: u128,
    pub graphs: bool,
    /// The taskbar is tall enough for three lines (see tall).
    pub tall: bool,
    /// The meters of the other computers marked "small" in Settings: the first to lose their graphs.
    pub small: u128,
    /// The meters drawn in the short form though others have graphs, as `place` found room.
    pub short: u128,
    /// The meters of the computers shown as mini bars.
    pub mini: u128,
    /// Each computer on a named tile, when another computer's meters are shown beside this one's (see TILE_PAD).
    pub named: bool,
}

impl Want {
    #[cfg(test)]
    pub fn of(modules: Modules) -> Want {
        Want { modules, warm: 0, graphs: true, tall: false, small: 0, short: 0, mini: 0, named: false }
    }
    fn with(self, modules: Modules) -> Want {
        Want { modules, ..self }
    }
    fn text(self, m: usize) -> i32 {
        if self.warm & (1 << m) != 0 && !self.tall {
            WARM_TEXT
        } else {
            text_of(m)
        }
    }
    /// Whether the meters are drawn on named tiles: asked for, and another computer's meters are among them.
    pub fn tiled(self) -> bool {
        self.named && self.modules.0 >> OWN != 0
    }
    /// Whether a meter has its graph in the layout given.
    pub fn graph_of(self, layout: Layout, m: usize) -> bool {
        matches!(layout, Layout::Full(_)) && (self.short | self.mini) & (1 << m) == 0
    }
    /// Whether a meter is one of a computer's mini bars.
    pub fn is_mini(self, m: usize) -> bool {
        self.mini & (1 << m) != 0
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
    /// The free room ends where the Start button begins, as on a taskbar with its icons in the centre.
    pub before_start: bool,
}

/// Where on the taskbar the meters go, chosen in Settings. Left begins at the left end of the free room: at the edge
/// with the taskbar's icons in the centre, after the icons with them on the left. Centre ends at the Start button or,
/// with no room before it, is the middle of the taskbar, as near as the icons allow. Right ends at the clock and the icons beside it. Until one is chosen, and
/// where the chosen place has no room, it is the room with the most graphs, the leftmost among equals.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Spot {
    #[default]
    Unchosen,
    Left,
    Centre,
    Right,
}

impl Spot {
    pub const ALL: [(Spot, &'static str); 3] =
        [(Spot::Left, texts!("taskbar left")), (Spot::Centre, texts!("taskbar center")), (Spot::Right, texts!("taskbar right"))];

    pub fn word(self) -> &'static str {
        match self {
            Spot::Unchosen => "",
            Spot::Left => "left",
            Spot::Centre => "centre",
            Spot::Right => "right",
        }
    }

    pub fn from_word(word: &str) -> Spot {
        match word.trim() {
            "centre" => Spot::Centre,
            "right" => Spot::Right,
            "left" => Spot::Left,
            _ => Spot::Unchosen,
        }
    }
}

#[cfg(test)]
pub fn gaps(taken: &[(i32, i32)], tray: i32) -> Vec<Gap> {
    gaps_with_start(taken, tray, None)
}

/// The free room on the taskbar between what is on it, up to the tray. `start` is where the Start button begins.
pub fn gaps_with_start(taken: &[(i32, i32)], tray: i32, start: Option<i32>) -> Vec<Gap> {
    let mut taken: Vec<_> = taken.iter().copied().filter(|t| t.0 < tray && t.1 > t.0).collect();
    taken.sort_unstable();
    let mut found = Vec::new();
    let mut free_from = 0;
    for (from, to) in taken {
        if from > free_from {
            found.push(Gap { from: free_from, to: from, beside_tray: false, before_start: start == Some(from) });
        }
        free_from = free_from.max(to);
    }
    if tray > free_from {
        found.push(Gap { from: free_from, to: tray, beside_tray: true, before_start: false });
    }
    found
}

/// Whether something found on the taskbar takes room there. The meters' own window and hover notes do not: counting
/// them made the meters move away from their own note each time the mouse rested on them, and back once it had gone.
/// Nor does anything that is not on the bar itself, such as a note or menu that opens above it, or anything as wide as
/// most of the bar. Rectangles are left, top, right, bottom, on the screen.
pub fn blocks(item: (i32, i32, i32, i32), bar: (i32, i32, i32, i32), mine: bool) -> bool {
    let wide = bar.2 - bar.0;
    let (from, to) = (item.0 - bar.0, item.2 - bar.0);
    let on_bar = item.1 < bar.3 && item.3 > bar.1;
    !mine && on_bar && to > from && to - from <= wide * 9 / 10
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
    /// Where the tile of this meter's computer starts, for the first of its meters, when the meters are tiled.
    pub tile: Option<i32>,
    /// For a mini bar, the left edge of its computer's block (MINI_BLOCK wide).
    pub block: Option<i32>,
}

/// The room at each side of a meter's computer.
fn pad(want: Want, m: usize) -> i32 {
    if want.is_mini(m) { MINI_PAD } else { TILE_PAD }
}

/// Every shown meter's place. The painter, the hover notes and the width all come from here.
pub fn cells(layout: Layout, want: Want) -> Vec<Cell> {
    let mut found = Vec::new();
    let mut x = MARGIN;
    let mut before: Option<usize> = None;
    let tiled = want.tiled();
    for m in want.modules.shown() {
        let mut divider = None;
        let mut tile = None;
        if tiled && before.is_none_or(|b| computer(b) != computer(m)) {
            if let Some(b) = before {
                x += pad(want, b) + TILE_GAP;
            }
            // Mini bars have their name under them, so their tile has no column for it.
            tile = Some(x);
            x += pad(want, m) + if want.is_mini(m) { 0 } else { LABEL + LABEL_GAP };
        } else if let Some(b) = before {
            if computer(b) != computer(m) {
                divider = Some(x + GROUP_GAP / 2);
                x += GROUP_GAP;
            } else {
                x += GAP;
            }
        }
        if want.is_mini(m) {
            // The bars sit in the middle of the block, which begins with the computer's first bar.
            let (block, at) = match (before, found.last()) {
                (Some(b), Some(Cell { block: Some(block), graph, .. })) if computer(b) == computer(m) => (*block, graph + MINI_GAP),
                _ => (x, x + (MINI_BLOCK - mini_width(want, computer(m))) / 2),
            };
            let wide = if kind(m) == NET { MINI_NET } else { MINI_BAR };
            found.push(Cell { meter: m, text: at, text_width: wide, graph: at + wide, graph_width: 0, divider, tile, block: Some(block) });
            x = block + MINI_BLOCK;
            before = Some(m);
            continue;
        }
        let cell = match layout {
            Layout::Full(graph) if want.graph_of(layout, m) => {
                let text_width = want.text(m);
                Cell { meter: m, text: x, text_width, graph: x + text_width + GRAPH_GAP, graph_width: graph, divider, tile, block: None }
            }
            _ => Cell { meter: m, text: x, text_width: compact_of(m), graph: x + compact_of(m), graph_width: 0, divider, tile, block: None },
        };
        x = cell.graph + cell.graph_width;
        found.push(cell);
        before = Some(m);
    }
    found
}

/// How wide a computer's bars are together.
fn mini_width(want: Want, whose: usize) -> i32 {
    let bars = want.modules.shown().filter(|m| computer(*m) == whose).map(|m| if kind(m) == NET { MINI_NET } else { MINI_BAR });
    bars.map(|w| w + MINI_GAP).sum::<i32>() - MINI_GAP
}

/// Where a cell's room ends: its graph, or for mini bars their whole block.
pub fn end_of(c: &Cell) -> i32 {
    c.block.map_or(c.graph + c.graph_width, |b| b + MINI_BLOCK)
}

pub fn width(layout: Layout, want: Want) -> i32 {
    if layout == Layout::Hidden {
        return 0;
    }
    let room = |c: &Cell| end_of(c) + if want.tiled() { pad(want, c.meter) } else { 0 };
    cells(layout, want).last().map_or(0, room) + MARGIN
}

/// Each computer's tile when the meters are tiled: whose it is (0 for this computer, k + 1 for other computer k) and
/// its left and right edges, in pixels at 100%.
pub fn tiles(layout: Layout, want: Want) -> Vec<(usize, i32, i32)> {
    if !want.tiled() || layout == Layout::Hidden {
        return Vec::new();
    }
    let mut found: Vec<(usize, i32, i32)> = Vec::new();
    for c in cells(layout, want) {
        if let Some(from) = c.tile {
            found.push((computer(c.meter), from, from));
        }
        if let Some(last) = found.last_mut() {
            last.2 = end_of(&c) + pad(want, c.meter);
        }
    }
    found
}

/// The layout that fits the room, and which meters take the short form in it. The computers marked "small" never have
/// graphs. When graphs do not all fit, this computer's own
/// meters lose theirs next, then the rest.
fn choose(room: i32, height: i32, want: Want) -> (Layout, u128, usize) {
    let shown = want.modules.0;
    // Mini bars are as wide in any layout, so they count with those that have no graphs.
    let small = (want.small | want.mini) & shown;
    let own = shown & Modules::ALL.0 & !want.mini;
    if want.graphs && height >= FULL_HEIGHT {
        let mut tried = Vec::new();
        for short in [small, small | own] {
            if tried.contains(&short) {
                continue;
            }
            tried.push(short);
            let w = Want { short, ..want };
            let count = (shown & !short).count_ones() as i32;
            if count == 0 {
                break;
            }
            let graph = (room - RESERVE - width(Layout::Full(0), w)) / count;
            let graph = graph - graph.rem_euclid(GRAPH_STEP);
            if graph >= GRAPH_LEAST {
                return (Layout::Full(graph.min(GRAPH_MOST)), short, tried.len() - 1);
            }
        }
    }
    let plain = Want { short: 0, ..want };
    if room >= width(Layout::Compact, plain) && height >= COMPACT_HEIGHT {
        (Layout::Compact, 0, 3)
    } else {
        (Layout::Hidden, 0, 4)
    }
}

fn best(gaps: &[Gap], height: i32, want: Want) -> Option<(&Gap, (Layout, u128, usize))> {
    gaps.iter().map(|g| (g, choose(g.to - g.from, height, want))).filter(|o| o.1 .2 < 4).min_by_key(|o| o.1 .2)
}

/// Where the meters go, how, and which of them are short. The gap with the most graphs wins; among equals, the first.
pub fn place(gaps: &[Gap], height: i32, want: Want) -> (i32, Layout, u128) {
    match best(gaps, height, want) {
        Some((gap, (layout, short, _))) => {
            let x = if gap.beside_tray { gap.to - width(layout, Want { short, ..want }) } else { gap.from };
            (x, layout, short)
        }
        None => (0, Layout::Hidden, 0),
    }
}

/// Places the meters asked for. If they fit nowhere, they are tried without their named tiles, then the computers
/// marked "small" are left off, then the others one at a time from the last listed, so that saving addresses never
/// hides the whole bar; those left off are still in the panel. A computer is never left off for the sake of its tile.
/// Gives the meters as they are shown.
#[cfg(test)]
pub fn place_some(gaps: &[Gap], height: i32, want: Want) -> (i32, Layout, Want) {
    place_some_at(gaps, height, want, Spot::Unchosen, 0)
}

/// Places the meters at the chosen spot if they fit there, else where `place` puts them. `middle` is the taskbar's.
pub fn place_at(gaps: &[Gap], height: i32, want: Want, spot: Spot, middle: i32) -> (i32, Layout, u128) {
    let wide = |layout, short| width(layout, Want { short, ..want });
    let fits = |g: &Gap| Some(choose(g.to - g.from, height, want)).filter(|o| o.2 < 4);
    let ending = |g: Option<&Gap>| g.and_then(|g| fits(g).map(|(layout, short, _)| (g.to - wide(layout, short), layout, short)));
    let found = match spot {
        Spot::Unchosen => None,
        Spot::Left => best(gaps, height, want).map(|(g, (layout, short, _))| (g.from, layout, short)),
        Spot::Centre => ending(gaps.iter().find(|g| g.before_start)).or_else(|| {
            best(gaps, height, want).map(|(g, (layout, short, _))| {
                let w = wide(layout, short);
                (crate::within(middle - w / 2, g.from, g.to - w), layout, short)
            })
        }),
        Spot::Right => ending(gaps.iter().find(|g| g.beside_tray)),
    };
    found.unwrap_or_else(|| place(gaps, height, want))
}

/// As place_some, at the chosen spot.
pub fn place_some_at(gaps: &[Gap], height: i32, want: Want, spot: Spot, middle: i32) -> (i32, Layout, Want) {
    let all = want.modules.0;
    let own = all & Modules::ALL.0;
    // This computer's meters stay when "small" ones are left off: only other computers make room.
    let big = all & (!want.small | own);
    let theirs = |k: usize| big & (0b1111 << (OWN + 4 * k));
    let listed: Vec<usize> = (0..crate::pack::OTHERS).filter(|k| theirs(*k) != 0).collect();
    let mut sets = vec![all, big];
    for keep in (0..listed.len()).rev() {
        sets.push(own | listed[..keep].iter().fold(0, |bits, k| bits | theirs(*k)));
    }
    let mut tries: Vec<(u128, bool)> = Vec::new();
    for modules in sets {
        for named in [want.named, false] {
            if modules != 0 && !tries.contains(&(modules, named)) {
                tries.push((modules, named));
            }
        }
    }
    for (modules, named) in tries {
        let w = Want { named, ..want.with(Modules(modules)) };
        let (x, layout, short) = place_at(gaps, height, w, spot, middle);
        if layout != Layout::Hidden {
            return (x, layout, Want { short, ..w });
        }
    }
    (0, Layout::Hidden, Want { short: 0, ..want })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `clamp` ends the program when its two bounds cross. So it is only for bounds that are written in the source; one that
    /// is worked out, such as from a screen, goes to `within`.
    #[test]
    fn no_bound_that_is_worked_out_ends_the_program() {
        assert_eq!([(5, 0, 9), (-5, 0, 9), (50, 0, 9), (5, 9, 0), (50, 9, 0)].map(|(n, low, high)| crate::within(n, low, high)), [5, 0, 9, 9, 9]);
        assert!(crate::within(f64::NAN, 0.0, 1.0).is_nan() && crate::within(0.5, f64::NAN, f64::NAN) == 0.5);
        let written = |bound: &str| {
            let plain = ["crate::pack::", "as f64", "as i64", "as isize", "u16::MAX", "f32", "f64"].iter().fold(bound.to_string(), |b, known| b.replace(known, ""));
            !plain.contains(|c: char| c.is_lowercase())
        };
        assert!(written("0.0, u16::MAX as f64") && written("0, (OTHERS - SLOTS) as isize") && !written("0, most") && !written("half, w - half"));
        let (mut folders, mut seen) = (vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")], 0);
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (at, call) in text.match_indices(concat!(".cla", "mp(")) {
                        let mut deep = 1;
                        let bounds: String = text[at + call.len()..].chars().take_while(|c| { deep += (*c == '(') as i32 - (*c == ')') as i32; deep > 0 }).collect();
                        assert!(written(&bounds), "{}: {bounds}", path.display());
                        seen += 1;
                    }
                }
            }
        }
        assert!(seen > 30, "{seen}");
    }

    /// This computer marked "small" never leaves the taskbar while other computers stay on it.
    #[test]
    fn this_computer_small_stays_on_the_taskbar() {
        let others = crate::remote::bits(0) | crate::remote::bits(1);
        for room in (100..2000).step_by(2) {
            let free = gaps(&[(0, 410)], 410 + room);
            let want = Want { modules: Modules(0b1111 | others), warm: 0, graphs: true, tall: true, small: 0b1111, short: 0, mini: 0, named: true };
            let (_, layout, shown) = place_some(&free, 48, want);
            if layout != Layout::Hidden {
                assert_ne!(shown.modules.0 & 0b1111, 0, "room {room}: others shown, this computer left off");
            }
        }
    }

    /// "small" means without graphs, even with room to spare.
    #[test]
    fn small_never_has_graphs() {
        let free = gaps(&[(0, 410)], 410 + 1200);
        let want = Want { modules: Modules(0b1111), warm: 0, graphs: true, tall: true, small: 0b1111, short: 0, mini: 0, named: true };
        let (_, layout, shown) = place_some(&free, 48, want);
        assert!(layout == Layout::Compact || shown.short & 0b1111 == 0b1111, "{layout:?} {:#b}", shown.short);
        let mixed = Want { modules: Modules(0b1111 | crate::remote::bits(0)), small: crate::remote::bits(0), ..want };
        let (_, layout, shown) = place_some(&free, 48, mixed);
        assert!(matches!(layout, Layout::Full(_)));
        assert_eq!(shown.short, crate::remote::bits(0) & shown.modules.0);
    }

    /// The meters at the left, in the centre, or at the right just before the clock, with the taskbar's icons in the
    /// centre or on the left; where the chosen place has no room, where they would go anyway.
    #[test]
    fn the_meters_go_where_settings_say() {
        let four = Want::of(Modules::ALL);
        let at = |gaps: &[Gap], spot| {
            let (x, layout, want) = place_some_at(gaps, 48, four, spot, 960);
            (x, x + width(layout, want))
        };
        // Icons in the centre: Start at 735, the tray at 1650.
        let centred = gaps_with_start(&[(735, 1185)], 1650, Some(735));
        assert_eq!(at(&centred, Spot::Left).0, 0);
        assert_eq!(at(&centred, Spot::Unchosen).0, 0);
        assert_eq!(at(&centred, Spot::Centre).1, 735);
        assert_eq!(at(&centred, Spot::Right).1, 1650);
        // Icons on the left: after them, in the middle of the taskbar, and by the clock,
        // where they also are until a place is chosen.
        let left = gaps_with_start(&[(0, 55), (55, 407)], 1642, Some(0));
        assert_eq!(at(&left, Spot::Left).0, 407);
        let (from, to) = at(&left, Spot::Centre);
        assert!((from + to - 1920).abs() <= 1, "{from}..{to}");
        assert_eq!(at(&left, Spot::Right).1, 1642);
        assert_eq!(at(&left, Spot::Unchosen).1, 1642);
        // So many icons that they reach past where the middle would begin: as near it as they allow.
        let many = gaps_with_start(&[(0, 900)], 1642, Some(0));
        assert_eq!(at(&many, Spot::Centre).0, 900);
        // No room by the clock: right goes where there is some.
        let full = gaps_with_start(&[(735, 1640)], 1650, Some(735));
        assert_eq!(at(&full, Spot::Right).0, 0);
        for (spot, _) in Spot::ALL {
            assert_eq!(Spot::from_word(spot.word()), spot);
        }
        assert_eq!(Spot::from_word(""), Spot::Unchosen);
    }

    /// With sixteen computers on the taskbar, those that do not fit are left off one at a time from the last listed,
    /// so the room keeps as many as it can hold, in the order they are listed, and this computer's own always.
    #[test]
    fn sixteen_computers_give_way_one_at_a_time() {
        let all = (0..crate::pack::OTHERS).fold(0b1111u128, |m, k| m | crate::remote::bits(k));
        let mut counts = Vec::new();
        for room in [300, 700, 1000, 1400, 2000, 4000, 9000] {
            let free = gaps(&[(0, 410)], 410 + room);
            let want = Want { modules: Modules(all), warm: 0, graphs: true, tall: true, small: 0, short: 0, mini: 0, named: true };
            let (_, layout, shown) = place_some(&free, 48, want);
            assert_ne!(layout, Layout::Hidden, "room {room}");
            assert_eq!(shown.modules.0 & 0b1111, 0b1111);
            let listed: Vec<bool> = (0..crate::pack::OTHERS).map(|k| shown.modules.0 & crate::remote::bits(k) != 0).collect();
            // Only a run from the first: never a later computer without an earlier one.
            assert!(listed.windows(2).all(|w| w[0] || !w[1]), "room {room}: {listed:?}");
            counts.push(listed.iter().filter(|s| **s).count());
        }
        assert!(counts.windows(2).all(|w| w[0] <= w[1]), "{counts:?}");
        assert!(counts[0] < 2 && *counts.last().unwrap() > 4, "{counts:?}");
    }

    /// A computer is never left off for the sake of its tile. Where the tiled meters do not fit, the same
    /// computers are shown untiled, as before the tiles.
    #[test]
    fn a_computer_is_not_left_off_for_its_tile() {
        let modules = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0));
        let warm = 1 << CPU | 1 << GPU | 1 << 4 | 1 << 6;
        for room in 300..900 {
            let free = gaps(&[(0, 410)], 410 + room);
            let want = Want { modules, warm, graphs: true, tall: true, small: 0, short: 0, mini: 0, named: true };
            let (_, tiled_layout, tiled) = place_some(&free, 48, want);
            let (_, plain_layout, plain) = place_some(&free, 48, Want { named: false, ..want });
            let shows = |w: Want, l: Layout| l != Layout::Hidden && w.modules.0 & crate::remote::bits(0) != 0;
            assert!(!shows(plain, plain_layout) || shows(tiled, tiled_layout), "room {room}");
        }
    }

    /// Several computers on the taskbar are told apart. Each computer's meters sit inside its own
    /// tile, after its name; tiles do not touch; this computer alone has no tile and the same width as before.
    #[test]
    fn each_computer_sits_on_its_own_named_tile() {
        let three = Modules(0b1111 | crate::remote::bits(0) | crate::remote::bits(1));
        for layout in [Layout::Full(28), Layout::Compact] {
            let want = Want { named: true, ..Want::of(three) };
            let t = tiles(layout, want);
            assert_eq!(t.iter().map(|t| t.0).collect::<Vec<_>>(), [0, 1, 2]);
            for pair in t.windows(2) {
                assert_eq!(pair[1].1 - pair[0].2, TILE_GAP, "{t:?}");
            }
            for c in cells(layout, want) {
                let (_, from, to) = t.iter().find(|t| t.0 == computer(c.meter)).copied().unwrap();
                assert!(c.text >= from + TILE_PAD + LABEL + LABEL_GAP && c.graph + c.graph_width + TILE_PAD <= to, "{c:?} in {from}..{to}");
                assert_eq!(c.divider, None);
            }
            assert_eq!(width(layout, want), t.last().unwrap().2 + MARGIN);
            let plain = Want { named: false, ..Want::of(three) };
            assert!(tiles(layout, plain).is_empty() && cells(layout, plain).iter().filter(|c| c.divider.is_some()).count() == 2);
            let alone = Want { named: true, ..Want::of(Modules::ALL) };
            assert!(tiles(layout, alone).is_empty());
            assert_eq!(width(layout, alone), width(layout, Want::of(Modules::ALL)));
        }
    }

    /// Mini bars: each computer's block holds its bars and nothing overlaps, in any mix with the other forms; a block
    /// is far narrower than the short form, and mini bars show with graphs turned off and on a low taskbar too.
    #[test]
    fn mini_bars_sit_in_their_own_blocks() {
        use crate::remote::{bits, gpu_bit};
        let all = Modules(0b1111 | bits(0) | gpu_bit(0) | bits(1) | bits(2));
        for mini in [0b1111, bits(1), bits(0) | gpu_bit(0) | bits(1) | bits(2), all.0] {
            for graphs in [true, false] {
                let want = Want { mini, graphs, named: true, tall: true, ..Want::of(all) };
                for room in [500, 700, 1500] {
                    let (_, layout, shown) = place_some(&gaps(&[], room), 48, want);
                    let c = cells(layout, shown);
                    for pair in c.windows(2) {
                        assert!(end_of(&pair[0]).min(pair[0].graph + pair[0].graph_width) <= pair[1].text, "{pair:?}");
                        if computer(pair[0].meter) != computer(pair[1].meter) {
                            assert!(end_of(&pair[0]) <= pair[1].block.unwrap_or(pair[1].text));
                        }
                    }
                    for cell in c.iter().filter(|c| c.block.is_some()) {
                        let b = cell.block.unwrap();
                        assert!(cell.text >= b && cell.graph <= b + MINI_BLOCK && cell.graph_width == 0);
                    }
                    if layout != Layout::Hidden {
                        assert!(width(layout, shown) <= room);
                    }
                }
            }
        }
        let alone = Want { mini: 0b1111, ..Want::of(Modules::ALL) };
        assert_eq!(width(Layout::Compact, alone), MINI_BLOCK + 2 * MARGIN);
        assert_eq!(place(&gaps(&[APPS], TRAY), 32, alone).1, Layout::Compact);
        // Four computers as mini bars take less room than this one alone with graphs.
        let four = Want { mini: all.0, named: true, ..Want::of(all) };
        assert!(width(Layout::Compact, four) < width(Layout::Full(GRAPH_MOST), Want::of(Modules::ALL)));
    }

    const APPS: (i32, i32) = (627, 1293);
    const TRAY: i32 = 1610;

    fn at(taken: &[(i32, i32)], modules: Modules) -> (i32, Layout) {
        let (x, layout, _) = place(&gaps(taken, TRAY), 48, Want::of(modules));
        (x, layout)
    }

    const SEVEN: Modules = Modules(0b1011_1111);

    /// The slim layout's widths, as designed.
    #[test]
    fn the_slim_layout_is_as_wide_as_designed() {
        let warm = 1 << CPU | 1 << GPU | 1 << 4;
        let four = Want { warm, ..Want::of(Modules::ALL) };
        let seven = Want { warm, ..Want::of(SEVEN) };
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
        // On a standard taskbar the temperature has a line of its own, so the meters are as wide as without one.
        let tall = Want { tall: true, ..four };
        assert!(tall.tall == super::tall(48) && !super::tall(40));
        assert_eq!(width(Layout::Full(GRAPH_MOST), tall), width(Layout::Full(GRAPH_MOST), Want::of(Modules::ALL)));
        // A 40-pixel taskbar keeps its graphs now (the old layout needed 42).
        assert!(matches!(place(&gaps(&[APPS], TRAY), 40, four).1, Layout::Full(_)));
    }

    /// The meters' own hover note, or one above the bar, takes no room; app buttons still do.
    #[test]
    fn the_meters_own_note_and_anything_above_the_bar_take_no_room() {
        let bar = (0, 1032, 1920, 1080);
        assert!(blocks((363, 1032, 407, 1080), bar, false));
        assert!(!blocks((1000, 1040, 1200, 1070), bar, true));
        assert!(!blocks((1000, 990, 1200, 1028), bar, false));
        assert!(!blocks((0, 1032, 1900, 1080), bar, false));
        assert!(!blocks((500, 1032, 500, 1080), bar, false));
    }

    #[test]
    fn graphs_shrink_before_they_go() {
        let four = Want::of(Modules::ALL);
        let tight = width(Layout::Full(20), four) + RESERVE;
        assert_eq!(place(&gaps(&[], tight), 48, four).1, Layout::Full(20));
        let too_tight = width(Layout::Full(15), four) + RESERVE;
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
        assert_eq!((layout, shown.modules), (Layout::Compact, Modules::ALL));
        // Where the seven fit, they are all shown, and on a 1920-pixel taskbar now with their graphs.
        let wide = gaps(&[(0, 150), (735, 1185)], 1650);
        assert_eq!(place_some(&wide, 48, seven).2.modules, SEVEN);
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
                        let (x, layout, _) = place(&gaps(&taken, TRAY), height, modules);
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

    /// Left-aligned icons with another computer's meters, where the graphs stretch to fit: a button that opens before
    /// the next look lands in the room kept free, and the clock's few pixels do not move the meters.
    #[test]
    fn stretched_graphs_leave_room_for_a_new_button_and_hold_still() {
        let eight = Want::of(Modules(0xff));
        for apps_end in (300..900).step_by(3) {
            let before = [(0, 45), (48, apps_end)];
            let (x, layout, _) = place(&gaps(&before, TRAY), 48, eight);
            if layout == Layout::Hidden {
                continue;
            }
            // One more button, 44 pixels, opens at the end of the apps.
            assert!(apps_end + 44 <= x, "apps end {apps_end}: a new button would cover the meters at {x}");
            // The clock grows or shrinks by up to three pixels: the meters stay exactly where they are, unless that
            // crosses a step.
            let moved = (1..=3).filter(|d| place(&gaps(&before, TRAY - d), 48, eight).1 != layout).count();
            assert!(moved <= 1, "apps end {apps_end}");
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

    /// Four other computers: when graphs do not all fit, those marked "small" go short first, then this computer's
    /// own meters, then those marked "graphs"; when even the short form does not fit, the small ones are left off,
    /// then every other computer.
    #[test]
    fn small_computers_go_short_first_then_this_ones_then_the_rest() {
        use crate::remote::bits;
        let all = Modules(0b1111 | bits(0) | bits(1) | bits(2));
        let small = bits(1) | bits(2);
        let want = Want { small, ..Want::of(all) };
        let fit = |room: i32| place_some(&gaps(&[], room), 48, want);
        // With all the room there is, the small ones still have no graphs, nobody else goes short.
        let full = width(Layout::Full(GRAPH_MOST), want) + RESERVE;
        let (_, layout, w) = fit(full);
        assert_eq!((layout, w.short), (Layout::Full(GRAPH_MOST), small));
        let less = width(Layout::Full(GRAPH_MOST), Want { short: small, ..want }) + RESERVE;
        let (_, layout, w) = fit(less);
        assert_eq!((layout, w.short), (Layout::Full(GRAPH_MOST), small));
        let c = cells(layout, w);
        assert!(c.iter().all(|c| (c.graph_width == 0) == (small & 1 << c.meter != 0)));
        // Less again: this computer's go short too, and only the computer marked "graphs" keeps them.
        let least = width(Layout::Full(GRAPH_LEAST), Want { short: small | 0b1111, ..want }) + RESERVE;
        let (_, layout, w) = fit(least);
        assert_eq!((layout, w.short), (Layout::Full(GRAPH_LEAST), small | 0b1111));
        // Then all short, then without the small ones, then this computer's alone.
        assert_eq!(fit(width(Layout::Compact, want)).1, Layout::Compact);
        let (_, layout, w) = fit(width(Layout::Compact, want) - 1);
        assert!(layout != Layout::Hidden && w.modules == Modules(all.0 & !small), "{layout:?} {w:?}");
        let own_only = width(Layout::Compact, Want::of(Modules::ALL));
        assert_eq!(fit(own_only).2.modules, Modules::ALL);
        // Each computer's meters are set apart by a line.
        let c = cells(Layout::Compact, want);
        assert_eq!(c.iter().filter(|c| c.divider.is_some()).count(), 3);
    }

    /// Twenty meters never cover anything either, whatever is short.
    #[test]
    fn many_computers_never_cover_anything() {
        use crate::remote::bits;
        let all = Modules(0b1111 | bits(0) | bits(1) | bits(2) | bits(3));
        for small in [0, bits(1), bits(0) | bits(3)] {
            let want = Want { small, ..Want::of(all) };
            for start in (0..1600).step_by(37) {
                let taken = [(0, 48), (start.max(48), (start + 400).min(1600))];
                let (x, layout, w) = place_some(&gaps(&taken, TRAY), 48, want);
                if layout != Layout::Hidden {
                    let end = x + width(layout, w);
                    assert!(x >= 0 && end <= TRAY);
                    assert!(taken.iter().all(|t| t.1 <= t.0 || end <= t.0 || x >= t.1));
                }
            }
        }
    }
}
