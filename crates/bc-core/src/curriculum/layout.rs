//! Columns and order of the prerequisite graph.
//!
//! A course sits one column after its deepest prerequisite. Inside a column the cards are
//! ordered to cross as few arrows as possible. An arrow that skips columns gets a waypoint in
//! every column it passes, so the ordering sees the whole arrow and not only its two ends,
//! and the interface can run the arrow between the cards instead of over them.

/// Down-and-up passes over the columns. The best order seen is kept, so more passes never hurt.
const SWEEPS: usize = 24;
/// Passes of neighbour swaps after the sweeps. A pass that improves nothing ends them early.
const MAX_SWAP_PASSES: usize = 20;

/// What the layout needs to know about the graph, with courses as indices.
pub(super) struct Links<'a> {
    /// Only used to break ties, so the same plan always gives the same drawing.
    pub names: Vec<&'a str>,
    /// Each (prerequisite, course) pair once.
    pub pairs: Vec<(usize, usize)>,
    /// Courses of another plan. They have no semester of their own in this one.
    pub external: Vec<bool>,
}

pub(super) struct Arrangement {
    /// Column of each course.
    pub layer: Vec<u32>,
    /// Slot of each course in its column, from the top. Cards and waypoints share the
    /// numbering, so a column with a long arrow passing through has a gap for it.
    pub order: Vec<u32>,
    /// For each pair, the slot its arrow takes in every column strictly between its two
    /// ends. Empty for neighbouring columns and for an arrow that closes a cycle.
    pub routes: Vec<Vec<u32>>,
    pub layers: u32,
}

/// Columns first (longest chain of prerequisites, then external courses moved next to the
/// course that needs them), then the order inside each column, then the slot of every card
/// and waypoint, which is what the interface draws from.
pub(super) fn arrange(links: &Links) -> Arrangement {
    let count = links.names.len();
    let (preds, succs) = neighbours(count, &links.pairs);

    let mut layer = longest_chain_layers(&preds);
    move_external_next_to_their_course(&mut layer, &succs, &links.external);
    let layers = layer.iter().max().map_or(0, |deepest| deepest + 1);

    let slots = Slots::new(count, &links.pairs, &layer);
    let linked = |v: &usize| !preds[*v].is_empty() || !succs[*v].is_empty();
    let mut rows = starting_rows(&slots, layers, links, linked);
    reduce_crossings(&mut rows, &slots);

    // Courses without arrows take no part in the ordering: they go after the rest.
    let mut alone: Vec<usize> = (0..count).filter(|v| !linked(v)).collect();
    alone.sort_by_key(|v| links.names[*v]);
    if let Some(first) = rows.first_mut() {
        first.extend(alone);
    }

    let position = positions(&rows, slots.column.len());
    let slot_of = |slot: &usize| to_u32(position[*slot]);
    Arrangement {
        order: (0..count).map(|card| slot_of(&card)).collect(),
        routes: slots
            .lanes
            .iter()
            .map(|lane| lane.iter().map(slot_of).collect())
            .collect(),
        layer: layer.into_iter().map(to_u32).collect(),
        layers: to_u32(layers),
    }
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).expect("a plan has far fewer courses than u32::MAX")
}

fn neighbours(count: usize, pairs: &[(usize, usize)]) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut preds = vec![Vec::new(); count];
    let mut succs = vec![Vec::new(); count];
    for &(from, to) in pairs {
        preds[to].push(from);
        succs[from].push(to);
    }
    (preds, succs)
}

/// Column = length of the longest chain of prerequisites that ends at the course.
fn longest_chain_layers(preds: &[Vec<usize>]) -> Vec<usize> {
    let mut layer = vec![None; preds.len()];
    let mut on_stack = vec![false; preds.len()];
    for v in 0..preds.len() {
        chain_length(v, preds, &mut layer, &mut on_stack);
    }
    layer.into_iter().map(|l| l.unwrap_or(0)).collect()
}

fn chain_length(
    v: usize,
    preds: &[Vec<usize>],
    layer: &mut [Option<usize>],
    on_stack: &mut [bool],
) -> usize {
    if let Some(known) = layer[v] {
        return known;
    }
    on_stack[v] = true;
    let mut longest = 0;
    for &p in &preds[v] {
        // The SIA occasionally lists mutual corequisites: a course already being measured
        // closes a cycle, and following it would never end.
        if on_stack[p] {
            continue;
        }
        longest = longest.max(chain_length(p, preds, layer, on_stack) + 1);
    }
    on_stack[v] = false;
    layer[v] = Some(longest);
    longest
}

/// The longest chain leaves every external course in the first column, far from the course
/// that lists it: the column grows several times taller than the rest and its arrows cross
/// the whole drawing. Courses of the plan stay put, because their column is the earliest
/// semester they can be taken in.
fn move_external_next_to_their_course(
    layer: &mut [usize],
    succs: &[Vec<usize>],
    external: &[bool],
) {
    for v in 0..layer.len() {
        if !external[v] {
            continue;
        }
        if let Some(first_use) = succs[v].iter().map(|s| layer[*s]).min() {
            layer[v] = first_use.saturating_sub(1);
        }
    }
}

/// The cards and waypoints of the drawing. Slots `0..cards` are the courses, in the order
/// they were given; the rest are waypoints of arrows that skip columns.
struct Slots {
    cards: usize,
    column: Vec<usize>,
    /// Slots of the previous column this one is joined to.
    up: Vec<Vec<usize>>,
    /// Slots of the next column this one is joined to.
    down: Vec<Vec<usize>>,
    /// Waypoints of each pair, from the first column it skips to the last.
    lanes: Vec<Vec<usize>>,
}

impl Slots {
    fn new(cards: usize, pairs: &[(usize, usize)], layer: &[usize]) -> Self {
        let mut slots = Slots {
            cards,
            column: layer.to_vec(),
            up: vec![Vec::new(); cards],
            down: vec![Vec::new(); cards],
            lanes: Vec::with_capacity(pairs.len()),
        };
        for &(from, to) in pairs {
            // An arrow that does not go forward closes a cycle. The interface draws it
            // around the cards, so it takes no part in the ordering and has no waypoints.
            let lane = if layer[to] > layer[from] {
                slots.thread(from, to)
            } else {
                Vec::new()
            };
            slots.lanes.push(lane);
        }
        slots
    }

    /// Join `from` to `to` through one waypoint in each column between them, and return
    /// those waypoints.
    fn thread(&mut self, from: usize, to: usize) -> Vec<usize> {
        let mut lane = Vec::new();
        let mut previous = from;
        for column in self.column[from] + 1..self.column[to] {
            let waypoint = self.column.len();
            self.column.push(column);
            self.up.push(Vec::new());
            self.down.push(Vec::new());
            self.join(previous, waypoint);
            lane.push(waypoint);
            previous = waypoint;
        }
        self.join(previous, to);
        lane
    }

    fn join(&mut self, upper: usize, lower: usize) {
        self.down[upper].push(lower);
        self.up[lower].push(upper);
    }
}

/// Cards by name, then the waypoints: any fixed start works, the sweeps do the rest.
fn starting_rows(
    slots: &Slots,
    layers: usize,
    links: &Links,
    linked: impl Fn(&usize) -> bool,
) -> Vec<Vec<usize>> {
    let mut cards: Vec<usize> = (0..slots.cards).filter(&linked).collect();
    cards.sort_by_key(|v| links.names[*v]);
    let waypoints = slots.cards..slots.column.len();

    let mut rows = vec![Vec::new(); layers];
    for slot in cards.into_iter().chain(waypoints) {
        rows[slots.column[slot]].push(slot);
    }
    rows
}

#[derive(Clone, Copy)]
enum Direction {
    /// Order each column by the one before it.
    Down,
    /// Order each column by the one after it.
    Up,
}

/// Sweep down and up, ordering each column by where its neighbours are, and keep the order
/// with the fewest crossings. Then swap neighbours while that removes crossings.
fn reduce_crossings(rows: &mut Vec<Vec<usize>>, slots: &Slots) {
    let mut position = positions(rows, slots.column.len());
    let mut best = (crossings(rows, slots, &position), rows.clone());

    for sweep in 0..SWEEPS {
        let direction = if sweep % 2 == 0 {
            Direction::Down
        } else {
            Direction::Up
        };
        sweep_columns(rows, slots, &mut position, direction);
        let found = crossings(rows, slots, &position);
        if found < best.0 {
            best = (found, rows.clone());
        }
    }

    *rows = best.1;
    position = positions(rows, slots.column.len());
    swap_neighbours_while_it_helps(rows, slots, &mut position);
}

fn positions(rows: &[Vec<usize>], slots: usize) -> Vec<usize> {
    let mut position = vec![0; slots];
    for row in rows {
        place(row, &mut position);
    }
    position
}

fn place(row: &[usize], position: &mut [usize]) {
    for (i, slot) in row.iter().enumerate() {
        position[*slot] = i;
    }
}

fn sweep_columns(
    rows: &mut [Vec<usize>],
    slots: &Slots,
    position: &mut [usize],
    direction: Direction,
) {
    let columns: Vec<usize> = match direction {
        Direction::Down => (1..rows.len()).collect(),
        Direction::Up => (0..rows.len().saturating_sub(1)).rev().collect(),
    };
    let fixed = match direction {
        Direction::Down => &slots.up,
        Direction::Up => &slots.down,
    };
    for column in columns {
        let mut keyed: Vec<(f64, usize)> = rows[column]
            .iter()
            .map(|slot| (middle_of(&fixed[*slot], position, *slot), *slot))
            .collect();
        // The sort is stable: slots with the same key keep the order they had.
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows[column] = keyed.into_iter().map(|(_, slot)| slot).collect();
        place(&rows[column], position);
    }
}

/// Average position of the neighbours, or the slot's own when it has none on that side.
fn middle_of(neighbours: &[usize], position: &[usize], slot: usize) -> f64 {
    if neighbours.is_empty() {
        return position[slot] as f64;
    }
    let sum: usize = neighbours.iter().map(|n| position[*n]).sum();
    sum as f64 / neighbours.len() as f64
}

/// Crossings between every pair of neighbouring columns.
fn crossings(rows: &[Vec<usize>], slots: &Slots, position: &[usize]) -> usize {
    rows.iter()
        .map(|row| {
            // Read the lines of a column from top to bottom: two of them cross when the
            // one that starts higher ends lower.
            let mut ends: Vec<usize> = Vec::new();
            for slot in row {
                let mut below: Vec<usize> =
                    slots.down[*slot].iter().map(|d| position[*d]).collect();
                below.sort_unstable();
                ends.extend(below);
            }
            inversions(&ends)
        })
        .sum()
}

/// Pairs that are out of order. Columns hold a few dozen lines, so comparing every pair is
/// cheaper than anything smarter.
fn inversions(values: &[usize]) -> usize {
    let mut count = 0;
    for (i, earlier) in values.iter().enumerate() {
        count += values[i + 1..]
            .iter()
            .filter(|later| *later < earlier)
            .count();
    }
    count
}

fn swap_neighbours_while_it_helps(rows: &mut [Vec<usize>], slots: &Slots, position: &mut [usize]) {
    for _ in 0..MAX_SWAP_PASSES {
        let mut improved = false;
        for row in rows.iter_mut() {
            for i in 0..row.len().saturating_sub(1) {
                let (first, second) = (row[i], row[i + 1]);
                if crossings_between(second, first, slots, position)
                    < crossings_between(first, second, slots, position)
                {
                    row.swap(i, i + 1);
                    position.swap(first, second);
                    improved = true;
                }
            }
        }
        if !improved {
            return;
        }
    }
}

/// Crossings among the lines of two slots of the same column when `upper` is drawn above
/// `lower`. Swapping two neighbours changes no other crossing.
fn crossings_between(upper: usize, lower: usize, slots: &Slots, position: &[usize]) -> usize {
    [&slots.up, &slots.down]
        .into_iter()
        .map(|side| {
            side[upper]
                .iter()
                .flat_map(|a| side[lower].iter().map(move |b| (a, b)))
                .filter(|(a, b)| position[**a] > position[**b])
                .count()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Courses are named by their index, so "0" sorts before "1".
    fn arrange_pairs(count: usize, pairs: &[(usize, usize)], external: &[usize]) -> Arrangement {
        let names: Vec<String> = (0..count).map(|i| i.to_string()).collect();
        arrange(&Links {
            names: names.iter().map(String::as_str).collect(),
            pairs: pairs.to_vec(),
            external: (0..count).map(|i| external.contains(&i)).collect(),
        })
    }

    #[test]
    fn a_course_sits_one_column_after_its_deepest_prerequisite() {
        // 0 → 1 → 2, and 0 → 2 directly.
        let a = arrange_pairs(3, &[(0, 1), (1, 2), (0, 2)], &[]);
        assert_eq!(a.layer, vec![0, 1, 2]);
        assert_eq!(a.layers, 3);
    }

    #[test]
    fn an_external_course_sits_right_before_the_first_course_that_needs_it() {
        // 0 → 1 → 2 → 3 is the plan; 4 is external and is listed by 2 and by 3.
        let a = arrange_pairs(5, &[(0, 1), (1, 2), (2, 3), (4, 3), (4, 2)], &[4]);
        assert_eq!(a.layer[4], 1);
    }

    #[test]
    fn a_plan_course_without_prerequisites_stays_in_the_first_column() {
        // 4 belongs to the plan and is only needed by 3, three columns later.
        let a = arrange_pairs(5, &[(0, 1), (1, 2), (2, 3), (4, 3)], &[]);
        assert_eq!(a.layer[4], 0);
    }

    #[test]
    fn cards_are_reordered_so_two_arrows_do_not_cross() {
        // By name the columns read 0, 1 and 2, 3; the arrows 0 → 3 and 1 → 2 would cross.
        let a = arrange_pairs(4, &[(0, 3), (1, 2)], &[]);
        assert_eq!(a.order[0] < a.order[1], a.order[3] < a.order[2]);
    }

    #[test]
    fn a_long_arrow_gets_a_slot_in_every_column_it_skips() {
        // 0 → 1 → 2 → 3, and 0 → 3 over the two middle columns.
        let a = arrange_pairs(4, &[(0, 1), (1, 2), (2, 3), (0, 3)], &[]);
        let long = &a.routes[3];
        assert_eq!(long.len(), 2);
        // In each middle column the card and the arrow take the two slots, one each.
        let mut first = [a.order[1], long[0]];
        let mut second = [a.order[2], long[1]];
        first.sort_unstable();
        second.sort_unstable();
        assert_eq!((first, second), ([0, 1], [0, 1]));
    }

    #[test]
    fn an_arrow_between_neighbouring_columns_needs_no_slot() {
        let a = arrange_pairs(2, &[(0, 1)], &[]);
        assert_eq!(a.routes, vec![Vec::<u32>::new()]);
    }

    #[test]
    fn courses_without_arrows_go_last_in_the_first_column() {
        let a = arrange_pairs(4, &[(1, 2)], &[]);
        assert_eq!((a.layer[0], a.layer[3]), (0, 0));
        assert_eq!((a.order[1], a.order[0], a.order[3]), (0, 1, 2));
    }

    #[test]
    fn mutual_prerequisites_still_get_a_place() {
        let a = arrange_pairs(2, &[(0, 1), (1, 0)], &[]);
        assert_eq!(a.layers, 2);
        assert_ne!(a.layer[0], a.layer[1]);
        assert!(a.routes.iter().all(Vec::is_empty));
    }

    #[test]
    fn an_empty_plan_has_no_columns() {
        let a = arrange_pairs(0, &[], &[]);
        assert_eq!(a.layers, 0);
        assert!(a.layer.is_empty());
    }
}
