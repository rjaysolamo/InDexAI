"use client";

import { useEffect, useMemo, useState } from "react";
import { traceSolanaAddress, type SolanaTraceEdge, type SolanaTraceResult } from "@/lib/api";
import { validIdentifier } from "@/lib/chains";

type Side = "A" | "B";
type VisualNode = { address: string; x: number; y: number; depth: number; sides: Side[] };
type LabelColor = "blue" | "emerald" | "amber" | "rose" | "violet" | "cyan" | "slate";
const LABEL_COLORS: Record<LabelColor, { label: string; fill: string; border: string }> = { blue: { label: "Blue", fill: "#2563eb", border: "#60a5fa" }, emerald: { label: "Emerald", fill: "#059669", border: "#34d399" }, amber: { label: "Amber", fill: "#b7791f", border: "#f6d365" }, rose: { label: "Rose", fill: "#e11d48", border: "#fb7185" }, violet: { label: "Violet", fill: "#7c3aed", border: "#a78bfa" }, cyan: { label: "Cyan", fill: "#0891b2", border: "#22d3ee" }, slate: { label: "Slate", fill: "#475569", border: "#94a3b8" } };
const LABEL_STORAGE_KEY = "indexai.solana.visualizer.address-labels.v1";

function shortAddress(value: string) {
  return value.length > 20 ? `${value.slice(0, 9)}…${value.slice(-7)}` : value;
}

function formatAmount(raw: string, decimals: number | null) {
  if (decimals === null || !/^\d+$/.test(raw) || !Number.isInteger(decimals) || decimals < 0 || decimals > 255) return raw;
  const normalized = raw.replace(/^0+(?=\d)/, "");
  if (decimals === 0) return normalized;
  const padded = normalized.padStart(decimals + 1, "0");
  const split = padded.length - decimals;
  const fraction = padded.slice(split).replace(/0+$/, "");
  return fraction ? `${padded.slice(0, split)}.${fraction}` : padded.slice(0, split);
}

function evidenceKey(edge: SolanaTraceEdge) {
  return `${edge.signature}:${edge.instruction_index}:${edge.inner_instruction_index ?? "outer"}:${edge.source}:${edge.destination}`;
}

function assetLabel(edge: SolanaTraceEdge) {
  if (edge.kind === "native_transfer") return "SOL";
  return edge.mint ? shortAddress(edge.mint) : "Token";
}

export default function SolanaWalletComparison() {
  const [leftAddress, setLeftAddress] = useState("");
  const [rightAddress, setRightAddress] = useState("");
  const [leftResult, setLeftResult] = useState<SolanaTraceResult | null>(null);
  const [rightResult, setRightResult] = useState<SolanaTraceResult | null>(null);
  const [selectedEdge, setSelectedEdge] = useState<{ side: Side; index: number } | null>(null);
  const [selectedPathIndex, setSelectedPathIndex] = useState<number | null>(null);
  const [selectedNodeAddress, setSelectedNodeAddress] = useState<string | null>(null);
  const [visibleGraphLimit, setVisibleGraphLimit] = useState(40);
  const [storedAnnotations] = useState(() => {
    try {
      const stored = window.localStorage.getItem(LABEL_STORAGE_KEY);
      if (!stored) return { labels: {}, colors: {} };
      const parsed: unknown = JSON.parse(stored);
      if (!parsed || typeof parsed !== "object") return { labels: {}, colors: {} };

      const value = parsed as { labels?: unknown; colors?: unknown };
      const labels = value.labels && typeof value.labels === "object" && !Array.isArray(value.labels)
        ? Object.fromEntries(Object.entries(value.labels).filter((entry): entry is [string, string] => typeof entry[1] === "string"))
        : {};
      const colors = value.colors && typeof value.colors === "object" && !Array.isArray(value.colors)
        ? Object.fromEntries(Object.entries(value.colors).filter((entry): entry is [string, LabelColor] =>
            typeof entry[1] === "string" && Object.hasOwn(LABEL_COLORS, entry[1]),
          ))
        : {};
      return { labels, colors };
    } catch {
      return { labels: {}, colors: {} };
    }
  });
  const [addressLabels, setAddressLabels] = useState<Record<string, string>>(storedAnnotations.labels);
  const [addressColors, setAddressColors] = useState<Record<string, LabelColor>>(storedAnnotations.colors);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    try {
      window.localStorage.setItem(LABEL_STORAGE_KEY, JSON.stringify({ labels: addressLabels, colors: addressColors }));
    } catch {
      // Edits remain available for this session if storage is unavailable.
    }
  }, [addressLabels, addressColors]);

  const leftValid = validIdentifier("solana", "address", leftAddress.trim());
  const rightValid = validIdentifier("solana", "address", rightAddress.trim());

  const comparison = useMemo(() => {
    if (!leftResult || !rightResult) return null;
    const collect = (result: SolanaTraceResult) => new Set(
      result.edges.flatMap((edge) => [edge.source, edge.destination]).filter((address) => address !== result.root),
    );
    const leftSet = collect(leftResult);
    const rightSet = collect(rightResult);
    const shared = new Set([...leftSet].filter((address) => rightSet.has(address)));
    const rightKeys = new Set(rightResult.edges.map(evidenceKey));
    const matching = leftResult.edges.filter((edge) => rightKeys.has(evidenceKey(edge)));
    const buildTraceNodes = (result: SolanaTraceResult, side: Side, rootY: number): VisualNode[] => {
      const depths = new Map<string, number>([[result.root, 0]]);
      for (const edge of result.edges) {
        depths.set(edge.source, Math.min(depths.get(edge.source) ?? edge.depth - 1, edge.depth - 1));
        depths.set(edge.destination, Math.min(depths.get(edge.destination) ?? edge.depth, edge.depth));
      }
      const columns = new Map<number, string[]>();
      for (const [address, depth] of depths) {
        if (shared.has(address) && address !== result.root) continue;
        const values = columns.get(depth) ?? [];
        values.push(address);
        columns.set(depth, values);
      }
      const traceNodes: VisualNode[] = [];
      for (const [depth, addresses] of columns) {
        addresses.sort();
        addresses.forEach((address, index) => {
          const laneOffset = side === "A" ? -1 : 1;
          const y = depth === 0 ? rootY : rootY + (index - (addresses.length - 1) / 2) * 92;
          traceNodes.push({ address, depth, x: 70 + depth * 260, y: depth > 0 && shared.has(address) ? 230 + laneOffset * 0 : y, sides: [side] });
        });
      }
      return traceNodes;
    };
    const nodes = new Map<string, VisualNode>();
    for (const node of [...buildTraceNodes(leftResult, "A", 125), ...buildTraceNodes(rightResult, "B", 345)]) {
      const existing = nodes.get(node.address);
      if (existing) {
        if (!existing.sides.includes(node.sides[0])) existing.sides.push(node.sides[0]);
      } else {
        nodes.set(node.address, node);
      }
    }
    for (const [sharedIndex, address] of [...shared].sort().entries()) {
      const depth = Math.min(
        ...[leftResult, rightResult].flatMap((result) => result.edges
          .filter((edge) => edge.source === address || edge.destination === address)
          .map((edge) => edge.source === address ? edge.depth - 1 : edge.depth)),
      );
      nodes.set(address, { address, depth: Number.isFinite(depth) ? depth : 1, x: 830, y: 80 + ((sharedIndex + 0.5) * 340) / Math.max(shared.size, 1), sides: ["A", "B"] });
    }
    const positionEdge = (edge: SolanaTraceEdge, side: Side, index: number) => {
      const source = nodes.get(edge.source);
      const destination = nodes.get(edge.destination);
      if (!source || !destination) return null;
      return { edge, side, index, source, destination };
    };
    const edges = [
      ...leftResult.edges.map((edge, index) => positionEdge(edge, "A", index)),
      ...rightResult.edges.map((edge, index) => positionEdge(edge, "B", index)),
    ].filter((item): item is NonNullable<typeof item> => item !== null);
    return { shared, matching, nodes: [...nodes.values()], edges };
  }, [leftResult, rightResult]);

  const visibleGraph = useMemo(() => {
    if (!comparison) return null;
    const nodes = comparison.nodes.slice(0, visibleGraphLimit);
    const visibleAddresses = new Set(nodes.map((node) => node.address));
    const edges = comparison.edges.filter(({ source, destination }) =>
      visibleAddresses.has(source.address) && visibleAddresses.has(destination.address),
    );
    return {
      nodes,
      edges,
      hiddenNodes: Math.max(0, comparison.nodes.length - nodes.length),
      hiddenEdges: Math.max(0, comparison.edges.length - edges.length),
    };
  }, [comparison, visibleGraphLimit]);

  const paths = useMemo(() => {
    if (!leftResult || !rightResult) return [];
    const allEdges = [
      ...leftResult.edges,
      ...rightResult.edges.filter((edge) => !leftResult.edges.some((candidate) => evidenceKey(candidate) === evidenceKey(edge))),
    ];
    const findPaths = (start: string, target: string, direction: "A → B" | "B → A") => {
      const found: { direction: "A → B" | "B → A"; edges: SolanaTraceEdge[] }[] = [];
      const visit = (address: string, used: Set<string>, path: SolanaTraceEdge[]) => {
        if (found.length >= 5) return;
        if (address === target) {
          found.push({ direction, edges: path });
          return;
        }
        if (path.length >= 4) return;
        for (const edge of allEdges) {
          if (edge.source !== address || used.has(edge.destination)) continue;
          const nextUsed = new Set(used);
          nextUsed.add(edge.destination);
          visit(edge.destination, nextUsed, [...path, edge]);
          if (found.length >= 5) return;
        }
      };
      visit(start, new Set([start]), []);
      return found;
    };
    return [
      ...findPaths(leftResult.root, rightResult.root, "A → B"),
      ...findPaths(rightResult.root, leftResult.root, "B → A"),
    ];
  }, [leftResult, rightResult]);

  const selectedPath = selectedPathIndex === null ? null : paths[selectedPathIndex];
  const selectedPathKeys = new Set(selectedPath?.edges.map(evidenceKey) ?? []);
  const selected = selectedEdge && (selectedEdge.side === "A" ? leftResult?.edges[selectedEdge.index] : rightResult?.edges[selectedEdge.index]);

  async function compareWallets() {
    const left = leftAddress.trim();
    const right = rightAddress.trim();
    if (!validIdentifier("solana", "address", left) || !validIdentifier("solana", "address", right)) {
      setError("Enter two valid Solana wallet addresses.");
      return;
    }
    if (left === right) {
      setError("Enter two different wallet addresses.");
      return;
    }
    setError("");
    setLoading(true);
    setLeftResult(null);
    setRightResult(null);
    setSelectedEdge(null);
    setSelectedPathIndex(null);
    setVisibleGraphLimit(40);
    try {
      const [leftTrace, rightTrace] = await Promise.all([
        traceSolanaAddress(left, 2, 50),
        traceSolanaAddress(right, 2, 50),
      ]);
      if (leftTrace.cluster !== rightTrace.cluster) {
        throw new Error("The two trace results came from different Solana clusters and cannot be compared.");
      }
      setLeftResult(leftTrace);
      setRightResult(rightTrace);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Wallet comparison failed.");
    } finally {
      setLoading(false);
    }
  }

  return (
    <section className="panel">
      <div className="panel-heading">
        <h2>Wallet relationship visualizer</h2>
        <span className="tag">Solana · evidence only</span>
      </div>
      <div className="panel-body space-y-4">
        <p className="muted text-sm">
          Trace two wallets and inspect their returned transfer networks together. Shared nodes are highlighted; the visualization does not establish common ownership or intent.
        </p>
        <div className="grid gap-3 md:grid-cols-2">
          <label className="space-y-1">
            <span className="input-label">Wallet A</span>
            <input className="text-input" autoComplete="off" spellCheck={false} placeholder="First Solana address" value={leftAddress} disabled={loading} onChange={(event) => setLeftAddress(event.target.value)} />
          </label>
          <label className="space-y-1">
            <span className="input-label">Wallet B</span>
            <input className="text-input" autoComplete="off" spellCheck={false} placeholder="Second Solana address" value={rightAddress} disabled={loading} onChange={(event) => setRightAddress(event.target.value)} />
          </label>
        </div>
        <button type="button" className="button primary" disabled={loading || !leftValid || !rightValid} onClick={compareWallets}>
          {loading ? "Building relationship graph…" : "Visualize wallet relationship"}
        </button>
        {error && <p className="field-error" role="alert">{error}</p>}

        {comparison && leftResult && rightResult && (
          <div className="space-y-4" aria-live="polite">
            <div className="flex flex-wrap gap-3 text-sm">
              <span className="tag">Wallet A · {leftResult.edges.length} transfers</span>
              <span className="tag">Wallet B · {rightResult.edges.length} transfers</span>
              <span className="tag">{comparison.shared.size} shared nodes</span>
              <span className="tag">{comparison.matching.length} identical records</span>
            </div>

            <div className="rounded-lg border p-3 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="font-semibold">Investigation paths</h3>
                <span className="tag">{paths.length} found · max 4 hops</span>
              </div>
              <p className="muted text-sm">Directed paths are calculated only from the transfer edges returned by the two traces. Up to five paths per direction are shown.</p>
              {paths.length ? (
                <div className="space-y-2">
                  {paths.map((path, index) => (
                    <button
                      key={`${path.direction}-${path.edges.map(evidenceKey).join("|")}`}
                      type="button"
                      className={`w-full rounded-lg border p-3 text-left text-sm ${selectedPathIndex === index ? "border-amber-400 bg-amber-400/10" : ""}`}
                      aria-pressed={selectedPathIndex === index}
                      onClick={() => { setSelectedPathIndex(selectedPathIndex === index ? null : index); setSelectedEdge(null); }}
                    >
                      <span className="font-semibold">{path.direction} · {path.edges.length} hop{path.edges.length === 1 ? "" : "s"}</span>
                      <span className="mt-1 block break-all text-xs muted">
                        {path.edges[0].source} {path.edges.map((edge) => ` → ${shortAddress(edge.destination)}`).join("")}
                      </span>
                    </button>
                  ))}
                </div>
              ) : (
                <p className="muted text-sm">No directed path was found between these roots in the returned evidence. This does not establish that no connection exists.</p>
              )}
              {selectedPath && (
                <div className="space-y-2" aria-live="polite">
                  <h4 className="text-sm font-semibold">Selected path evidence</h4>
                  {selectedPath.edges.map((edge, index) => (
                    <div key={evidenceKey(edge)} className="rounded border p-2 text-xs">
                      <p className="font-semibold">Hop {index + 1}: {shortAddress(edge.source)} → {shortAddress(edge.destination)}</p>
                      <p>{formatAmount(edge.raw_amount, edge.decimals)} {assetLabel(edge)} · slot {edge.slot.toLocaleString()}</p>
                      <code title={edge.signature}>{shortAddress(edge.signature)}</code>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="flex flex-wrap gap-4 text-xs muted">
              <span className="inline-flex items-center gap-2"><span className="h-2.5 w-2.5 rounded-full bg-blue-500" /> Wallet A network</span>
              <span className="inline-flex items-center gap-2"><span className="h-2.5 w-2.5 rounded-full bg-emerald-500" /> Wallet B network</span>
              <span className="inline-flex items-center gap-2"><span className="h-2.5 w-2.5 rounded-full bg-amber-400" /> Shared counterparty</span>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border p-3">
              <div>
                <h3 className="text-sm font-semibold">Graph rendering</h3>
                <p className="muted text-xs">
                  Showing {visibleGraph?.nodes.length ?? 0} of {comparison.nodes.length} wallets and {visibleGraph?.edges.length ?? 0} of {comparison.edges.length} transfers.
                  {visibleGraph && visibleGraph.hiddenNodes > 0 ? ` ${visibleGraph.hiddenNodes} wallets and ${visibleGraph.hiddenEdges} connected transfers are deferred.` : " All returned graph nodes are visible."}
                </p>
              </div>
              <div className="flex flex-wrap gap-2">
                <button type="button" className="button secondary" disabled={visibleGraphLimit <= 40} onClick={() => setVisibleGraphLimit(40)}>
                  Show initial graph
                </button>
                <button type="button" className="button secondary" disabled={!visibleGraph || visibleGraph.hiddenNodes === 0} onClick={() => setVisibleGraphLimit((current) => Math.min(current + 40, comparison.nodes.length))}>
                  Show 40 more
                </button>
              </div>
            </div>

            <div className="grid gap-3 xl:grid-cols-[minmax(0,1fr)_280px]">
            <div className="overflow-auto rounded-xl border bg-slate-950 p-3">
              <svg
                role="group"
                aria-label="Combined Solana wallet relationship graph"
                viewBox="0 0 900 500"
                width="900"
                height="500"
                className="block"
              >
                <defs>
                  <marker id="wallet-compare-arrow-a" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto">
                    <path d="M0,0 L0,6 L7,3 z" fill="#3b82f6" />
                  </marker>
                  <marker id="wallet-compare-arrow-b" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto">
                    <path d="M0,0 L0,6 L7,3 z" fill="#10b981" />
                  </marker>
                </defs>
                <text x="70" y="28" fill="currentColor" fontSize="12" fontWeight="700">ROOT WALLETS</text>
                <text x="330" y="28" fill="currentColor" fontSize="12" fontWeight="700">TRACE COUNTERPARTIES</text>
                <text x="760" y="28" fill="currentColor" fontSize="12" fontWeight="700">SHARED NETWORK</text>
                {(visibleGraph?.edges ?? []).map(({ edge, side, index, source, destination }) => {
                  const isSelected = selectedEdge?.side === side && selectedEdge.index === index;
                  const color = side === "A" ? "#3b82f6" : "#10b981";
                  const sx = source.x + 76;
                  const sy = source.y;
                  const tx = destination.x - 76;
                  const ty = destination.y;
                  const bend = Math.max(30, (tx - sx) / 2);
                  return (
                    <g
                      key={`${side}-${evidenceKey(edge)}-${index}`}
                      role="button"
                      tabIndex={0}
                      aria-label={`Inspect Wallet ${side} transfer ${shortAddress(edge.source)} to ${shortAddress(edge.destination)}`}
                      aria-pressed={isSelected}
                      onClick={() => setSelectedEdge({ side, index })}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          setSelectedEdge({ side, index });
                        }
                      }}
                      style={{ cursor: "pointer", outline: "none" }}
                    >
                      <path
                        d={`M ${sx} ${sy} C ${sx + bend} ${sy}, ${tx - bend} ${ty}, ${tx} ${ty}`}
                        fill="none"
                        stroke={isSelected || selectedPathKeys.has(evidenceKey(edge)) ? "#f59e0b" : color}
                        strokeWidth={isSelected ? 3.5 : selectedPathKeys.has(evidenceKey(edge)) ? 3 : 1.8}
                        strokeOpacity={isSelected ? 1 : 0.62}
                        markerEnd={side === "A" ? "url(#wallet-compare-arrow-a)" : "url(#wallet-compare-arrow-b)"}
                      />
                      <title>{`Wallet ${side}: ${edge.source} → ${edge.destination} · ${formatAmount(edge.raw_amount, edge.decimals)} ${assetLabel(edge)} · ${edge.signature}`}</title>
                    </g>
                  );
                })}
                {(visibleGraph?.nodes ?? []).map((node) => {
                  const shared = node.sides.length === 2;
                  const root = node.depth === 0;
                  const colorKey = addressColors[node.address] ?? (shared ? "amber" : node.sides[0] === "A" ? "blue" : "emerald");
                  const color = LABEL_COLORS[colorKey];
                  const label = addressLabels[node.address]?.trim();
                  const isSelected = selectedNodeAddress === node.address;
                  return (
                    <g
                      key={node.address}
                      role="button"
                      tabIndex={0}
                      aria-label={`Edit label for ${node.address}`}
                      aria-pressed={isSelected}
                      onClick={() => setSelectedNodeAddress(node.address)}
                      onKeyDown={(event) => {
                        if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          setSelectedNodeAddress(node.address);
                        }
                      }}
                      style={{ cursor: "pointer", outline: "none" }}
                    >
                      <rect
                        x={node.x - 76}
                        y={node.y - 25}
                        width="152"
                        height="50"
                        rx="9"
                        fill={color.fill}
                        fillOpacity={root ? 0.98 : 0.88}
                        stroke={isSelected ? "#ffffff" : color.border}
                        strokeWidth={isSelected ? 3.5 : shared ? 2.5 : 1.2}
                      />
                      <text x={node.x} y={node.y - 5} textAnchor="middle" fill="#ffffff" fontSize="9" fontWeight="700">
                        {label ? (label.length > 22 ? `${label.slice(0, 19)}…` : label) : root ? `WALLET ${node.sides[0]} · ROOT` : shared ? "SHARED COUNTERPARTY" : `WALLET ${node.sides[0]} · HOP ${node.depth}`}
                      </text>
                      <text x={node.x} y={node.y + 12} textAnchor="middle" fill="#ffffff" fontSize="10">
                        {shortAddress(node.address)}
                      </text>
                      <title>{node.address}</title>
                    </g>
                  );
                })}
              </svg>
            </div>
            <aside className="rounded-xl border p-4 space-y-3">
              <div>
                <h3 className="font-semibold">Address details</h3>
                <p className="muted text-xs">Select a node to add an investigator label and color.</p>
              </div>
              {selectedNodeAddress && comparison.nodes.some((node) => node.address === selectedNodeAddress) ? (
                <>
                  <code className="block break-all text-xs">{selectedNodeAddress}</code>
                  <label className="block space-y-1">
                    <span className="input-label">Investigator label</span>
                    <input className="text-input" maxLength={48} placeholder="e.g. Exchange deposit wallet" value={addressLabels[selectedNodeAddress] ?? ""} onChange={(event) => setAddressLabels((current) => ({ ...current, [selectedNodeAddress]: event.target.value }))} />
                  </label>
                  <label className="block space-y-1">
                    <span className="input-label">Label color</span>
                    <select className="text-input" value={addressColors[selectedNodeAddress] ?? (comparison.nodes.find((node) => node.address === selectedNodeAddress)?.sides.length === 2 ? "amber" : comparison.nodes.find((node) => node.address === selectedNodeAddress)?.sides[0] === "A" ? "blue" : "emerald")} onChange={(event) => setAddressColors((current) => ({ ...current, [selectedNodeAddress]: event.target.value as LabelColor }))}>
                      {Object.entries(LABEL_COLORS).map(([key, value]) => <option key={key} value={key}>{value.label}</option>)}
                    </select>
                  </label>
                  <button type="button" className="button secondary w-full" onClick={() => { setAddressLabels((current) => { const next = { ...current }; delete next[selectedNodeAddress]; return next; }); setAddressColors((current) => { const next = { ...current }; delete next[selectedNodeAddress]; return next; }); }}>Reset label and color</button>
                </>
              ) : <p className="muted text-sm">Choose a wallet node in the graph to edit it.</p>}
              <p className="muted text-xs">Labels and colors are saved in this browser only, not on-chain or shared with other investigators.</p>
            </aside>
            </div>

            {selected && (
              <div className="rounded-lg border p-3 space-y-3" aria-live="polite">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="font-semibold">Selected transfer · Wallet {selectedEdge?.side}</h3>
                  <button type="button" className="button secondary" onClick={() => setSelectedEdge(null)}>Clear selection</button>
                </div>
                <dl className="grid gap-2 text-sm sm:grid-cols-2">
                  <div><dt className="muted">Asset / amount</dt><dd>{formatAmount(selected.raw_amount, selected.decimals)} {assetLabel(selected)}</dd></div>
                  <div><dt className="muted">Slot · hop</dt><dd>{selected.slot.toLocaleString()} · {selected.depth}</dd></div>
                  <div><dt className="muted">From</dt><dd className="break-all">{selected.source}</dd></div>
                  <div><dt className="muted">To</dt><dd className="break-all">{selected.destination}</dd></div>
                  <div><dt className="muted">Instruction</dt><dd>{selected.instruction_index}{selected.inner_instruction_index === null ? "" : `.${selected.inner_instruction_index}`}</dd></div>
                  <div><dt className="muted">Provider · observed</dt><dd>{selected.provider} · {new Date(selected.observed_at).toLocaleString()}</dd></div>
                </dl>
                <a className="text-link" href={`https://explorer.solana.com/tx/${encodeURIComponent(selected.signature)}?cluster=${encodeURIComponent(leftResult.cluster)}`} target="_blank" rel="noreferrer">
                  Open transaction in Solana Explorer
                </a>
              </div>
            )}

            <div className="grid gap-3 sm:grid-cols-2">
              <div className="rounded-lg border p-3 space-y-2">
                <h3 className="font-semibold">Shared counterparties ({comparison.shared.size})</h3>
                {comparison.shared.size ? [...comparison.shared].sort().map((address) => (
                  <code key={address} className="block break-all text-xs" title={address}>{address}</code>
                )) : <p className="muted text-sm">No shared counterparty appears in both returned traces.</p>}
              </div>
              <div className="rounded-lg border p-3 space-y-2">
                <h3 className="font-semibold">Identical transfer evidence ({comparison.matching.length})</h3>
                {comparison.matching.length ? comparison.matching.map((edge) => (
                  <div key={evidenceKey(edge)} className="text-xs">
                    <p>{shortAddress(edge.source)} → {shortAddress(edge.destination)}</p>
                    <code title={edge.signature}>{shortAddress(edge.signature)}</code>
                  </div>
                )) : <p className="muted text-sm">No identical transfer record appears in both returned traces.</p>}
              </div>
            </div>

            {(leftResult.truncated || rightResult.truncated) && (
              <p className="field-error text-sm">At least one trace was truncated. Additional counterparties or transfers may be missing from this visualization.</p>
            )}
            <p className="muted text-xs">
              Each side uses the existing outgoing trace (depth 2, up to 50 edges). Only returned persisted evidence is shown. Shared counterparties are investigative leads, not proof of shared control.
            </p>
          </div>
        )}
      </div>
    </section>
  );
}
