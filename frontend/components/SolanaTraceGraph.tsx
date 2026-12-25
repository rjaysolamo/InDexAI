"use client";

import { useMemo } from "react";
import type { SolanaTraceResult } from "@/lib/api";

type Props = {
  result: SolanaTraceResult;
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

export default function SolanaTraceGraph({ result }: Props) {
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

  return (
    <section className="panel">
      <div className="panel-heading">
        <h3>Wallet flow graph</h3>
        <span className="tag">{graph.nodes.size} wallets · {result.edges.length} transfers</span>
      </div>
      <div className="panel-body space-y-3">
        <p className="muted text-sm">
          Directed transfer evidence from the root wallet. Columns represent hop depth; this graph does not establish common ownership or intent.
        </p>
        <div className="overflow-x-auto rounded-lg border">
          <svg
            role="img"
            aria-label={`Wallet transfer graph with ${graph.nodes.size} addresses and ${result.edges.length} transfers`}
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
              return (
                <g key={`${edge.signature}-${edge.instruction_index}-${edge.inner_instruction_index ?? "outer"}-${edge.depth}-${index}`}>
                  <path
                    d={`M ${sx} ${sy} C ${sx + bend} ${sy}, ${tx - bend} ${ty}, ${tx} ${ty}`}
                    fill="none"
                    stroke="currentColor"
                    strokeOpacity="0.48"
                    strokeWidth="1.6"
                    markerEnd="url(#solana-trace-arrow)"
                  />
                  <text
                    x={(sx + tx) / 2}
                    y={(sy + ty) / 2 - 7}
                    textAnchor="middle"
                    fontSize="10"
                    fill="currentColor"
                  >
                    {label.length > 24 ? `${label.slice(0, 21)}…` : label}
                  </text>
                </g>
              );
            })}
            {Array.from(graph.nodes.values()).map((node) => (
              <g key={node.address}>
                <rect
                  x={node.x}
                  y={node.y}
                  width="196"
                  height="68"
                  rx="9"
                  fill={node.depth === 0 ? "#245b45" : "var(--canvas, #17241e)"}
                  stroke={node.depth === 0 ? "#65b58c" : "currentColor"}
                  strokeOpacity={node.depth === 0 ? 1 : 0.35}
                />
                <text x={node.x + 12} y={node.y + 24} fontSize="10" fill={node.depth === 0 ? "#ffffff" : "currentColor"} opacity="0.8">
                  {node.depth === 0 ? "ROOT WALLET" : `HOP ${node.depth}`}
                </text>
                <text x={node.x + 12} y={node.y + 45} fontSize="11" fontWeight="600" fill={node.depth === 0 ? "#ffffff" : "currentColor"}>
                  {shortAddress(node.address)}
                </text>
                <title>{node.address}</title>
              </g>
            ))}
          </svg>
        </div>
        <p className="muted text-xs">
          Hover over a wallet node to inspect its full address. Transfer amounts are formatted using the decimals returned by the trace API; unknown decimals remain raw.
        </p>
      </div>
    </section>
  );
}
