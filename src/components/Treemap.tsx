import { useCallback, useEffect, useRef, useState } from "react";
import type { TreemapNode } from "../types";
import { formatBytes, formatDate, riskColor, riskLabel, RISK_COLORS } from "../format";
import { squarify, type LayoutRect } from "../lib/squarify";

type Rect = LayoutRect<TreemapNode>;
type ColorMode = "risk" | "age";

interface Props {
  root: TreemapNode;
  onDrill: (id: number) => void;
  onSelect: (id: number) => void;
}

const HEADER = 16; // px reserved for a directory label at depth 1
const PAD = 2;

/** Cool (recently used) to warm (untouched for years). */
const AGE_STOPS: [number, string, string][] = [
  [7, "#2563eb", "<1w"],
  [30, "#3b82f6", "<1m"],
  [90, "#2fa872", "<3m"],
  [180, "#d9a13b", "<6m"],
  [365, "#e07b39", "<1y"],
  [730, "#c25450", "<2y"],
  [Infinity, "#8f2f2f", "2y+"],
];

function ageColor(ageTs: number): string {
  if (ageTs === 0) return RISK_COLORS.unknown;
  const days = (Date.now() / 1000 - ageTs) / 86400;
  for (const [limit, color] of AGE_STOPS) {
    if (days < limit) return color;
  }
  return AGE_STOPS[AGE_STOPS.length - 1][1];
}

/** Placeholder node for children too small or too numerous to render. */
function otherNode(size: number): TreemapNode {
  return {
    id: -1,
    name: "(other)",
    size,
    is_dir: false,
    file_count: 0,
    classification: null,
    unknown: true,
    age_ts: 0,
    children: [],
    other_size: 0,
  };
}

export default function Treemap({ root, onDrill, onSelect }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const rectsRef = useRef<Rect[]>([]);
  const [mode, setMode] = useState<ColorMode>("risk");
  const [hover, setHover] = useState<{ x: number; y: number; node: TreemapNode } | null>(null);

  const colorOf = useCallback(
    (node: TreemapNode) =>
      mode === "risk"
        ? riskColor(node.classification, node.unknown)
        : ageColor(node.age_ts),
    [mode],
  );

  const draw = useCallback(() => {
    const canvas = canvasRef.current;
    const wrap = wrapRef.current;
    if (!canvas || !wrap) return;
    const dpr = window.devicePixelRatio || 1;
    const width = wrap.clientWidth;
    const height = wrap.clientHeight;
    canvas.width = width * dpr;
    canvas.height = height * dpr;
    const ctx = canvas.getContext("2d")!;
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, width, height);
    ctx.fillStyle = "#0d1015";
    ctx.fillRect(0, 0, width, height);

    const items = root.children.filter((c) => c.size > 0);
    const total = items.reduce((s, c) => s + c.size, 0) + root.other_size;
    const withOther =
      root.other_size > 0 ? [...items, otherNode(root.other_size)] : items;
    const rects = squarify(withOther, 0, 0, width, height, total);
    rectsRef.current = [...rects];

    for (const r of rects) {
      drawBlock(ctx, r, colorOf(r.item));

      // Nested second level for directories, inside a header band.
      if (r.item.is_dir && r.item.children.length > 0 && r.w > 60 && r.h > 44) {
        const kids = r.item.children.filter((c) => c.size > 0);
        const kidTotal = kids.reduce((s, c) => s + c.size, 0) + r.item.other_size;
        const inner = squarify(
          kids,
          r.x + PAD,
          r.y + HEADER,
          r.w - PAD * 2,
          r.h - HEADER - PAD,
          kidTotal,
        );
        for (const k of inner) {
          drawBlock(ctx, k, colorOf(k.item), true);
        }
        rectsRef.current.push(...inner);
      }
    }
  }, [root, colorOf]);

  useEffect(() => {
    draw();
    const wrap = wrapRef.current;
    if (!wrap) return;
    const obs = new ResizeObserver(() => draw());
    obs.observe(wrap);
    return () => obs.disconnect();
  }, [draw]);

  function hitTest(e: React.MouseEvent): Rect | null {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const bounds = canvas.getBoundingClientRect();
    const x = e.clientX - bounds.left;
    const y = e.clientY - bounds.top;
    // Later rects are nested (drawn on top), so search from the end.
    const rects = rectsRef.current;
    for (let i = rects.length - 1; i >= 0; i--) {
      const r = rects[i];
      if (x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h) return r;
    }
    return null;
  }

  return (
    <div className="treemap-wrap" ref={wrapRef}>
      <div className="treemap-toolbar">
        Color by:
        <select value={mode} onChange={(e) => setMode(e.target.value as ColorMode)}>
          <option value="risk">Risk</option>
          <option value="age">Age</option>
        </select>
        {mode === "age" &&
          AGE_STOPS.map(([, color, label]) => (
            <span key={label}>
              <span className="dot" style={{ background: color }} /> {label}
            </span>
          ))}
      </div>
      <canvas
        ref={canvasRef}
        onMouseMove={(e) => {
          const hit = hitTest(e);
          if (hit && hit.item.id >= 0) {
            const bounds = canvasRef.current!.getBoundingClientRect();
            setHover({
              x: Math.min(e.clientX - bounds.left + 14, bounds.width - 300),
              y: Math.min(e.clientY - bounds.top + 14, bounds.height - 90),
              node: hit.item,
            });
          } else {
            setHover(null);
          }
        }}
        onMouseLeave={() => setHover(null)}
        onClick={(e) => {
          const hit = hitTest(e);
          if (hit && hit.item.id >= 0) onSelect(hit.item.id);
        }}
        onDoubleClick={(e) => {
          const hit = hitTest(e);
          if (hit && hit.item.id >= 0 && hit.item.is_dir) onDrill(hit.item.id);
        }}
      />
      {hover && (
        <div className="tooltip" style={{ left: hover.x, top: hover.y }}>
          <div className="t-name">{hover.node.name}</div>
          <div>
            {formatBytes(hover.node.size)}
            {hover.node.is_dir ? ` · ${hover.node.file_count.toLocaleString()} files` : ""}
          </div>
          <div className="t-dim">
            {riskLabel(hover.node.classification, hover.node.unknown)}
            {mode === "age" && hover.node.age_ts !== 0
              ? ` · last used ${formatDate(hover.node.age_ts)}`
              : ""}
            {" · click to inspect"}
            {hover.node.is_dir ? " · double-click to open" : ""}
          </div>
        </div>
      )}
    </div>
  );
}

function drawBlock(ctx: CanvasRenderingContext2D, r: Rect, color: string, nested = false) {
  if (r.w < 1 || r.h < 1) return;
  ctx.fillStyle = color + (nested ? "cc" : "99");
  ctx.fillRect(r.x + 0.5, r.y + 0.5, Math.max(r.w - 1, 0.5), Math.max(r.h - 1, 0.5));
  ctx.strokeStyle = "#0d1015";
  ctx.lineWidth = 1;
  ctx.strokeRect(r.x + 0.5, r.y + 0.5, Math.max(r.w - 1, 0.5), Math.max(r.h - 1, 0.5));

  if (!nested && r.w > 48 && r.h > 16) {
    ctx.fillStyle = "rgba(255,255,255,0.92)";
    ctx.font = "600 11px 'Segoe UI', sans-serif";
    const label = `${r.item.name}  ${formatBytes(r.item.size)}`;
    ctx.save();
    ctx.beginPath();
    ctx.rect(r.x + 4, r.y, r.w - 8, Math.min(HEADER, r.h));
    ctx.clip();
    ctx.fillText(label, r.x + 6, r.y + 12);
    ctx.restore();
  }
}
