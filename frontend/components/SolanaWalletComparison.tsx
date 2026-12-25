"use client";

import { useMemo, useState } from "react";
import { traceSolanaAddress, type SolanaTraceResult } from "@/lib/api";
import { validIdentifier } from "@/lib/chains";

function shortAddress(value: string) {
  return value.length > 20 ? `${value.slice(0, 9)}…${value.slice(-7)}` : value;
}

function evidenceKey(edge: SolanaTraceResult["edges"][number]) {
  return `${edge.signature}:${edge.instruction_index}:${edge.inner_instruction_index ?? "outer"}:${edge.source}:${edge.destination}`;
}

export default function SolanaWalletComparison() {
  const [leftAddress, setLeftAddress] = useState("");
  const [rightAddress, setRightAddress] = useState("");
  const [leftResult, setLeftResult] = useState<SolanaTraceResult | null>(null);
  const [rightResult, setRightResult] = useState<SolanaTraceResult | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);

  const leftValid = validIdentifier("solana", "address", leftAddress.trim());
  const rightValid = validIdentifier("solana", "address", rightAddress.trim());

  const comparison = useMemo(() => {
    if (!leftResult || !rightResult) return null;
    const counterparties = (result: SolanaTraceResult) => {
      const root = result.root;
      return new Set(result.edges.flatMap((edge) => [edge.source, edge.destination]).filter((address) => address !== root));
    };
    const leftCounterparties = counterparties(leftResult);
    const rightCounterparties = counterparties(rightResult);
    const sharedCounterparties = [...leftCounterparties].filter((address) => rightCounterparties.has(address)).sort();
    const rightEvidence = new Set(rightResult.edges.map(evidenceKey));
    const overlappingEvidence = leftResult.edges.filter((edge) => rightEvidence.has(evidenceKey(edge)));
    return { sharedCounterparties, overlappingEvidence };
  }, [leftResult, rightResult]);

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
        <h2>Wallet comparison</h2>
        <span className="tag">Solana · evidence only</span>
      </div>
      <div className="panel-body space-y-4">
        <p className="muted text-sm">
          Compare two bounded outgoing traces to find addresses and transfer records present in both results. This does not establish common ownership, coordination, or intent.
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
          {loading ? "Comparing traces…" : "Compare wallets"}
        </button>
        {error && <p className="field-error" role="alert">{error}</p>}
        {comparison && leftResult && rightResult && (
          <div className="space-y-4" aria-live="polite">
            <div className="grid gap-3 sm:grid-cols-2">
              <div className="rounded-lg border p-3">
                <p className="muted text-xs">Wallet A · {shortAddress(leftResult.root)}</p>
                <p className="text-xl font-semibold">{leftResult.edges.length} transfers</p>
                <p className="muted text-xs">{leftResult.visited_addresses.length} visited addresses · depth {leftResult.max_depth}{leftResult.truncated ? " · truncated" : ""}</p>
              </div>
              <div className="rounded-lg border p-3">
                <p className="muted text-xs">Wallet B · {shortAddress(rightResult.root)}</p>
                <p className="text-xl font-semibold">{rightResult.edges.length} transfers</p>
                <p className="muted text-xs">{rightResult.visited_addresses.length} visited addresses · depth {rightResult.max_depth}{rightResult.truncated ? " · truncated" : ""}</p>
              </div>
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              <div className="rounded-lg border p-3">
                <p className="muted text-sm">Shared counterparties</p>
                <p className="text-2xl font-semibold">{comparison.sharedCounterparties.length}</p>
              </div>
              <div className="rounded-lg border p-3">
                <p className="muted text-sm">Identical transfer evidence</p>
                <p className="text-2xl font-semibold">{comparison.overlappingEvidence.length}</p>
              </div>
            </div>
            <div className="space-y-2">
              <h3 className="font-semibold">Shared counterparties</h3>
              {comparison.sharedCounterparties.length ? (
                <ul className="space-y-2">
                  {comparison.sharedCounterparties.map((address) => (
                    <li key={address} className="rounded border p-2">
                      <code className="break-all text-sm" title={address}>{address}</code>
                    </li>
                  ))}
                </ul>
              ) : <p className="muted text-sm">No shared counterparty appears in both returned traces.</p>}
            </div>
            <div className="space-y-2">
              <h3 className="font-semibold">Overlapping transfer evidence</h3>
              {comparison.overlappingEvidence.length ? (
                <div className="overflow-x-auto">
                  <table className="data-table w-full">
                    <thead><tr><th>From</th><th>To</th><th>Signature</th><th>Slot</th><th>Instruction</th></tr></thead>
                    <tbody>
                      {comparison.overlappingEvidence.map((edge) => (
                        <tr key={evidenceKey(edge)}>
                          <td><code title={edge.source}>{shortAddress(edge.source)}</code></td>
                          <td><code title={edge.destination}>{shortAddress(edge.destination)}</code></td>
                          <td><code title={edge.signature}>{shortAddress(edge.signature)}</code></td>
                          <td>{edge.slot.toLocaleString()}</td>
                          <td>{edge.instruction_index}{edge.inner_instruction_index === null ? "" : `.${edge.inner_instruction_index}`}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : <p className="muted text-sm">No identical transfer record appears in both returned traces.</p>}
            </div>
            {(leftResult.truncated || rightResult.truncated) && (
              <p className="field-error text-sm">At least one trace was truncated by its configured bounds. The comparison may omit additional counterparties or evidence.</p>
            )}
            <p className="muted text-xs">
              Comparison is limited to each wallet’s returned outgoing trace (depth 2, up to 50 edges). Missing or unindexed history can hide connections. Shared counterparties are not proof of shared control.
            </p>
          </div>
        )}
      </div>
    </section>
  );
}
