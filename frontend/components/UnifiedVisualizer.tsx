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

  const valid = validIdentifier(chain, kind, identifier.trim());
  const records = useMemo(() => result?.transactions ?? [], [result?.transactions]);
  const graph = useMemo(() => {
    const width = 920;
    const height = Math.max(360, 190 + Math.ceil(records.length / 4) * 150);
    const center = { x: 460, y: height / 2 };
    const nodes = records.map((record, index) => {
      const column = index % 4;
      const row = Math.floor(index / 4);
      const x = 120 + column * 235;
      const y = 110 + row * 145;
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
            <div className="overflow-x-auto rounded-lg border">
              <svg role="group" aria-label={`${CHAIN_NAMES[chain]} evidence relationship canvas`} viewBox={`0 0 ${graph.width} ${graph.height}`} width={graph.width} height={graph.height} className="block">
                <text x="460" y="28" textAnchor="middle" fill="currentColor" fontSize="13" fontWeight="700">{CHAIN_NAMES[chain].toUpperCase()} · OBSERVED RECORDS</text>
                {graph.nodes.map(({ record, x, y, index }) => (
                  <g key={`${record.hash}-${index}`}>
                    <path d={`M ${graph.center.x} ${graph.center.y} L ${x} ${y}`} stroke="currentColor" strokeOpacity="0.35" strokeWidth="1.5" strokeDasharray="5 5" />
                    <g role="button" tabIndex={0} aria-label={`Inspect transaction ${record.hash}`} aria-pressed={selected?.hash === record.hash} onClick={() => setSelected(record)} onKeyDown={(event) => { if (event.key === "Enter" || event.key === " ") { event.preventDefault(); setSelected(record); } }} style={{ cursor: "pointer", outline: "none" }}>
                      <rect x={x - 92} y={y - 36} width="184" height="72" rx="9" fill={selected?.hash === record.hash ? "#d69e2e" : "#2563eb"} fillOpacity="0.88" stroke={selected?.hash === record.hash ? "#f6d365" : "#60a5fa"} strokeWidth={selected?.hash === record.hash ? 3 : 1} />
                      <text x={x} y={y - 7} textAnchor="middle" fill="white" fontSize="10" fontWeight="700">TRANSACTION</text>
                      <text x={x} y={y + 12} textAnchor="middle" fill="white" fontSize="10">{shortValue(record.hash, 9, 7)}</text>
                      <title>{record.hash}</title>
                    </g>
                  </g>
                ))}
                <g>
                  <circle cx={graph.center.x} cy={graph.center.y} r="66" fill="#14532d" stroke="#4ade80" strokeWidth="2" />
                  <text x={graph.center.x} y={graph.center.y - 8} textAnchor="middle" fill="white" fontSize="11" fontWeight="700">TARGET</text>
                  <text x={graph.center.x} y={graph.center.y + 12} textAnchor="middle" fill="white" fontSize="10">{shortValue(result.target, 10, 8)}</text>
                  <title>{result.target}</title>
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
