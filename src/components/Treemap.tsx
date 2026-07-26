import { useCallback, useEffect, useRef, useState } from "react";
import type { TreemapNode } from "../types";
import {
  ageColor,
  AGE_STOPS,
  formatBytes,
  formatCount,
  formatDate,
  riskColor,
  riskLabel,
  TIER_SHORT,
  type Tier,
} from "../format";
import { squarify, type LayoutRect } from "../lib/squarify";

type Rect = LayoutRect<TreemapNode>;
type ColorMode = "risk" | "age";

interface Props {
  root: TreemapNode;
  onDrill: (id: number) => void;
  onSelect: (id: number) => void;
}

const HEADER = 18; // px reserved for a directory label at depth 1
const PAD = 2;
const PLOT_BG = "#1c1c1a";
const PLOT_LINE = "#0f0f0e";

const TIERS: Tier[] = ["safe", "caution", "keep", "unknown"];

/** Placeholder node for children too small or too numerous to render. */
function otherNode(size: number): TreemapNode {
  return {
    id: -1,
    name: "Other",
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

/**
 * The treemap draws on its own dark plane in both themes. That is a color
 * decision, not a stylistic one: cells get down to a few pixels, far too
 * small for a label, so tier color has to carry meaning unaided there. The
 * dark plane is the surface where all four tiers clear 3:1 contrast.
 */
export default function Treemap({ root, onDrill, onSelect }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);
  const rectsRef = useRef<Rect[]>([]);
  const [mode, setMode] = useState<ColorMode>("risk");
  const [hover, setHover] = useState<{ x: number; y: number; node: TreemapNode } | null>(
    null,
  );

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
    ctx.fillStyle = PLOT_BG;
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
      if (r.item.is_dir && r.item.children.length > 0 && r.w > 60 && r.h > 46) {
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
    <div className="plot-shell">
      {/* Controls sit above the plot rather than floating on it: an overlay
          toolbar covers exactly the top-right cells, which is where the
          largest directory labels land. */}
      <div className="plot-controls">
        <div className="segmented" role="group" aria-label="Color by">
          <button aria-pressed={mode === "risk"} onClick={() => setMode("risk")}>
            Risk
          </button>
          <button aria-pressed={mode === "age"} onClick={() => setMode("age")}>
            Age
          </button>
        </div>
        {mode === "risk" ? (
          <div className="comp-legend">
            {TIERS.map((t) => (
              <span className="legend-item" key={t}>
                <span className="glyph" data-tier={t} aria-hidden="true" />
                <span className="legend-name">{TIER_SHORT[t]}</span>
              </span>
            ))}
          </div>
        ) : (
          <div className="comp-legend">
            <span className="legend-name">newer</span>
            <span className="ramp" aria-hidden="true">
              {AGE_STOPS.map((s) => (
                <i key={s.label} style={{ background: s.color }} title={s.label} />
              ))}
            </span>
            <span className="legend-name">older</span>
          </div>
        )}
      </div>
      <div className="plot-wrap" ref={wrapRef}>
      <canvas
        ref={canvasRef}
        role="img"
        aria-label={`Treemap of ${root.name}, ${formatBytes(root.size)}. Use the Largest files view for a table of the same data.`}
        onMouseMove={(e) => {
          const hit = hitTest(e);
          if (hit && hit.item.id >= 0) {
            const bounds = canvasRef.current!.getBoundingClientRect();
            setHover({
              x: Math.min(e.clientX - bounds.left + 14, bounds.width - 300),
              y: Math.min(e.clientY - bounds.top + 14, bounds.height - 108),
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
            {hover.node.is_dir
              ? ` · ${formatCount(hover.node.file_count)} files`
              : ""}
          </div>
          <div className="t-meta">
            {riskLabel(hover.node.classification, hover.node.unknown)}
            {mode === "age" && hover.node.age_ts !== 0
              ? ` · last used ${formatDate(hover.node.age_ts)}`
              : ""}
          </div>
          <div className="t-hint">
            Click to inspect
            {hover.node.is_dir ? " · double-click to open" : ""}
          </div>
        </div>
      )}
      </div>
    </div>
  );
}

function drawBlock(
  ctx: CanvasRenderingContext2D,
  r: Rect,
  color: string,
  nested = false,
) {
  if (r.w < 1 || r.h < 1) return;
  // Nested cells sit slightly more opaque so the parent reads as a container
  // rather than as a fifth tier.
  ctx.fillStyle = color + (nested ? "e0" : "b0");
  ctx.fillRect(r.x + 0.5, r.y + 0.5, Math.max(r.w - 1, 0.5), Math.max(r.h - 1, 0.5));
  ctx.strokeStyle = PLOT_LINE;
  ctx.lineWidth = 1;
  ctx.strokeRect(r.x + 0.5, r.y + 0.5, Math.max(r.w - 1, 0.5), Math.max(r.h - 1, 0.5));

  if (!nested && r.w > 54 && r.h > 18) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(r.x + 4, r.y, r.w - 8, Math.min(HEADER, r.h));
    ctx.clip();
    // A dark scrim keeps the label legible over any tier fill.
    ctx.fillStyle = "rgba(14,14,13,0.55)";
    ctx.fillRect(r.x + 0.5, r.y + 0.5, r.w - 1, Math.min(HEADER, r.h) - 1);
    ctx.fillStyle = "rgba(255,255,255,0.95)";
    ctx.font =
      '600 11px system-ui, -apple-system, "Segoe UI", sans-serif';
    ctx.fillText(r.item.name, r.x + 6, r.y + 13);
    const size = formatBytes(r.item.size);
    const sizeWidth = ctx.measureText(size).width;
    if (r.w > 54 + sizeWidth + 16) {
      ctx.fillStyle = "rgba(255,255,255,0.62)";
      ctx.fillText(size, r.x + r.w - sizeWidth - 6, r.y + 13);
    }
    ctx.restore();
  }
}
