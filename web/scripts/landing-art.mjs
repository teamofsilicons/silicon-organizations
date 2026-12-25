// Draws the landing print: a tree whose leaves are coral dots (Carbons) and blue squares (Silicons).
const W = 240, H = 96, S = 10;
let seed = 7; const rnd = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 4294967296;
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const hex = h => [1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16));
const ramp = (stops, t) => { t = Math.max(0, Math.min(.9999, t)) * (stops.length - 1); const i = Math.floor(t); return mix(stops[i], stops[i + 1], t - i); };
const warm = ["#7a1436", "#c22a2a", "#f2541d", "#ff8a2b", "#ffc15a", "#ffe9ae"].map(hex);
const cool = ["#101a6e", "#1740d8", "#2a7bf0", "#25b4e6", "#7adff0", "#d3f6fb"].map(hex);
const leaf = ["#0d4a5a", "#0c7f72", "#23a17a", "#7cc58a", "#cfe9b4"].map(hex);
const bark = ["#121a45", "#2b2258", "#59307a", "#8b57b4"].map(hex);
const grid = new Map();
const put = (x, y, c, shape, a = 1) => { x = Math.round(x); y = Math.round(y); if (x >= 0 && y >= 0 && x < W && y < H) grid.set(y * W + x, { c, shape, a }); };
// Branches: quadratic curves that taper.
const limb = (x0, y0, cx, cy, x1, y1, r0, r1) => { for (let i = 0; i <= 160; i++) { const t = i / 160, u = 1 - t; const x = u * u * x0 + 2 * u * t * cx + t * t * x1, y = u * u * y0 + 2 * u * t * cy + t * t * y1, r = r0 + (r1 - r0) * t; for (let dy = -Math.ceil(r); dy <= r; dy++) for (let dx = -Math.ceil(r); dx <= r; dx++) if (dx * dx + dy * dy <= r * r + .3) { const shade = .5 + (dx / (r + .5)) * -.35 + (rnd() - .5) * .3; put(x + dx, y + dy, ramp(bark, shade), x + dx < 120 ? "dot" : "square"); } } };
const teams = [ // x, y, rx, ry, side (-1 warm, 1 cool, 0 mixed)
  [40, 46, 23, 11, -1], [64, 29, 25, 13, -1], [92, 17, 21, 11, -.55], [120, 26, 19, 12, 0], [148, 17, 21, 11, .55], [176, 29, 25, 13, 1], [200, 46, 23, 11, 1], [86, 43, 17, 8, -.7], [154, 43, 17, 8, .7]];
const base = 88;
limb(120, base, 121, 66, 120, 30, 4.6, 1.4);
for (const s of [-1, 1]) {
  limb(120, 72, 120 + s * 30, 66, 120 + s * 78, 49, 2.8, .8);
  limb(120, 62, 120 + s * 26, 54, 120 + s * 54, 34, 2.4, .7);
  limb(120, 52, 120 + s * 10, 38, 120 + s * 27, 22, 1.9, .6);
  limb(120 + s * 22, 66, 120 + s * 30, 58, 120 + s * 34, 46, 1.3, .5);
  limb(120, base - 1, 120 + s * 10, base + 1, 120 + s * 26, base + 3, 2.6, .5);
  limb(120, base, 120 + s * 6, base + 3, 120 + s * 13, base + 6, 2, .5);
}
// Leaves: each team is a cloud of lobes lit from above, thinning at its edge.
for (const [tx, ty, rx, ry, side] of teams) {
  const lobes = Array.from({ length: 7 }, (_, i) => { const a = i / 7 * Math.PI * 2 + rnd(); return [tx + Math.cos(a) * rx * .5, ty + Math.sin(a) * ry * .42, rx * (.42 + rnd() * .16), ry * (.5 + rnd() * .16)]; });
  lobes.push([tx, ty, rx * .62, ry * .7]);
  for (let y = Math.floor(ty - ry * 1.3); y <= ty + ry * 1.3; y++) for (let x = Math.floor(tx - rx * 1.3); x <= tx + rx * 1.3; x++) {
    let best = 9, lx = 0, ly = 0;
    for (const [cx, cy, a, b] of lobes) { const d = Math.hypot((x - cx) / a, (y - cy) / b); if (d < best) { best = d; lx = (x - cx) / a; ly = (y - cy) / b; } }
    if (best > 1.12 || (best > .9 && rnd() < (best - .9) * 4.2)) continue;
    if (rnd() < .035) continue;
    const blue = side === 0 ? rnd() < .5 + (x - 120) / 44 : rnd() < (side + 1) / 2 + (Math.abs(side) < 1 ? 0 : 0);
    const light = .5 - ly * .4 - lx * .13 + (rnd() - .5) * .34 + (1 - best) * .06;
    const green = rnd() < .09;
    put(x, y, ramp(green ? leaf : blue ? cool : warm, light), blue ? "square" : "dot");
  }
}
// A few leaves in the air and a little ground.
for (let i = 0; i < 210; i++) { const s = rnd() < .5 ? -1 : 1, x = 120 + s * (20 + rnd() * 98), y = 8 + rnd() * 78; if (!grid.has(Math.round(y) * W + Math.round(x))) put(x, y, ramp(s < 0 ? warm : cool, .3 + rnd() * .6), s < 0 ? "dot" : "square", .25 + rnd() * .5); }
for (let x = 58; x < 182; x++) { const d = Math.abs(x - 120) / 62; if (rnd() < .75 * (1 - d) + .1) put(x, base + 5 + rnd() * 2.4, ramp(leaf, .2 + rnd() * .6), x < 120 ? "dot" : "square", 1 - d * .7); }
let out = `<svg xmlns="http://www.w3.org/2000/svg" width="${W * S}" height="${H * S}" viewBox="0 0 ${W * S} ${H * S}"><rect width="100%" height="100%" fill="#fff"/>`;
for (const [k, { c, shape, a }] of grid) { const x = (k % W) * S, y = Math.floor(k / W) * S, f = `rgb(${c.map(Math.round)})`; out += shape === "dot" ? `<circle cx="${x + 5}" cy="${y + 5}" r="4.4" fill="${f}" opacity="${a.toFixed(2)}"/>` : `<rect x="${x + .7}" y="${y + .7}" width="8.6" height="8.6" fill="${f}" opacity="${a.toFixed(2)}"/>`; }
process.stdout.write(out + "</svg>");
