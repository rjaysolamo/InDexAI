"use client";

import { useMemo } from "react";
import type { SolanaTraceResult } from "@/lib/api";

type Props = {
  result: SolanaTraceResult;
  selectedAddress: string | null;
  selectedEdgeIndex: number | null;
  onSelectAddress: (address: string) => void;
  onSelectEdge: (index: number) => void;
};

type GraphNode = {
  address: string;
  depth: number;
  x: number;
  y: number;
};

function shortAddress(value: string) {
  return value.length > 22 ? `${value.slice(0, 10)}…${value.slice(-8)}` : value;
}

function formatAmount(raw: string, decimals: number | null) {
  if (decimals === null || !/^\\d+$/.test(raw) || !Number.isInteger(decimals) || decimals < 0 || decimals > 255) {
    return raw;
  }
  const normalized = raw.replace(/^0+(?=\\d)/, "");
  if (decimals === 0) return normalized;
  const padded = normalized.padStart(decimals + 1, "0");
  const splitAt = padded.length - decimals;
  const fraction = padded.slice(splitAt).replace(/0+$/, "");
  return fraction ? `${padded.slice(0, splitAt)}.${fraction}` : padded.slice(0, splitAt);
}

export default function SolanaTraceGraph({
  result,
  selectedAddress,
  selectedEdgeIndex,
  onSelectAddress,
  onSelectEdge,
}: Props) {
  const graph = useMemo(() => {
    const depths = new Map<string, number>([[result.root, 0]]);
    for (const edge of result.edges) {
      depths.set(edge.source, Math.min(depths.get(edge.source) ?? edge.depth - 1, edge.depth - 1));
      depths.set(edge.destination, Math.min(depths.get(edge.destination) ?? edge.depth, edge.depth));
    }

    const columns = new Map<number, string[]>();
    for (const [address, depth] of depths) {
      const items = columns.get(depth) ?? [];
      items.push(address);
      columns.set(depth, items);
    }

    const maxDepth = Math.max(0, ...columns.keys());
    const maxNodes = Math.max(1, ...Array.from(columns.values(), (items) => items.length));
    const height = Math.max(220, maxNodes * 112 + 48);
    const width = 280 * (maxDepth + 1) + 80;
    const nodes = new Map<string, GraphNode>();

    for (const [depth, addresses] of columns) {
      addresses.sort((a, b) => a.localeCompare(b));
      addresses.forEach((address, index) => {
        nodes.set(address, {
          address,
          depth,
          x: 32 + depth * 280,
          y: (height - addresses.length * 88) / 2 + index * 112,
        });
      });
    }
    return { nodes, width, height };
  }, [result]);

  const selectedEdge = selectedEdgeIndex === null ? null : result.edges[selectedEdgeIndex] ?? null;
  const selectedNode = selectedAddress ? graph.nodes.get(selectedAddress) ?? null : null;
  const connectedAddresses = new Set(
    selectedAddress
      ? result.edges
          .filter((edge) => edge.source === selectedAddress || edge.destination === selectedAddress)
          .flatMap((edge) => [edge.source, edge.destination])
      : [],
  );

  return (
    <section className="panel">
      <div className="panel-heading">
        <h3>Wallet flow graph</h3>
        <span className="tag">{graph.nodes.size} wallets · {result.edges.length} transfers</span>
      </div>
      <div className="panel-body space-y-3">
        <p className="muted text-sm">
          Select a wallet to highlight its direct connections, or select a transfer to inspect its evidence. Columns represent hop depth; this graph does not establish common ownership or intent.
        </p>
        <div className="overflow-x-auto rounded-lg border">
          <svg
            role="group"
            aria-label={`Interactive wallet transfer graph with ${graph.nodes.size} addresses and ${result.edges.length} transfers`}
            viewBox={`0 0 ${graph.width} ${graph.height}`}
            width={graph.width}
            height={graph.height}
            className="block"
          >
            <defs>
              <marker id="solana-trace-arrow" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto">
                <path d="M0,0 L0,6 L7,3 z" fill="currentColor" />
              </marker>
            </defs>
            {result.edges.map((edge, index) => {
              const source = graph.nodes.get(edge.source);
              const destination = graph.nodes.get(edge.destination);
              if (!source || !destination) return null;
              const sx = source.x + 196;
              const sy = source.y + 34;
              const tx = destination.x;
              const ty = destination.y + 34;
              const bend = Math.max(36, (tx - sx) / 2);
              const label = edge.kind === "native_transfer"
                ? `${formatAmount(edge.raw_amount, edge.decimals)} SOL`
                : `${formatAmount(edge.raw_amount, edge.decimals)} ${edge.mint ? shortAddress(edge.mint) : "Token"}`;
              const isSelected = selectedEdgeIndex === index;
              const isConnected = selectedAddress === null || edge.source === selectedAddress || edge.destination === selectedAddress;
              return (
                <g
                  key={`${edge.signature}-${edge.instruction_index}-${edge.inner_instruction_index ?? "outer"}-${edge.depth}-${index}`}
                  role="button"
                  tabIndex={0}
                  aria-label={`Select transfer ${label} from ${shortAddress(edge.source)} to ${shortAddress(edge.destination)}`}
                  aria-pressed={isSelected}
                  onClick={() => onSelectEdge(index)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      onSelectEdge(index);
                    }
                  }}
                  style={{ cursor: "pointer", opacity: isConnected ? 1 : 0.16, outline: "none" }}
                >
                  <path
                    d={`M ${sx} ${sy} C ${sx + bend} ${sy}, ${tx - bend} ${ty}, ${tx} ${ty}`}
                    fill="none"
                    stroke={isSelected ? "#65b58c" : "currentColor"}
                    strokeOpacity={isSelected ? 1 : 0.48}
                    strokeWidth={isSelected ? 3.5 : 1.6}
                    markerEnd="url(#solana-trace-arrow)"
                  />
                  <text
                    x={(sx + tx) / 2}
                    y={(sy + ty) / 2 - 7}
                    textAnchor="middle"
                    fontSize="10"
                    fontWeight={isSelected ? "700" : "400"}
                    fill="currentColor"
                    opacity={isConnected ? 1 : 0.16}
                  >
                    {label.length > 24 ? `${label.slice(0, 21)}…` : label}
                  </text>
                  <title>{`${edge.source} → ${edge.destination} · ${label} · ${edge.signature}`}</title>
                </g>
              );
            })}
            {Array.from(graph.nodes.values()).map((node) => {
              const isSelected = selectedAddress === node.address;
              const isConnected = selectedAddress === null || isSelected || connectedAddresses.has(node.address);
              return (
                <g
                  key={node.address}
                  role="button"
                  tabIndex={0}
                  aria-label={`Inspect wallet ${node.address}`}
                  aria-pressed={isSelected}
                  onClick={() => onSelectAddress(node.address)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" || event.key === " ") {
                      event.preventDefault();
                      onSelectAddress(node.address);
                    }
                  }}
                  style={{ cursor: "pointer", opacity: isConnected ? 1 : 0.22, outline: "none" }}
                >
                  <rect
                    x={node.x}
                    y={node.y}
                    width="196"
                    height="68"
                    rx="9"
                    fill={node.depth === 0 ? "#245b45" : "var(--canvas, #17241e)"}
                    stroke={isSelected ? "#f0c674" : node.depth === 0 ? "#65b58c" : "currentColor"}
                    strokeWidth={isSelected ? 3 : 1}
                    strokeOpacity={node.depth === 0 || isSelected ? 1 : 0.35}
                  />
                  <text x={node.x + 12} y={node.y + 24} fontSize="10" fill={node.depth === 0 ? "#ffffff" : "currentColor"} opacity="0.8">
                    {node.depth === 0 ? "ROOT WALLET" : `HOP ${node.depth}`}
                  </text>
                  <text x={node.x + 12} y={node.y + 45} fontSize="11" fontWeight="600" fill={node.depth === 0 ? "#ffffff" : "currentColor"}>
                    {shortAddress(node.address)}
                  </text>
                  <title>{node.address}</title>
                </g>
              );
            })}
          </svg>
        </div>

        {(selectedNode || selectedEdge) && (
          <div className="rounded-lg border p-3 space-y-2" aria-live="polite">
            {selectedNode && (
              <>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h4 className="font-semibold">Selected wallet · hop {selectedNode.depth}</h4>
                  <button type="button" className="button secondary" onClick={() => onSelectAddress("")}>Clear wallet selection</button>
                </div>
                <code className="break-all text-sm">{selectedNode.address}</code>
                <p className="muted text-xs">Direct connections are highlighted in the graph.</p>
              </>
            )}
            {selectedEdge && (
              <>
                <h4 className="font-semibold">Selected transfer evidence</h4>
                <dl className="grid gap-2 text-sm sm:grid-cols-2">
                  <div><dt className="muted">Asset / amount</dt><dd>{formatAmount(selectedEdge.raw_amount, selectedEdge.decimals)} {selectedEdge.kind === "native_transfer" ? "SOL" : selectedEdge.mint ? shortAddress(selectedEdge.mint) : "Token"}</dd></div>
                  <div><dt className="muted">Slot · hop</dt><dd>{selectedEdge.slot.toLocaleString()} · {selectedEdge.depth}</dd></div>
                  <div><dt className="muted">From</dt><dd className="break-all">{selectedEdge.source}</dd></div>
                  <div><dt className="muted">To</dt><dd className="break-all">{selectedEdge.destination}</dd></div>
                  <div><dt className="muted">Instruction</dt><dd>{selectedEdge.instruction_index}{selectedEdge.inner_instruction_index === null ? "" : `.${selectedEdge.inner_instruction_index}`}</dd></div>
                  <div><dt className="muted">Program</dt><dd className="break-all">{selectedEdge.program}</dd></div>
                  <div><dt className="muted">Provider</dt><dd>{selectedEdge.provider}</dd></div>
                  <div><dt className="muted">Observed</dt><dd>{new Date(selectedEdge.observed_at).toLocaleString()}</dd></div>
                </dl>
                <div className="flex flex-wrap gap-3">
                  <a className="text-link" href={`https://explorer.solana.com/tx/${encodeURIComponent(selectedEdge.signature)}?cluster=${encodeURIComponent(result.cluster)}`} target="_blank" rel="noreferrer">Open transaction in Solana Explorer</a>
                  <button type="button" className="button secondary" onClick={() => onSelectEdge(-1)}>Clear transfer selection</button>
                </div>
              </>
            )}
          </div>
        )}
        <p className="muted text-xs">
          Selectable nodes and edges show only returned persisted transfer evidence. Missing or unindexed history may hide connections.
        </p>
      </div>
    </section>
  );
}
