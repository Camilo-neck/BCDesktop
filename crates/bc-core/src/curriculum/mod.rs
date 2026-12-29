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
    pub layer: u32,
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
                });
                let i = index[&p.code];
                if !nodes[i].unlocks.contains(&c.code) {
                    nodes[i].unlocks.push(c.code.clone());
                }
            }
        }
    }

    let layers = lay_out(&mut nodes, &edges, &index, courses.len());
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

/// Give every node its column and its place in it. The first `plan_courses` nodes are the
/// courses of the plan; the ones after them were only named as a prerequisite.
fn lay_out(
    nodes: &mut [Node],
    edges: &[Edge],
    index: &HashMap<String, usize>,
    plan_courses: usize,
) -> u32 {
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for e in edges {
        let pair = (index[&e.from], index[&e.to]);
        // A course can be listed in two conditions of the same course: one arrow is enough.
        if !pairs.contains(&pair) {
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

    /// Where a card is drawn, in column and row units. Short columns are centered, as on screen.
    fn card_points(g: &Graph) -> HashMap<&str, (f64, f64)> {
        let mut tallest = 0;
        let mut height: HashMap<u32, u32> = HashMap::new();
        for n in &g.nodes {
            let h = height.entry(n.layer).or_default();
            *h = (*h).max(n.order + 1);
            tallest = tallest.max(*h);
        }
        g.nodes
            .iter()
            .map(|n| {
                let offset = f64::from(tallest - height[&n.layer]) / 2.0;
                let point = (f64::from(n.layer), f64::from(n.order) + offset);
                (n.code.as_str(), point)
            })
            .collect()
    }

    fn segments_cross(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> bool {
        let side = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
            (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0)
        };
        side(a.0, a.1, b.0) * side(a.0, a.1, b.1) < 0.0
            && side(b.0, b.1, a.0) * side(b.0, b.1, a.1) < 0.0
    }

    /// Pairs of arrows that cross when each one is drawn straight between its two cards.
    fn arrow_crossings(g: &Graph) -> usize {
        let at = card_points(g);
        let lines: Vec<_> = g
            .edges
            .iter()
            .map(|e| (at[e.from.as_str()], at[e.to.as_str()]))
            .collect();
        let mut crossings = 0;
        for (i, a) in lines.iter().enumerate() {
            crossings += lines[i + 1..]
                .iter()
                .filter(|b| segments_cross(*a, **b))
                .count();
        }
        crossings
    }

    /// The ordering this one replaced crossed 150 arrows on the saved plan, and 1178 with the
    /// external courses shown. It now crosses 100 and 529; the limits leave room for ties
    /// broken differently, not for a worse ordering.
    const MAX_CROSSINGS_PLAN_ONLY: usize = 110;
    const MAX_CROSSINGS_WITH_EXTERNAL: usize = 560;
    /// External courses used to fill the first column with 46 cards.
    const MAX_CARDS_IN_A_COLUMN: u32 = 25;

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
        let tallest = g.nodes.iter().map(|n| n.order + 1).max();
        assert!(tallest.is_some_and(|cards| cards <= MAX_CARDS_IN_A_COLUMN));
    }

    #[test]
    fn every_card_has_a_place_of_its_own() {
        let g = build(&real_plan(), &[], &with_external(true));
        let places: HashSet<(u32, u32)> = g.nodes.iter().map(|n| (n.layer, n.order)).collect();
        assert_eq!(places.len(), g.nodes.len());
        assert!(g.nodes.iter().all(|n| n.layer < g.layers));
    }

    #[test]
    fn the_same_plan_always_gives_the_same_drawing() {
        let places = || -> Vec<(String, u32, u32)> {
            build(&real_plan(), &[], &with_external(true))
                .nodes
                .into_iter()
                .map(|n| (n.code, n.layer, n.order))
                .collect()
        };
        assert_eq!(places(), places());
    }

    #[test]
    fn survives_cycles() {
        let plan = vec![c("A", &["B"]), c("B", &["A"])];
        let g = build(&plan, &[], &Options::default());
        assert_eq!(g.nodes.len(), 2);
    }
}
