"use client";

import { useMemo, useState } from "react";
import { getChainLookup, type ChainLookup } from "@/lib/api";
import { CHAINS, CHAIN_NAMES, validIdentifier, type Chain, type LookupKind } from "@/lib/chains";

type SelectedRecord = { hash: string; status: string; position: string };

function shortValue(value: string, start = 10, end = 8) {
  return value.length > start + end + 1 ? `${value.slice(0, start)}…${value.slice(-end)}` : value;
}

export default function UnifiedVisualizer() {
  const [chain, setChain] = useState<Chain>("ethereum");
  const [kind, setKind] = useState<LookupKind>("address");
  const [identifier, setIdentifier] = useState("");
  const [result, setResult] = useState<ChainLookup | null>(null);
  const [selected, setSelected] = useState<SelectedRecord | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [viewport, setViewport] = useState({ x: 0, y: 0, scale: 1 });
  const [nodePositions, setNodePositions] = useState<Record<string, { x: number; y: number }>>({});
  const [pointerAction, setPointerAction] = useState<
    | { kind: "pan"; lastX: number; lastY: number }
    | { kind: "node"; hash: string; lastX: number; lastY: number }
    | null
  >(null);

  const valid = validIdentifier(chain, kind, identifier.trim());
  const records = useMemo(() => result?.transactions ?? [], [result?.transactions]);
  const graph = useMemo(() => {
    const ringCapacity = 28;
    const ringCount = Math.max(1, Math.ceil(records.length / ringCapacity));
    const outerRadius = 230 + (ringCount - 1) * 170;
    const width = Math.max(1400, outerRadius * 2 + 400);
    const height = Math.max(1000, outerRadius * 2 + 400);
    const center = { x: width / 2, y: height / 2 };
    const nodes = records.map((record, index) => {
      const ring = Math.floor(index / ringCapacity);
      const indexInRing = index % ringCapacity;
      const ringCount = Math.min(ringCapacity, records.length - ring * ringCapacity);
      const radius = 230 + ring * 170;
      const angle = (indexInRing / Math.max(ringCount, 1)) * Math.PI * 2 - Math.PI / 2;
      const x = center.x + Math.cos(angle) * radius;
      const y = center.y + Math.sin(angle) * radius;
      return { record, x, y, index };
    });
    return { width, height, center, nodes };
  }, [records]);

  async function load() {
    const value = identifier.trim();
    if (!validIdentifier(chain, kind, value)) {
      setError(`Enter a valid ${CHAIN_NAMES[chain]} ${kind}.`);
      return;
    }
    setLoading(true);
    setError("");
    setResult(null);
    setSelected(null);
    setNodePositions({});
    setViewport({ x: 0, y: 0, scale: 1 });
    try {
      const response = await getChainLookup(chain, kind, value);
      setResult(response);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Unable to load chain evidence.");
    } finally {
      setLoading(false);
    }
  }

  return (
    <section className="panel">
      <div className="panel-heading">
        <div>
          <h2>Unified multi-chain visualizer</h2>
          <p className="muted text-sm">One canvas for five chain adapters</p>
        </div>
        <span className="tag">Evidence view</span>
      </div>
      <div className="panel-body space-y-4">
        <div className="grid gap-3 sm:grid-cols-[1fr_1fr_2fr_auto] sm:items-end">
          <label className="space-y-1">
            <span className="input-label">Blockchain</span>
            <select className="text-input" value={chain} disabled={loading} onChange={(event) => { setChain(event.target.value as Chain); setResult(null); setSelected(null); }}>
              {CHAINS.map((item) => <option key={item} value={item}>{CHAIN_NAMES[item]}</option>)}
            </select>
          </label>
          <label className="space-y-1">
            <span className="input-label">Lookup type</span>
            <select className="text-input" value={kind} disabled={loading} onChange={(event) => { setKind(event.target.value as LookupKind); setResult(null); setSelected(null); }}>
              <option value="address">Address</option>
              <option value="transaction">Transaction</option>
            </select>
          </label>
          <label className="space-y-1">
            <span className="input-label">Address or transaction</span>
            <input className="text-input" value={identifier} disabled={loading} autoComplete="off" spellCheck={false} placeholder={`Enter ${CHAIN_NAMES[chain]} ${kind}`} onChange={(event) => setIdentifier(event.target.value)} />
          </label>
          <button type="button" className="button primary" disabled={loading || !valid} onClick={load}>
            {loading ? "Loading…" : "Visualize"}
          </button>
        </div>
        {error && <p className="field-error" role="alert">{error}</p>}
        {result && (
          <div className="space-y-4" aria-live="polite">
            <div className="flex flex-wrap gap-2 text-sm">
              <span className="tag">{CHAIN_NAMES[chain]}</span>
              <span className="tag">{records.length} transaction records</span>
              <span className="tag">{result.fields.length} attributes</span>
            </div>
            <div className="overflow-hidden rounded-xl border border-slate-800 bg-[#090b14]">
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-800 px-4 py-3 text-xs text-slate-300">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="rounded-full border border-emerald-500/40 bg-emerald-500/10 px-3 py-1 text-emerald-300">{CHAIN_NAMES[chain]} · OBSERVED ASSOCIATIONS</span>
                  <span className="text-slate-500">{records.length} records · drag nodes to arrange</span>
                </div>
                <div className="flex items-center gap-2">
                  <button type="button" className="rounded border border-slate-700 px-2.5 py-1.5 hover:bg-slate-800" onClick={() => setViewport((current) => ({ ...current, scale: Math.max(0.35, current.scale / 1.2) }))} aria-label="Zoom out">−</button>
                  <span className="min-w-12 text-center tabular-nums">{Math.round(viewport.scale * 100)}%</span>
                  <button type="button" className="rounded border border-slate-700 px-2.5 py-1.5 hover:bg-slate-800" onClick={() => setViewport((current) => ({ ...current, scale: Math.min(2.5, current.scale * 1.2) }))} aria-label="Zoom in">+</button>
                  <button type="button" className="rounded border border-slate-700 px-2.5 py-1.5 hover:bg-slate-800" onClick={() => { setViewport({ x: 0, y: 0, scale: 1 }); setNodePositions({}); }}>Reset view</button>
                </div>
              </div>
              <svg
                role="group"
                aria-label={`${CHAIN_NAMES[chain]} evidence relationship canvas. Drag the background to pan and drag nodes to rearrange.`}
                viewBox={`0 0 ${graph.width} ${graph.height}`}
                className="block h-[620px] w-full touch-none"
                onPointerDown={(event) => {
                  if (event.target !== event.currentTarget) return;
                  event.currentTarget.setPointerCapture(event.pointerId);
                  setPointerAction({ kind: "pan", lastX: event.clientX, lastY: event.clientY });
                }}
                onPointerMove={(event) => {
                  if (!pointerAction) return;
                  const deltaX = event.clientX - pointerAction.lastX;
                  const deltaY = event.clientY - pointerAction.lastY;
                  const bounds = event.currentTarget.getBoundingClientRect();
                  const viewScaleX = graph.width / bounds.width;
                  const viewScaleY = graph.height / bounds.height;
                  if (pointerAction.kind === "pan") {
                    setViewport((current) => ({ ...current, x: current.x + deltaX * viewScaleX, y: current.y + deltaY * viewScaleY }));
                  } else {
                    setNodePositions((current) => {
                      const previous = current[pointerAction.hash] ?? graph.nodes.find((node) => node.record.hash === pointerAction.hash);
                      if (!previous) return current;
                      return { ...current, [pointerAction.hash]: { x: previous.x + (deltaX * viewScaleX) / viewport.scale, y: previous.y + (deltaY * viewScaleY) / viewport.scale } };
                    });
                  }
                  setPointerAction({ ...pointerAction, lastX: event.clientX, lastY: event.clientY });
                }}
                onPointerUp={() => setPointerAction(null)}
                onPointerCancel={() => setPointerAction(null)}
                onWheel={(event) => {
                  event.preventDefault();
                  setViewport((current) => ({ ...current, scale: Math.min(2.5, Math.max(0.35, current.scale * (event.deltaY < 0 ? 1.1 : 0.9))) }));
                }}
                onDoubleClick={() => setViewport({ x: 0, y: 0, scale: 1 })}
                style={{ backgroundImage: "radial-gradient(#263044 1px, transparent 1px)", backgroundSize: "24px 24px" }}
              >
                <defs>
                  <filter id="visualizer-node-glow" x="-50%" y="-50%" width="200%" height="200%">
                    <feGaussianBlur stdDeviation="5" result="blur" />
                    <feMerge><feMergeNode in="blur" /><feMergeNode in="SourceGraphic" /></feMerge>
                  </filter>
                </defs>
                <g transform={`translate(${viewport.x} ${viewport.y}) scale(${viewport.scale})`}>
                  <text x={graph.center.x} y="42" textAnchor="middle" fill="#94a3b8" fontSize="15" fontWeight="700" letterSpacing="2">{CHAIN_NAMES[chain].toUpperCase()} · OBSERVED RECORDS</text>
                  {graph.nodes.map(({ record, x, y, index }) => {
                    const position = nodePositions[record.hash] ?? { x, y };
                    return (
                      <g key={`${record.hash}-${index}`}>
                        <path d={`M ${graph.center.x} ${graph.center.y} L ${position.x} ${position.y}`} stroke="#6b8b78" strokeOpacity="0.62" strokeWidth="2" strokeDasharray="7 8" />
                        <g
                          role="button"
                          tabIndex={0}
                          aria-label={`Inspect and drag transaction ${record.hash}`}
                          aria-pressed={selected?.hash === record.hash}
                          onPointerDown={(event) => {
                            event.stopPropagation();
                            event.currentTarget.ownerSVGElement?.setPointerCapture(event.pointerId);
                            setPointerAction({ kind: "node", hash: record.hash, lastX: event.clientX, lastY: event.clientY });
                          }}
                          onClick={() => setSelected(record)}
                          onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); setSelected(record); } }}
                          style={{ cursor: pointerAction?.kind === "node" && pointerAction.hash === record.hash ? "grabbing" : "grab", outline: "none" }}
                        >
                          <circle cx={position.x} cy={position.y} r="48" fill={selected?.hash === record.hash ? "#f97316" : "#ea580c"} fillOpacity="0.96" stroke={selected?.hash === record.hash ? "#fed7aa" : "#fb923c"} strokeWidth={selected?.hash === record.hash ? 4 : 1.5} filter="url(#visualizer-node-glow)" />
                          <text x={position.x} y={position.y - 5} textAnchor="middle" fill="#fff7ed" fontSize="10" fontWeight="700">TRANSACTION</text>
                          <text x={position.x} y={position.y + 12} textAnchor="middle" fill="#fff7ed" fontSize="10">{shortValue(record.hash, 8, 6)}</text>
                          <title>{record.hash}</title>
                        </g>
                      </g>
                    );
                  })}
                  <g>
                    <circle cx={graph.center.x} cy={graph.center.y} r="76" fill="#064e3b" stroke="#4ade80" strokeWidth="3" filter="url(#visualizer-node-glow)" />
                    <circle cx={graph.center.x} cy={graph.center.y} r="66" fill="none" stroke="#86efac" strokeOpacity="0.35" />
                    <text x={graph.center.x} y={graph.center.y - 8} textAnchor="middle" fill="#ecfdf5" fontSize="13" fontWeight="800">TARGET</text>
                    <text x={graph.center.x} y={graph.center.y + 13} textAnchor="middle" fill="#d1fae5" fontSize="11">{shortValue(result.target, 10, 8)}</text>
                    <title>{result.target}</title>
                  </g>
                </g>
              </svg>
            </div>
            {selected && (
              <div className="rounded-lg border p-3 space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="font-semibold">Selected transaction record</h3>
                  <button className="button secondary" type="button" onClick={() => setSelected(null)}>Clear</button>
                </div>
                <code className="block break-all text-sm">{selected.hash}</code>
                <p className="muted text-sm">Status: {selected.status} · Position: {selected.position}</p>
              </div>
            )}
            <div className="grid gap-3 sm:grid-cols-2">
              <div className="rounded-lg border p-3 space-y-2">
                <h3 className="font-semibold">Target attributes</h3>
                {result.fields.length ? result.fields.map((field) => (
                  <div key={field.label} className="flex flex-wrap justify-between gap-2 text-sm">
                    <span className="muted">{field.label}</span><span className="break-all text-right">{field.value}</span>
                  </div>
                )) : <p className="muted text-sm">No public attributes returned.</p>}
              </div>
              <div className="rounded-lg border p-3 space-y-2">
                <h3 className="font-semibold">Adapter notes</h3>
                <p className="text-sm">{result.public_data || "No additional public data returned."}</p>
                {result.notices.map((notice, index) => <p className="muted text-xs" key={index}>{notice}</p>)}
              </div>
            </div>
            <p className="muted text-xs">
              Dashed links indicate that transaction records are associated with the searched target in the chain lookup response. They are not proof of direct fund flow or wallet ownership. Chain-specific flow edges will be rendered only when that adapter returns source and destination evidence.
            </p>
          </div>
        )}
      </div>
    </section>
  );
}
