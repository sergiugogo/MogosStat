/**
 * Squarified treemap layout (Bruls, Huizing & van Wijk, 2000).
 *
 * Lays items into rows along the shorter side of the remaining space,
 * greedily extending each row while doing so improves the worst aspect
 * ratio in the row. Pure geometry: no DOM or canvas dependencies, so it is
 * unit-testable.
 */

export interface Sized {
  size: number;
}

export interface LayoutRect<T extends Sized> {
  x: number;
  y: number;
  w: number;
  h: number;
  item: T;
}

export function squarify<T extends Sized>(
  items: T[],
  x: number,
  y: number,
  w: number,
  h: number,
  totalSize: number,
): LayoutRect<T>[] {
  const out: LayoutRect<T>[] = [];
  if (items.length === 0 || totalSize <= 0 || w <= 1 || h <= 1) return out;
  const scale = (w * h) / totalSize;

  let i = 0;
  while (i < items.length) {
    const vertical = w < h; // lay the row along the shorter side
    const side = vertical ? w : h;

    let rowSizes = 0;
    const rowStart = i;
    let worst = Infinity;
    // Greedily extend the row while the worst aspect ratio improves.
    for (let j = i; j < items.length; j++) {
      const candidate = rowSizes + items[j].size * scale;
      if (candidate <= 0) break;
      let mn = Infinity;
      let mx = 0;
      for (let k = rowStart; k <= j; k++) {
        const a = items[k].size * scale;
        if (a < mn) mn = a;
        if (a > mx) mx = a;
      }
      const rowThickness = candidate / side;
      const w1 = (mx / candidate) * side;
      const w2 = (mn / candidate) * side;
      const candidateWorst = Math.max(rowThickness / w2, w1 / rowThickness);
      if (candidateWorst > worst) break;
      worst = candidateWorst;
      rowSizes = candidate;
      i = j + 1;
    }
    if (i === rowStart) i = rowStart + 1; // always place at least one item

    const thickness = rowSizes / side;
    let offset = 0;
    for (let k = rowStart; k < i; k++) {
      const itemArea = items[k].size * scale;
      const len = rowSizes > 0 ? (itemArea / rowSizes) * side : 0;
      if (vertical) {
        out.push({ x: x + offset, y, w: len, h: thickness, item: items[k] });
      } else {
        out.push({ x, y: y + offset, w: thickness, h: len, item: items[k] });
      }
      offset += len;
    }
    if (vertical) {
      y += thickness;
      h -= thickness;
    } else {
      x += thickness;
      w -= thickness;
    }
  }
  return out;
}
