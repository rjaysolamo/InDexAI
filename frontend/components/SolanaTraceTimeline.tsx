"use client";

import type { SolanaTraceResult } from "@/lib/api";

type Props = {
  result: SolanaTraceResult;
  selectedEdgeIndex: number | null;
  onSelectEdge: (index: number) => void;
};

function shortAddress(value: string) {
  return value.length > 22 ? `${value.slice(0, 10)}…${value.slice(-8)}` : value;
}

function formatAmount(raw: string, decimals: number | null) {
  if (decimals === null || !/^\\d+$/.test(raw) || !Number.isInteger(decimals) || decimals < 0 || decimals > 255) return raw;
  const normalized = raw.replace(/^0+(?=\\d)/, "");
  if (decimals === 0) return normalized;
  const padded = normalized.padStart(decimals + 1, "0");
  const splitAt = padded.length - decimals;
  const fraction = padded.slice(splitAt).replace(/0+$/, "");
  return fraction ? `${padded.slice(0, splitAt)}.${fraction}` : padded.slice(0, splitAt);
}

export default function SolanaTraceTimeline({ result, selectedEdgeIndex, onSelectEdge }: Props) {
  const events = result.edges
    .map((edge, index) => ({ edge, index, timestamp: Date.parse(edge.observed_at) }))
    .sort((left, right) => {
      const leftValid = Number.isFinite(left.timestamp);
      const rightValid = Number.isFinite(right.timestamp);
      if (leftValid && rightValid && left.timestamp !== right.timestamp) return left.timestamp - right.timestamp;
      if (leftValid !== rightValid) return leftValid ? -1 : 1;
      return left.edge.slot - right.edge.slot || left.index - right.index;
    });

  return (
    <section className="panel">
      <div className="panel-heading">
        <h3>Investigation timeline</h3>
        <span className="tag">{events.length} transfer events</span>
      </div>
      <div className="panel-body space-y-3">
        <p className="muted text-sm">
          Chronological view of the transfer edges returned by this trace. Observation timestamps are provider-recorded metadata, not proof of transaction ordering when timestamps are missing or equal.
        </p>
        {events.length === 0 ? (
          <p className="muted text-sm">No transfer events are available in this trace.</p>
        ) : (
          <ol className="space-y-3">
            {events.map(({ edge, index }) => {
              const selected = selectedEdgeIndex === index;
              const amount = formatAmount(edge.raw_amount, edge.decimals);
              const asset = edge.kind === "native_transfer"
                ? "SOL"
                : edge.mint
                  ? shortAddress(edge.mint)
                  : "Token";
              const timestamp = Date.parse(edge.observed_at);
              return (
                <li key={`${edge.signature}-${edge.instruction_index}-${edge.inner_instruction_index ?? "outer"}-${edge.depth}-${index}`}>
                  <button
                    type="button"
                    className="w-full rounded-lg border p-3 text-left transition"
                    style={{
                      borderColor: selected ? "#65b58c" : undefined,
                      background: selected ? "rgba(101, 181, 140, 0.12)" : undefined,
                    }}
                    aria-pressed={selected}
                    onClick={() => onSelectEdge(index)}
                  >
                    <span className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-semibold">{amount} {asset}</span>
                      <span className="tag">Hop {edge.depth}</span>
                    </span>
                    <span className="mt-2 grid gap-1 text-sm sm:grid-cols-2">
                      <span><span className="muted">From: </span><code>{shortAddress(edge.source)}</code></span>
                      <span><span className="muted">To: </span><code>{shortAddress(edge.destination)}</code></span>
                    </span>
                    <span className="mt-2 flex flex-wrap items-center justify-between gap-2 text-xs muted">
                      <span>{Number.isFinite(timestamp) ? new Date(timestamp).toLocaleString() : "Observation time unavailable"}</span>
                      <span>Slot {edge.slot.toLocaleString()} · Instruction {edge.instruction_index}{edge.inner_instruction_index === null ? "" : `.${edge.inner_instruction_index}`}</span>
                    </span>
                    <span className="mt-1 block text-xs muted">Provider: {edge.provider} · Signature: {shortAddress(edge.signature)}</span>
                  </button>
                </li>
              );
            })}
          </ol>
        )}
        <p className="muted text-xs">
          Selecting an event also selects its transfer in the graph and evidence table. Events are limited to the trace response; this is not a complete wallet transaction history.
        </p>
      </div>
    </section>
  );
}
