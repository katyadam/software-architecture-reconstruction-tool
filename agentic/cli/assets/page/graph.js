"use strict";
/* Looks of the graph, and its layout. */

const PROTOCOLS = {
  Http: { name: "REST", color: "#3f4d54", line: "solid", dash: [], arrow: "triangle" },
  Grpc: { name: "gRPC", color: "#7a2fb5", line: "dashed", dash: [9, 5], arrow: "vee" },
  Kafka: { name: "Kafka", color: "#b3420a", line: "dashed", dash: [2, 4], arrow: "circle" },
  RabbitMq: { name: "RabbitMQ", color: "#00736b", line: "dashed", dash: [11, 4, 2, 4], arrow: "diamond" },
};
const KINDS = {
  Business: { name: "Service call", mark: "none" },
  Gateway: { name: "Gateway route", mark: "square" },
  TestOrigin: { name: "Test only", mark: "tee" },
};
const LANGUAGES = {
  Java: { color: "#1f5fa8", fill: "#e6eff9", shape: "round-rectangle" },
  Python: { color: "#8a6100", fill: "#fdf3d3", shape: "cut-rectangle" },
  Go: { color: "#0a7d77", fill: "#dcf3f1", shape: "hexagon" },
  Other: { color: "#6c7a80", fill: "#eef0f1", shape: "rectangle" },
};
const protocolOf = (p) => PROTOCOLS[p] || { ...PROTOCOLS.Http, name: p };
const kindOf = (k) => KINDS[k] || { name: k.replace(/(?!^)([A-Z])/g, (c) => " " + c.toLowerCase()), mark: "chevron" };
const FONT = '600 15px system-ui, "Segoe UI", "Helvetica Neue", Arial, sans-serif';

/* Service -> name without the parts that most names share, if the names stay distinct. */
function shortNames(names) {
  const shared = (pattern) => {
    const counts = new Map();
    for (const name of names) {
      const part = (name.match(pattern) || [])[0];
      if (part) counts.set(part, (counts.get(part) || 0) + 1);
    }
    const found = [...counts].find(([, n]) => n > names.length / 2 && n > 1);
    return found ? found[0] : "";
  };
  const [start, end] = [shared(/^[^-_.]+[-_.]/), shared(/[-_.][^-_.]+$/)];
  const short = names.map((name) => {
    let s = name.startsWith(start) ? name.slice(start.length) : name;
    if (end && s.endsWith(end)) s = s.slice(0, -end.length);
    return s || name;
  });
  const distinct = new Set(short).size === names.length;
  return new Map(names.map((name, i) => [name, distinct ? short[i] : name]));
}

const STYLE = [
  {
    selector: "node",
    style: {
      label: "data(label)", width: "data(width)", height: 30,
      shape: (n) => LANGUAGES[n.data("language")].shape,
      "background-color": (n) => LANGUAGES[n.data("language")].fill,
      "border-color": (n) => LANGUAGES[n.data("language")].color, "border-width": 2,
      "text-valign": "center", "text-halign": "center", color: "#1b2225",
      "font-size": 15, "font-weight": 600, "font-family": 'system-ui, "Segoe UI", "Helvetica Neue", Arial, sans-serif',
    },
  },
  {
    selector: "edge",
    style: {
      width: (e) => (e.data("kind") === "Business" ? 1.8 : 1.3),
      opacity: (e) => (e.data("kind") === "Business" ? 0.75 : 0.5),
      "line-color": (e) => protocolOf(e.data("protocol")).color,
      "line-style": (e) => protocolOf(e.data("protocol")).line,
      "line-dash-pattern": (e) => (protocolOf(e.data("protocol")).dash.length ? protocolOf(e.data("protocol")).dash : [6, 3]),
      "target-arrow-shape": (e) => protocolOf(e.data("protocol")).arrow,
      "target-arrow-color": (e) => protocolOf(e.data("protocol")).color,
      "mid-target-arrow-shape": (e) => kindOf(e.data("kind")).mark,
      "mid-target-arrow-color": (e) => protocolOf(e.data("protocol")).color,
      "curve-style": "bezier", "control-point-step-size": 34, "arrow-scale": 1.1,
    },
  },
  { selector: ".lonely", style: { opacity: 0.35 } },
  { selector: ".hidden", style: { display: "none" } },
  { selector: ".faded", style: { opacity: 0.1 } },
  { selector: "node.near", style: { opacity: 1 } },
  { selector: "edge.near", style: { opacity: 1, width: 2.6, "z-index": 9 } },
  { selector: "node.selected", style: { "border-width": 5, "z-index": 10 } },
];

/* Runs `f` with random numbers that are the same each time. */
function seeded(f) {
  const random = Math.random;
  let state = 20270126;
  Math.random = () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  try {
    f();
  } finally {
    Math.random = random;
  }
}

/* Gateway routes reach nearly every service: loose springs, or they pull all into one heap. */
const LAYOUT = {
  name: "fcose", quality: "default", randomize: true, animate: false, fit: false,
  nodeDimensionsIncludeLabels: false, nodeSeparation: 140, nodeRepulsion: 30000,
  idealEdgeLength: (e) => (e.data("kind") === "Gateway" ? 260 : 130),
  edgeElasticity: (e) => (e.data("kind") === "Gateway" ? 0.01 : 0.3),
  gravity: 0.2, numIter: 2500, tilingPaddingHorizontal: 30, tilingPaddingVertical: 24,
};

function layOut(cy) {
  const alone = cy.nodes().filter((n) => n.degree() === 0);
  const linked = cy.elements().not(alone);
  if (linked.nonempty()) {
    seeded(() => linked.layout(LAYOUT).run());
    // The layout is about as wide as high: use the full width of the window.
    const box = linked.nodes().boundingBox();
    const stretch = Math.min(2, (cy.width() / cy.height()) * (box.h / box.w));
    if (stretch > 1) linked.nodes().positions((n) => ({ x: n.position("x") * stretch, y: n.position("y") }));
    separate(linked.nodes().toArray());
  }
  rowsBelow(alone.toArray(), linked.nodes().boundingBox());
}

/* Services without a dependency stand in rows below the others. */
function rowsBelow(nodes, box) {
  const right = box.x1 + Math.max(box.w, 800);
  let [x, y] = [box.x1, box.y2 + 50];
  for (const node of nodes) {
    if (x > box.x1 && x + node.width() > right) [x, y] = [box.x1, y + 44];
    node.position({ x: x + node.width() / 2, y });
    x += node.width() + 20;
  }
}

/* Moves boxes that still overlap apart, up and down. */
function separate(nodes) {
  const gap = 10;
  for (let round = 0, moved = true; moved && round < 100; round++) {
    moved = false;
    nodes.forEach((a, i) => nodes.slice(i + 1).forEach((b) => {
      const [p, q] = [a.position(), b.position()];
      const x = (a.width() + b.width()) / 2 + gap - Math.abs(p.x - q.x);
      const y = (a.height() + b.height()) / 2 + gap - Math.abs(p.y - q.y);
      if (x <= 0 || y <= 0.01) return;
      const up = p.y <= q.y ? -1 : 1;
      a.position({ x: p.x, y: p.y + (up * y) / 2 });
      b.position({ x: q.x, y: q.y - (up * y) / 2 });
      moved = true;
    }));
  }
}

/* `dependencies[i]` is the edge `d<i>`, so the same services can have an edge for each protocol. */
function drawGraph(container, data, labels) {
  const pen = document.createElement("canvas").getContext("2d");
  pen.font = FONT;
  const nodes = data.services.map((s) => {
    const label = labels.get(s.name);
    return { data: { id: "s" + s.name, name: s.name, label, language: s.language, width: pen.measureText(label).width + 26 } };
  });
  const edges = data.dependencies.map((d, i) => (
    { data: { id: "d" + i, index: i, source: "s" + d.source, target: "s" + d.target, protocol: d.protocol, kind: d.kind } }
  ));
  const cy = cytoscape({ container, elements: { nodes, edges }, style: STYLE, minZoom: 0.1, maxZoom: 4, boxSelectionEnabled: false });
  layOut(cy);
  return cy;
}

const SVG = "http://www.w3.org/2000/svg";
function svg(width, shapes) {
  const root = document.createElementNS(SVG, "svg");
  for (const [k, v] of Object.entries({ width, height: 14, "aria-hidden": "true" })) root.setAttribute(k, v);
  for (const [tag, attributes] of shapes) {
    const shape = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attributes)) shape.setAttribute(k, v);
    root.append(shape);
  }
  return root;
}

/* Samples for the filters, which are the legend too. */
function protocolSample(protocol) {
  const { color, dash, arrow } = protocolOf(protocol);
  const heads = {
    triangle: ["path", { d: "M36 2.5L45 7L36 11.5z", fill: color }],
    vee: ["path", { d: "M35 2.5L45 7L35 11.5L38 7z", fill: color }],
    circle: ["circle", { cx: 41, cy: 7, r: 4, fill: color }],
    diamond: ["path", { d: "M35 7L40 2.5L45 7L40 11.5z", fill: color }],
  };
  return svg(46, [["path", { d: "M0 7H37", stroke: color, "stroke-width": 2, "stroke-dasharray": dash.join(" ") }], heads[arrow]]);
}

function kindSample(kind) {
  const marks = {
    square: ["rect", { x: 11, y: 3, width: 8, height: 8, fill: "#3f4d54" }],
    tee: ["rect", { x: 13, y: 2, width: 3, height: 10, fill: "#3f4d54" }],
    chevron: ["path", { d: "M12 3L17 7L12 11", fill: "none", stroke: "#3f4d54", "stroke-width": 2 }],
  };
  const mark = marks[kindOf(kind).mark];
  return svg(30, [["path", { d: "M0 7H30", stroke: "#3f4d54", "stroke-width": 1.5 }], ...(mark ? [mark] : [])]);
}

function languageSample(language) {
  const { color, fill } = LANGUAGES[language];
  const outlines = {
    Java: ["rect", { x: 1, y: 2, width: 22, height: 10, rx: 4 }],
    Python: ["path", { d: "M5 2H19L23 5V9L19 12H5L1 9V5z" }],
    Go: ["path", { d: "M6 2H18L23 7L18 12H6L1 7z" }],
    Other: ["rect", { x: 1, y: 2, width: 22, height: 10 }],
  };
  const [tag, attributes] = outlines[language];
  return svg(24, [[tag, { ...attributes, fill, stroke: color, "stroke-width": 1.5 }]]);
}
