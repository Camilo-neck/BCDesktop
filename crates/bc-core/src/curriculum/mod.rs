//! Prerequisite graph of a study plan.
//!
//! The web version built a networkx graph and shipped pyvis-generated HTML (with
//! Tailwind from a CDN) into an iframe. Here the core returns plain nodes and
//! edges with a layered layout already computed, and the UI draws them.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::model::{Condition, CoursePrereqs, Typology};

mod layout;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeStatus {
    /// Passed according to the academic history.
    Approved,
    /// Not passed, and every blocking prerequisite is passed.
    Available,
    /// Some blocking prerequisite is still missing.
    Locked,
    /// Prerequisite that belongs to another plan (no data about it).
    External,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub code: String,
    pub name: String,
    pub credits: u8,
    pub typology: Typology,
    pub status: NodeStatus,
    /// Column, from the left.
    pub layer: u32,
    /// Slot in the column, from the top. Long arrows take slots too (see [`Edge::route`]).
    pub order: u32,
    pub conditions: Vec<Condition>,
    /// Codes of plan courses that list this one as a prerequisite.
    pub unlocks: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub condition: u32,
    /// True when the target needs every course of the condition.
    pub all: bool,
    /// Slot the arrow takes in each column strictly between its two courses, so it can be
    /// drawn between the cards. Empty when the columns are neighbours, and for the rare
    /// arrow that points backwards.
    pub route: Vec<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub courses: u32,
    pub approved: u32,
    pub available: u32,
    pub locked: u32,
    pub approved_credits: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub layers: u32,
    pub stats: Stats,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub hide_leveling: bool,
    pub hide_external: bool,
}

fn is_blocking(c: &Condition) -> bool {
    c.kind == "M"
}

fn satisfied(c: &Condition, passed: &HashSet<&str>) -> bool {
    c.courses
        .iter()
        .filter(|p| passed.contains(p.code.as_str()))
        .count()
        >= c.needed()
}

pub fn build(plan: &[CoursePrereqs], passed: &[String], opts: &Options) -> Graph {
    let passed: HashSet<&str> = passed.iter().map(String::as_str).collect();
    let courses: Vec<&CoursePrereqs> = plan
        .iter()
        .filter(|c| !(opts.hide_leveling && c.typology == Typology::Nivelacion))
        .collect();
    let in_plan: HashSet<&str> = courses.iter().map(|c| c.code.as_str()).collect();

    let mut nodes: Vec<Node> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut edges = Vec::new();

    for c in &courses {
        let status = if passed.contains(c.code.as_str()) {
            NodeStatus::Approved
        } else if c
            .conditions
            .iter()
            .filter(|k| is_blocking(k))
            .all(|k| satisfied(k, &passed))
        {
            NodeStatus::Available
        } else {
            NodeStatus::Locked
        };
        index.insert(c.code.clone(), nodes.len());
        nodes.push(Node {
            code: c.code.clone(),
            name: c.name.clone(),
            credits: c.credits,
            typology: c.typology,
            status,
            layer: 0,
            order: 0,
            conditions: c.conditions.clone(),
            unlocks: Vec::new(),
        });
    }

    for c in &courses {
        for cond in &c.conditions {
            for p in &cond.courses {
                let known = in_plan.contains(p.code.as_str());
                if !known && opts.hide_external {
                    continue;
                }
                if !known && !index.contains_key(&p.code) {
                    index.insert(p.code.clone(), nodes.len());
                    nodes.push(Node {
                        code: p.code.clone(),
                        name: p.name.clone(),
                        credits: 0,
                        typology: Typology::Other,
                        status: if passed.contains(p.code.as_str()) {
                            NodeStatus::Approved
                        } else {
                            NodeStatus::External
                        },
                        layer: 0,
                        order: 0,
                        conditions: Vec::new(),
                        unlocks: Vec::new(),
                    });
                }
                if p.code == c.code {
                    continue;
                }
                edges.push(Edge {
                    from: p.code.clone(),
                    to: c.code.clone(),
                    kind: cond.kind.clone(),
                    condition: cond.number,
                    all: cond.all,
                    route: Vec::new(),
                });
                let i = index[&p.code];
                if !nodes[i].unlocks.contains(&c.code) {
                    nodes[i].unlocks.push(c.code.clone());
                }
            }
        }
    }

    let layers = lay_out(&mut nodes, &mut edges, &index, courses.len());
    let plan_nodes = nodes.iter().filter(|n| n.status != NodeStatus::External);
    let mut stats = Stats::default();
    for n in plan_nodes {
        stats.courses += 1;
        match n.status {
            NodeStatus::Approved => {
                stats.approved += 1;
                stats.approved_credits += n.credits as u32;
            }
            NodeStatus::Available => stats.available += 1,
            NodeStatus::Locked => stats.locked += 1,
            NodeStatus::External => {}
        }
    }
    Graph {
        nodes,
        edges,
        layers,
        stats,
    }
}

/// Give every node its column and slot, and every arrow its route. The first `plan_courses`
/// nodes are the courses of the plan; the ones after them were only named as a prerequisite.
fn lay_out(
    nodes: &mut [Node],
    edges: &mut [Edge],
    index: &HashMap<String, usize>,
    plan_courses: usize,
) -> u32 {
    // A course can be listed in two conditions of the same course: both arrows share a route.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut pair_of_edge: Vec<usize> = Vec::with_capacity(edges.len());
    for e in edges.iter() {
        let pair = (index[&e.from], index[&e.to]);
        let known = pairs.iter().position(|p| *p == pair);
        pair_of_edge.push(known.unwrap_or(pairs.len()));
        if known.is_none() {
            pairs.push(pair);
        }
    }
    let arrangement = layout::arrange(&layout::Links {
        names: nodes.iter().map(|n| n.name.as_str()).collect(),
        pairs,
        external: (0..nodes.len()).map(|i| i >= plan_courses).collect(),
    });
    for (i, node) in nodes.iter_mut().enumerate() {
        node.layer = arrangement.layer[i];
        node.order = arrangement.order[i];
    }
    for (edge, pair) in edges.iter_mut().zip(pair_of_edge) {
        edge.route = arrangement.routes[pair].clone();
    }
    arrangement.layers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PrereqRef;

    fn c(code: &str, prereqs: &[&str]) -> CoursePrereqs {
        CoursePrereqs {
            code: code.into(),
            name: format!("Curso {code}"),
            credits: 3,
            typology: Typology::FundObligatoria,
            conditions: if prereqs.is_empty() {
                vec![]
            } else {
                vec![Condition {
                    number: 1,
                    kind: "M".into(),
                    all: true,
                    required: None,
                    courses: prereqs
                        .iter()
                        .map(|p| PrereqRef {
                            code: (*p).into(),
                            name: format!("Curso {p}"),
                        })
                        .collect(),
                }]
            },
        }
    }

    #[test]
    fn statuses_and_layers() {
        let plan = vec![c("A", &[]), c("B", &["A"]), c("C", &["B"]), c("D", &["X"])];
        let g = build(&plan, &["A".into()], &Options::default());
        let get = |code: &str| g.nodes.iter().find(|n| n.code == code).unwrap();
        assert_eq!(get("A").status, NodeStatus::Approved);
        assert_eq!(get("B").status, NodeStatus::Available);
        assert_eq!(get("C").status, NodeStatus::Locked);
        assert_eq!(get("X").status, NodeStatus::External);
        assert_eq!((get("A").layer, get("B").layer, get("C").layer), (0, 1, 2));
        assert_eq!(get("A").unlocks, vec!["B".to_string()]);
        assert_eq!(g.stats.courses, 4);

        let hidden = build(
            &plan,
            &[],
            &Options {
                hide_external: true,
                ..Default::default()
            },
        );
        assert!(hidden.nodes.iter().all(|n| n.code != "X"));
    }

    fn real_plan() -> Vec<CoursePrereqs> {
        serde_json::from_str(include_str!("../../tests/fixtures/plan_prereqs.json"))
            .expect("the saved plan is valid JSON")
    }

    fn with_external(shown: bool) -> Options {
        Options {
            hide_external: !shown,
            ..Default::default()
        }
    }

    /// A column and a slot in it.
    type Place = (u32, u32);

    /// The places an arrow goes through: its first card, one slot per column it skips, and
    /// its last card. An arrow that points backwards is drawn around the cards and has none.
    fn arrow_places(g: &Graph, e: &Edge) -> Vec<Place> {
        let card = |code: &str| {
            let n = g.nodes.iter().find(|n| n.code == code);
            n.map(|n| (n.layer, n.order))
                .expect("an arrow joins two cards")
        };
        let (from, to) = (card(&e.from), card(&e.to));
        if to.0 <= from.0 {
            return Vec::new();
        }
        let lanes = (from.0 + 1..).zip(e.route.iter().copied());
        std::iter::once(from)
            .chain(lanes)
            .chain(std::iter::once(to))
            .collect()
    }

    /// Stretches of arrow between two neighbouring columns cross when one starts above the
    /// other and ends below it.
    fn arrow_crossings(g: &Graph) -> usize {
        let mut stretches: Vec<(Place, Place)> = g
            .edges
            .iter()
            .flat_map(|e| {
                let places = arrow_places(g, e);
                let next = places.clone().into_iter().skip(1);
                places.into_iter().zip(next).collect::<Vec<_>>()
            })
            .collect();
        // Two conditions can ask for the same course: their arrows are drawn as one.
        stretches.sort_unstable();
        stretches.dedup();
        let cross = |a: &(Place, Place), b: &(Place, Place)| {
            a.0 .0 == b.0 .0 && (a.0 .1 < b.0 .1) != (a.1 .1 < b.1 .1) && a.0 != b.0 && a.1 != b.1
        };
        let mut crossings = 0;
        for (i, a) in stretches.iter().enumerate() {
            crossings += stretches[i + 1..].iter().filter(|b| cross(a, b)).count();
        }
        crossings
    }

    /// The ordering this one replaced, drawn with straight arrows, crossed 150 times on the
    /// saved plan and 1178 with the external courses shown. It now crosses 98 and 412; the
    /// limits leave room for ties broken differently, not for a worse ordering.
    const MAX_CROSSINGS_PLAN_ONLY: usize = 105;
    const MAX_CROSSINGS_WITH_EXTERNAL: usize = 440;
    /// External courses used to fill the first column with 46 cards.
    const MAX_CARDS_IN_A_COLUMN: usize = 25;

    #[test]
    fn the_real_plan_crosses_fewer_arrows() {
        let plan_only = build(&real_plan(), &[], &with_external(false));
        let everything = build(&real_plan(), &[], &with_external(true));
        assert!(arrow_crossings(&plan_only) <= MAX_CROSSINGS_PLAN_ONLY);
        assert!(arrow_crossings(&everything) <= MAX_CROSSINGS_WITH_EXTERNAL);
    }

    #[test]
    fn external_courses_do_not_pile_up_in_one_column() {
        let g = build(&real_plan(), &[], &with_external(true));
        let mut cards: HashMap<u32, usize> = HashMap::new();
        for n in &g.nodes {
            *cards.entry(n.layer).or_default() += 1;
        }
        assert!(cards.values().all(|count| *count <= MAX_CARDS_IN_A_COLUMN));
    }

    #[test]
    fn an_arrow_skips_columns_through_a_slot_no_card_uses() {
        for shown in [false, true] {
            assert_arrows_keep_clear_of_cards(&build(&real_plan(), &[], &with_external(shown)));
        }
    }

    fn assert_arrows_keep_clear_of_cards(g: &Graph) {
        let layer = |code: &str| g.nodes.iter().find(|n| n.code == code).map(|n| n.layer);
        let mut taken: HashSet<Place> = g.nodes.iter().map(|n| (n.layer, n.order)).collect();
        assert_eq!(taken.len(), g.nodes.len());
        assert!(g.nodes.iter().all(|n| n.layer < g.layers));

        for e in &g.edges {
            let (from, to) = (layer(&e.from).unwrap(), layer(&e.to).unwrap());
            assert_eq!(e.route.len() as u32, to - from - 1, "{} → {}", e.from, e.to);
            for lane in (from + 1..).zip(e.route.iter().copied()) {
                assert!(taken.insert(lane), "{} → {} shares {lane:?}", e.from, e.to);
            }
        }
    }

    #[test]
    fn the_same_plan_always_gives_the_same_drawing() {
        let drawing = || -> Vec<(String, u32, u32, Vec<Vec<u32>>)> {
            let g = build(&real_plan(), &[], &with_external(true));
            let route = |code: &str| -> Vec<Vec<u32>> {
                let arrows = g.edges.iter().filter(|e| e.from == code);
                arrows.map(|e| e.route.clone()).collect()
            };
            g.nodes
                .iter()
                .map(|n| (n.code.clone(), n.layer, n.order, route(&n.code)))
                .collect()
        };
        assert_eq!(drawing(), drawing());
    }

    #[test]
    fn survives_cycles() {
        let plan = vec![c("A", &["B"]), c("B", &["A"])];
        let g = build(&plan, &[], &Options::default());
        assert_eq!(g.nodes.len(), 2);
    }
}
