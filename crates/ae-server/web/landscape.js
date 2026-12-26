// A small, deterministic pen-and-ink panorama. No remote images or fonts.
function drawLandscape() {
  const ctx = document.querySelector("canvas").getContext("2d");
  const dark = document.documentElement.classList.contains("dark");
  const paper = getComputedStyle(document.documentElement).getPropertyValue(
    "--bg",
  );
  const ink = dark ? "#9dbbff" : "#224f9c";
  let seed = 370;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  ctx.setTransform(3, 0, 0, 3, 0, 0);
  ctx.clearRect(0, 0, 480, 145);
  ctx.lineJoin = "round";
  function stroke(points, alpha = 1, width = 0.6) {
    ctx.beginPath();
    points.forEach(([x, y]) => ctx.lineTo(x, y));
    ctx.globalAlpha = alpha;
    ctx.strokeStyle = ink;
    ctx.lineWidth = width;
    ctx.stroke();
  }
  ctx.globalAlpha = 1;
  ctx.fillStyle = "#ffac54";
  ctx.beginPath();
  ctx.arc(279, 51, 32, 0, Math.PI * 2);
  ctx.fill();
  for (let i = 0; i < 55; i++) {
    const x = random() * 380 + 50,
      y = 25 + random() * 64;
    if (Math.abs(x - 279) > 65)
      stroke(
        [
          [x, y],
          [x + random() * 46, y],
        ],
        0.23,
        0.4,
      );
  }
  for (const [x, y, s] of [
    [151, 24, 5],
    [167, 15, 4],
    [179, 28, 3],
    [345, 42, 3],
  ]) {
    stroke(
      [
        [x - s, y - 2],
        [x - 1, y - 0.5],
        [x, y + 1],
        [x + 2, y - 1],
        [x + s, y - 2],
      ],
      1,
      1,
    );
  }
  function ridge(points, alpha, roughness) {
    const edge = [];
    let noise = 0;
    for (let i = 1; i < points.length; i++) {
      const [x0, y0] = points[i - 1],
        [x1, y1] = points[i];
      for (let x = x0; x < x1; x++) {
        noise = noise * 0.8 + (random() - 0.5) * roughness;
        edge.push([x, y0 + ((y1 - y0) * (x - x0)) / (x1 - x0) + noise]);
      }
    }
    stroke(edge, alpha, 1);
    ctx.lineTo(points.at(-1)[0], 114);
    ctx.lineTo(points[0][0], 114);
    ctx.closePath();
    ctx.globalAlpha = 1;
    ctx.fillStyle = paper;
    ctx.fill();
    ctx.save();
    ctx.clip();
    // Hatching follows the slopes, leaving broken snowfields on the bright faces.
    for (const [i, [x, y]] of edge.entries()) {
      const shade = edge[Math.max(i - 7, 0)][1] < y;
      const gap = shade ? random() * 2 : random() * 20;
      const len = (shade ? 12 : 4) + random() * 38;
      const skew = shade ? 0.24 : -0.57;
      for (let j = gap; j < len; j += 3) {
        if (random() < (shade ? 0.85 : 0.36))
          stroke(
            [
              [x + skew * j * 0.65, y + j],
              [x + skew * (j + 3) * 0.65 + random(), y + j + 3],
            ],
            alpha * (0.3 + random() * 0.65),
            0.65,
          );
      }
    }
    ctx.restore();
  }
  ridge(
    [
      [30, 104],
      [117, 51],
      [150, 65],
      [185, 49],
      [215, 76],
      [260, 64],
      [276, 72],
      [316, 48],
      [327, 55],
      [346, 42],
      [421, 100],
    ],
    0.44,
    3,
  );
  ridge(
    [
      [40, 107],
      [115, 74],
      [144, 79],
      [181, 52],
      [192, 55],
      [220, 19],
      [232, 38],
      [243, 44],
      [265, 70],
      [287, 83],
      [317, 71],
      [360, 91],
      [437, 108],
    ],
    1,
    3.7,
  );
  ridge(
    [
      [26, 108],
      [85, 81],
      [121, 87],
      [148, 79],
      [185, 93],
      [224, 104],
      [255, 108],
      [292, 92],
      [345, 75],
      [385, 79],
      [452, 106],
    ],
    0.76,
    1.7,
  );
  function pine(x, y, h) {
    stroke(
      [
        [x, y],
        [x, y - h],
      ],
      0.97,
      0.8,
    );
    for (let j = h * 0.12; j < h; j += 0.86) {
      const w = j * (0.05 + random() * 0.14);
      stroke(
        [
          [x - w, y - h + j + w * 0.6],
          [x, y - h + j],
          [x + w, y - h + j + w * 0.6],
        ],
        0.97,
        0.92,
      );
    }
  }
  for (let i = 0; i < 300; i++) {
    const x = 18 + random() * 444;
    const a = Math.abs(x - 240) / 222;
    const h = Math.sin(Math.PI * a) ** 2 * a;
    pine(x, 114 - random() * 4, h * random() * 39 + random() * 6);
  }
  for (const [x, h] of [
    [67, 32],
    [82, 54],
    [98, 28],
    [104, 39],
    [363, 34],
    [388, 48],
    [398, 28],
    [412, 55],
    [424, 19],
  ])
    pine(x, 115, h);
  stroke(
    [
      [8, 115],
      [472, 115],
    ],
    1,
    1,
  );
  for (let i = 0; i < 146; i++) {
    const y = random() * 27,
      x = 240 + (random() - 0.5) * (438 - y * 10);
    stroke(
      [
        [x, y + 117],
        [x + random() * 37, y + 117],
      ],
      random() * (1 - y / 32),
      0.7,
    );
  }
  ctx.globalAlpha = 1;
}
