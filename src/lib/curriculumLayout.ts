// Turns the columns and slots that `bc_core::curriculum` computes into pixels. Pure: no React
// and no DOM, so it can be tested once the frontend has a test runner.
import type { CurriculumGraph, GraphEdge, GraphNode } from "./types";

export const NODE_W = 208;
export const NODE_H = 58;
const GAP_X = 92;
const GAP_Y = 18;
const PAD = 40;
const ROW_H = NODE_H + GAP_Y;
/** Height an arrow takes where it passes through a column, between two cards. */
const LANE_H = 10;
/** Courses without arrows are packed in columns of their own, this far apart and at least this tall. */
const ISOLATED_GAP_X = 24;
const MIN_ISOLATED_ROWS = 6;
/** Shortest horizontal pull of a curve, so an arrow between neighbouring columns still leaves its card flat. */
const MIN_CURVE = 40;
/** Space between the tip of an arrow and the card it points to. */
const TIP_GAP = 2;
/** How far below the cards an arrow that points backwards dips. */
const BACK_DIP = 60;

export interface PositionedNode extends GraphNode {
  x: number;
  y: number;
}

export interface GraphPlacement {
  nodes: PositionedNode[];
  byCode: Map<string, PositionedNode>;
  size: { w: number; h: number };
  /** SVG path of each arrow, in the order of `graph.edges`; `null` when one of its courses is not drawn. */
  paths: (string | null)[];
}

interface Point {
  x: number;
  y: number;
}

/** What takes a slot in a column: a card, or a long arrow on its way through. */
type Slot = { index: number; card: GraphNode } | { index: number; lane: string };

interface Column {
  slots: Slot[];
  /** Top of each slot, from the top of the column. */
  tops: number[];
  height: number;
}

const laneKey = (edge: number, layer: number) => `${edge}:${layer}`;

/**
 * First column a long arrow passes through, or `null` when it has no lanes: it joins neighbouring
 * columns, it points backwards, or its route does not match the columns (a damaged value).
 */
function firstLaneLayer(e: GraphEdge, layerOf: Map<string, number>): number | null {
  const from = layerOf.get(e.from);
  const to = layerOf.get(e.to);
  if (from === undefined || to === undefined || to <= from + 1) return null;
  return e.route.length === to - from - 1 ? from + 1 : null;
}

/** The slots of every column, in order: the cards, plus one lane for each long arrow that passes. */
function slotsByLayer(linked: GraphNode[], edges: GraphEdge[]) {
  const layerOf = new Map(linked.map((n) => [n.code, n.layer]));
  const byLayer = new Map<number, Slot[]>();
  const add = (layer: number, slot: Slot) => byLayer.set(layer, [...(byLayer.get(layer) ?? []), slot]);
  for (const n of linked) add(n.layer, { index: n.order, card: n });
  edges.forEach((e, i) => {
    const first = firstLaneLayer(e, layerOf);
    if (first === null) return;
    e.route.forEach((index, k) => add(first + k, { index, lane: laneKey(i, first + k) }));
  });
  for (const slots of byLayer.values()) slots.sort((a, b) => a.index - b.index);
  return byLayer;
}

/** Stack the slots of a column: a card takes a full row, a lane only the room of one line. */
function stack(slots: Slot[]): Column {
  let next = 0;
  const tops = slots.map((slot) => {
    const top = next;
    next += "card" in slot ? ROW_H : LANE_H;
    return top;
  });
  return { slots, tops, height: Math.max(0, next - GAP_Y) };
}

/** Courses with no prerequisite relation would make one endless column: pack them into a grid on the left. */
function placeIsolated(isolated: GraphNode[], rows: number): PositionedNode[] {
  return isolated.map((n, i) => ({ ...n, x: PAD + Math.floor(i / rows) * (NODE_W + ISOLATED_GAP_X), y: PAD + (i % rows) * ROW_H }));
}

function curveTo(from: Point, to: Point) {
  const pull = Math.max(MIN_CURVE, Math.abs(to.x - from.x) / 2);
  return ` C ${from.x + pull} ${from.y}, ${to.x - pull} ${to.y}, ${to.x} ${to.y}`;
}

/** An arrow that points backwards closes a cycle: it leaves and enters from below, around the cards. */
function backwardPath(a: PositionedNode, b: PositionedNode) {
  const fromX = a.x + NODE_W / 2;
  const toX = b.x + NODE_W / 2;
  return `M${fromX} ${a.y + NODE_H} C ${fromX} ${a.y + NODE_H + BACK_DIP}, ${toX} ${b.y + NODE_H + BACK_DIP}, ${toX} ${b.y + NODE_H}`;
}

/** From the right side of `a` to the left side of `b`, running flat along each lane on the way. */
function forwardPath(a: PositionedNode, b: PositionedNode, lanes: Point[]) {
  let from: Point = { x: a.x + NODE_W, y: a.y + NODE_H / 2 };
  let d = `M${from.x} ${from.y}`;
  for (const lane of lanes) {
    d += `${curveTo(from, lane)} H ${lane.x + NODE_W}`;
    from = { x: lane.x + NODE_W, y: lane.y };
  }
  return d + curveTo(from, { x: b.x - TIP_GAP, y: b.y + NODE_H / 2 });
}

/** Pixels for every slot: a card gets its corner, a lane the line an arrow follows through the column. */
function placeColumns(columns: Column[], left: number, tallest: number) {
  const cards: PositionedNode[] = [];
  const laneAt = new Map<string, Point>();
  columns.forEach((column, col) => {
    const x = left + col * (NODE_W + GAP_X);
    const top = PAD + (tallest - column.height) / 2; // center short columns
    column.slots.forEach((slot, i) => {
      const y = top + column.tops[i];
      if ("card" in slot) cards.push({ ...slot.card, x, y });
      // The line runs in the middle of the gap between cards that the lane widens.
      else laneAt.set(slot.lane, { x, y: y + (LANE_H - GAP_Y) / 2 });
    });
  });
  return { cards, laneAt };
}

function arrowPath(e: GraphEdge, edge: number, byCode: Map<string, PositionedNode>, laneAt: Map<string, Point>) {
  const a = byCode.get(e.from);
  const b = byCode.get(e.to);
  if (!a || !b) return null;
  if (b.x - TIP_GAP <= a.x + NODE_W) return backwardPath(a, b);
  const lanes = e.route.map((_, k) => laneAt.get(laneKey(edge, a.layer + 1 + k))).filter((p): p is Point => p !== undefined);
  // An arrow whose lanes were not placed is drawn as one direct curve.
  return forwardPath(a, b, lanes.length === e.route.length ? lanes : []);
}

/**
 * Where every card goes and how every arrow is drawn. In order: split the courses with no arrows
 * from the rest, stack the slots of each column, pack the loose courses on the left, place the
 * columns centered on the tallest one, and trace each arrow through its lanes.
 */
export function placeGraph(graph: CurriculumGraph): GraphPlacement {
  const hasArrow = new Set(graph.edges.flatMap((e) => [e.from, e.to]));
  const isolated = graph.nodes.filter((n) => !hasArrow.has(n.code)).sort((a, b) => a.name.localeCompare(b.name));
  const linked = graph.nodes.filter((n) => hasArrow.has(n.code));

  // Columns, left to right, and the height they are centered on.
  const columns = [...slotsByLayer(linked, graph.edges)].sort((a, b) => a[0] - b[0]).map(([, slots]) => stack(slots));
  const tallest = Math.max(0, ...columns.map((c) => c.height));

  // The loose courses take as many rows as the tallest column, and push the columns to the right.
  const isolatedRows = Math.max(MIN_ISOLATED_ROWS, Math.floor((tallest + GAP_Y) / ROW_H));
  const isolatedCols = Math.ceil(isolated.length / isolatedRows);
  const shift = isolatedCols ? isolatedCols * (NODE_W + ISOLATED_GAP_X) + GAP_X : 0;

  const { cards, laneAt } = placeColumns(columns, PAD + shift, tallest);
  const nodes = [...placeIsolated(isolated, isolatedRows), ...cards];
  const byCode = new Map(nodes.map((n) => [n.code, n]));
  const paths = graph.edges.map((e, i) => arrowPath(e, i, byCode, laneAt));

  const isolatedHeight = Math.min(isolatedRows, isolated.length) * ROW_H - GAP_Y;
  const width = shift + Math.max(1, columns.length) * (NODE_W + GAP_X) - GAP_X;
  return { nodes, byCode, paths, size: { w: PAD * 2 + width, h: PAD * 2 + Math.max(tallest, isolatedHeight, 0) } };
}
