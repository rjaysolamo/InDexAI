"use client";

import { useState, type FormEvent } from "react";
import {
  decodeSolanaAddressMovements,
  getSolanaAddressHistory,
  getSolanaAddressMovements,
  getChainCoverage,
  indexSolanaAddressHistory,
  traceSolanaWallet,
  type SolanaTraceResponse,
  traceSolanaAddress,
  type SolanaTraceResult,
  type SolanaAddressHistoryResponse,
  type SolanaAddressMovementsResponse,
  type SolanaCoverageReport,
  type SolanaMovementDecodeResponse,
} from "@/lib/api";
import { validIdentifier } from "@/lib/chains";

function shortSignature(value: string) {
  return value.length > 22 ? `${value.slice(0, 10)}…${value.slice(-8)}` : value;
}

function formatRawAmount(raw: string, decimals: number | null) {
  if (decimals === null) return raw;
  if (!/^\d+$/.test(raw) || !Number.isInteger(decimals) || decimals < 0 || decimals > 255) {
    return raw;
  }

  const normalized = raw.replace(/^0+(?=\d)/, "");
  if (decimals === 0) return normalized;

  const padded = normalized.padStart(decimals + 1, "0");
  const splitAt = padded.length - decimals;
  const whole = padded.slice(0, splitAt);
  const fraction = padded.slice(splitAt).replace(/0+$/, "");
  return fraction ? `${whole}.${fraction}` : whole;
}

export default function SolanaIndexer() {
  const [address, setAddress] = useState("");
  const [history, setHistory] = useState<SolanaAddressHistoryResponse | null>(null);
  const [movementData, setMovementData] = useState<SolanaAddressMovementsResponse | null>(null);
  const [coverage, setCoverage] = useState<SolanaCoverageReport | null>(null);
  const [lastIndex, setLastIndex] = useState<string>("");
  const [lastDecode, setLastDecode] = useState<SolanaMovementDecodeResponse | null>(null);
  const [trace, setTrace] = useState<SolanaTraceResponse | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState<"load" | "index" | "decode" | "trace" | "refresh" | null>(null);
  const [traceDepth, setTraceDepth] = useState(2);
  const [traceEdgeLimit, setTraceEdgeLimit] = useState(50);
  const [traceResult, setTraceResult] = useState<SolanaTraceResult | null>(null);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState<"load" | "index" | "decode" | "refresh" | "trace" | null>(null);

  const validAddress = validIdentifier("solana", "address", address.trim());
  const busy = loading !== null;

  async function refresh(target: string) {
    const [nextHistory, nextMovements] = await Promise.all([
      getSolanaAddressHistory(target),
      getSolanaAddressMovements(target),
    ]);
    setHistory(nextHistory);
    setMovementData(nextMovements);
    try {
      setCoverage(await getChainCoverage("solana"));
    } catch {
      // Wallet history and movements remain useful when the optional
      // cluster-wide coverage report is temporarily unavailable.
      setCoverage(null);
    }
  }

  async function loadWallet(event?: FormEvent) {
    event?.preventDefault();
    const target = address.trim();
    if (!validIdentifier("solana", "address", target)) {
      setError("Enter a valid Solana wallet address.");
      return;
    }
    setError("");
    setLoading("load");
    setHistory(null);
    setMovementData(null);
    setLastIndex("");
    setLastDecode(null);
    setTrace(null);
    setTraceResult(null);
    try {
      await refresh(target);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Unable to load this wallet.");
    } finally {
      setLoading(null);
    }
  }

  async function indexNextPage() {
    const target = address.trim();
    if (!validIdentifier("solana", "address", target)) return;
    setError("");
    setLoading("index");
    try {
      const result = await indexSolanaAddressHistory(target, 100);
      setLastIndex(result.indexed_page
        ? `Indexed ${result.page_signatures} signatures. ${result.checkpoint.signatures_indexed} total saved across ${result.checkpoint.pages_indexed} page(s).`
        : "Address history is already exhausted for the configured provider.");
      await refresh(target);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Address-history indexing failed.");
    } finally {
      setLoading(null);
    }
  }

  async function decodeNextBatch() {
    const target = address.trim();
    if (!validIdentifier("solana", "address", target)) return;
    setError("");
    setLoading("decode");
    try {
      const result = await decodeSolanaAddressMovements(target, 4);
      setLastDecode(result);
      await refresh(target);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Movement decoding failed.");
    } finally {
      setLoading(null);
    }
  }

  async function runWalletTrace() {
    const target = address.trim();
    if (!validIdentifier("solana", "address", target)) return;
    setError("");
    setLoading("trace");
    try {
      setTrace(await traceSolanaWallet(target, 2, 50));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Wallet tracing failed.");
    } finally {
      setLoading(null);
    }
  }

  async function refreshWallet() {
    const target = address.trim();
    if (!validIdentifier("solana", "address", target)) return;
    setError("");
    setLoading("refresh");
    try {
      await refresh(target);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Wallet refresh failed.");
    } finally {
      setLoading(null);
    }
  }

  async function runTrace() {
    const target = address.trim();
    if (!validIdentifier("solana", "address", target)) return;
    setError("");
    setLoading("trace");
    try {
      setTraceResult(await traceSolanaAddress(target, traceDepth, traceEdgeLimit));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Wallet trace failed.");
    } finally {
      setLoading(null);
    }
  }

  return (
    <div className="space-y-6">
      <section className="panel">
        <div className="panel-heading">
          <h2>Solana wallet indexer</h2>
          <span className="tag">Finalized history</span>
        </div>
        <div className="panel-body">
          <p className="muted mb-4">
            Index a wallet’s finalized signature history in resumable pages, then decode native SOL and token transfers.
          </p>
          <form onSubmit={loadWallet} className="space-y-3">
            <label className="input-label" htmlFor="solana-wallet-address">Solana wallet address</label>
            <input
              id="solana-wallet-address"
              className="text-input"
              autoComplete="off"
              spellCheck={false}
              placeholder="Paste a Solana public address"
              value={address}
              disabled={busy}
              onChange={(event) => setAddress(event.target.value)}
              aria-invalid={address.length > 0 && !validAddress}
            />
            <div className="flex flex-wrap gap-2">
              <button className="button primary" disabled={busy || !validAddress}>
                {loading === "load" ? "Loading wallet…" : "Load wallet"}
              </button>
              {history && (
                <button type="button" className="button secondary" disabled={busy} onClick={refreshWallet}>
                  {loading === "refresh" ? "Refreshing…" : "Refresh data"}
                </button>
              )}
            </div>
            {address.length > 0 && !validAddress && (
              <p className="field-error">This does not look like a valid 32-byte Solana address.</p>
            )}
          </form>
          {error && <p className="field-error mt-3" role="alert">{error}</p>}
        </div>
      </section>

      {history && (
        <>
          <section className="panel">
            <div className="panel-heading">
              <h2>Indexing progress</h2>
              <span className="tag">{history.cluster}</span>
            </div>
            <div className="panel-body space-y-4">
              <div className="grid gap-3 sm:grid-cols-3">
                <div className="rounded-lg border p-3">
                  <p className="muted text-sm">Signatures saved</p>
                  <p className="text-2xl font-semibold">{history.total_signatures_indexed.toLocaleString()}</p>
                </div>
                <div className="rounded-lg border p-3">
                  <p className="muted text-sm">Pages indexed</p>
                  <p className="text-2xl font-semibold">{history.checkpoint?.pages_indexed ?? 0}</p>
                </div>
                <div className="rounded-lg border p-3">
                  <p className="muted text-sm">History state</p>
                  <p className="text-lg font-semibold">{history.checkpoint?.exhausted ? "Provider history exhausted" : history.checkpoint ? "More history available" : "Not indexed yet"}</p>
                </div>
              </div>
              <p className="text-sm muted">
                Provider: {history.checkpoint?.provider ?? coverage?.provider ?? "Not recorded"} · Latest checkpoint: {history.checkpoint?.last_indexed_at ?? "None"}
              </p>
              <div className="flex flex-wrap gap-2">
                <button type="button" className="button primary" disabled={busy || history.checkpoint?.exhausted === true} onClick={indexNextPage}>
                  {loading === "index" ? "Indexing page…" : "Index next page (100)"}
                </button>
                <button type="button" className="button secondary" disabled={busy || !history.signatures.length || history.checkpoint === null} onClick={decodeNextBatch}>
                  {loading === "decode" ? "Decoding…" : "Decode next batch"}
                </button>
              </div>
              {lastIndex && <p className="text-sm" role="status">{lastIndex}</p>}
              {lastDecode && (
                <p className="text-sm" role="status">
                  Checked {lastDecode.checked_signatures} · newly decoded {lastDecode.newly_decoded_signatures} · saved movements {lastDecode.persisted_movements} · pending signatures {lastDecode.has_pending_signatures ? "yes" : "no"}.
                </p>
              )}
              <p className="muted text-sm">
                Each action processes one bounded batch. Repeat indexing until the provider reports no more pages, then repeat decoding until no pending signatures remain.
              </p>
            </div>
          </section>

          <section className="panel">
            <div className="panel-heading">
              <h2>Recent signatures</h2>
              <span className="tag">{history.signatures.length} shown</span>
            </div>
            <div className="panel-body">
              {history.signatures.length === 0 ? (
                <p className="muted">No signatures have been indexed for this address yet.</p>
              ) : (
                <div className="overflow-x-auto">
                  <table className="data-table w-full">
                    <thead><tr><th>Signature</th><th>Slot</th><th>Status</th></tr></thead>
                    <tbody>
                      {history.signatures.map((item) => (
                        <tr key={item.signature}>
                          <td><code title={item.signature}>{shortSignature(item.signature)}</code></td>
                          <td>{item.slot.toLocaleString()}</td>
                          <td>{item.succeeded ? "Success" : "Failed"}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </section>

          <section className="panel">
            <div className="panel-heading">
              <h2>Wallet movements</h2>
              <span className="tag">{movementData?.movements.length ?? 0} shown</span>
            </div>
            <div className="panel-body">
              {movementData?.movements.length ? (
                <div className="overflow-x-auto">
                  <table className="data-table w-full">
                    <thead><tr><th>Type</th><th>From</th><th>To</th><th>Amount</th><th>Signature</th></tr></thead>
                    <tbody>
                      {movementData.movements.map((movement) => (
                        <tr key={`${movement.signature}-${movement.instruction_index}-${movement.inner_instruction_index ?? "outer"}-${movement.kind}`}>
                          <td>{movement.kind === "native_transfer" ? "SOL" : "Token"}</td>
                          <td><code title={movement.source}>{shortSignature(movement.source)}</code></td>
                          <td><code title={movement.destination}>{shortSignature(movement.destination)}</code></td>
                          <td>{formatRawAmount(movement.raw_amount, movement.decimals)}{movement.kind === "native_transfer" ? " SOL" : ""}</td>
                          <td><code title={movement.signature}>{shortSignature(movement.signature)}</code></td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <p className="muted">No decoded movements yet. Index signature history, then run a decode batch.</p>
              )}
              {movementData?.coverage_notice && <p className="muted mt-3 text-sm">{movementData.coverage_notice}</p>}
            </div>
          </section>

          <section className="panel">
            <div className="panel-heading">
              <h2>Wallet-to-wallet trace</h2>
              <span className="tag">Outgoing · bounded</span>
            </div>
            <div className="panel-body space-y-4">
              <p className="muted text-sm">
                Trace outgoing SOL and token transfers across already indexed and decoded wallet histories. This does not fetch history for destination wallets automatically.
              </p>
              <button
                type="button"
                className="button primary"
                disabled={busy || !movementData?.movements.length}
                onClick={runWalletTrace}
              >
                {loading === "trace" ? "Tracing wallets…" : "Trace wallet (depth 2 · 50 edges)"}
              </button>
              {!movementData?.movements.length && (
                <p className="muted text-sm">Decode this wallet’s indexed signatures first. The trace starts from its persisted outgoing movements.</p>
              )}
              {trace && (
                <div className="space-y-4" aria-live="polite">
                  <div className="grid gap-3 sm:grid-cols-3">
                    <div className="rounded-lg border p-3">
                      <p className="muted text-sm">Transfer edges</p>
                      <p className="text-2xl font-semibold">{trace.edges.length}</p>
                    </div>
                    <div className="rounded-lg border p-3">
                      <p className="muted text-sm">Wallets visited</p>
                      <p className="text-2xl font-semibold">{trace.visited_addresses.length}</p>
                    </div>
                    <div className="rounded-lg border p-3">
                      <p className="muted text-sm">Trace status</p>
                      <p className="text-lg font-semibold">{trace.truncated ? "Limit reached" : "Within limits"}</p>
                    </div>
                  </div>
                  {trace.edges.length ? (
                    <div className="overflow-x-auto">
                      <table className="data-table w-full">
                        <thead><tr><th>Depth</th><th>From</th><th>To</th><th>Asset</th><th>Amount</th><th>Slot</th><th>Signature</th></tr></thead>
                        <tbody>
                          {trace.edges.map((edge) => (
                            <tr key={`${edge.signature}-${edge.instruction_index}-${edge.inner_instruction_index ?? "outer"}-${edge.source}-${edge.destination}`}>
                              <td>{edge.depth}</td>
                              <td><code title={edge.source}>{shortSignature(edge.source)}</code></td>
                              <td><code title={edge.destination}>{shortSignature(edge.destination)}</code></td>
                              <td>{edge.kind === "native_transfer" ? "SOL" : edge.mint ? shortSignature(edge.mint) : "Token"}</td>
                              <td>{formatRawAmount(edge.raw_amount, edge.decimals)}{edge.kind === "native_transfer" ? " SOL" : ""}</td>
                              <td>{edge.slot.toLocaleString()}</td>
                              <td><code title={edge.signature}>{shortSignature(edge.signature)}</code></td>
              <h2>Outgoing wallet trace</h2>
              <span className="tag">Evidence only</span>
            </div>
            <div className="panel-body space-y-4">
              <p className="muted text-sm">
                Follow persisted outgoing SOL and token movements from this wallet. Each hop uses the destination wallet’s own indexed and decoded history; tracing does not fetch missing history automatically.
              </p>
              <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] sm:items-end">
                <label className="space-y-1">
                  <span className="input-label">Maximum hops</span>
                  <select className="text-input" value={traceDepth} disabled={busy} onChange={(event) => setTraceDepth(Number(event.target.value))}>
                    {[1, 2, 3, 4].map((value) => <option key={value} value={value}>{value}</option>)}
                  </select>
                </label>
                <label className="space-y-1">
                  <span className="input-label">Maximum edges</span>
                  <select className="text-input" value={traceEdgeLimit} disabled={busy} onChange={(event) => setTraceEdgeLimit(Number(event.target.value))}>
                    {[10, 25, 50, 100].map((value) => <option key={value} value={value}>{value}</option>)}
                  </select>
                </label>
                <button type="button" className="button primary" disabled={busy || !validAddress} onClick={runTrace}>
                  {loading === "trace" ? "Tracing…" : "Trace outgoing"}
                </button>
              </div>

              {traceResult && (
                <div className="space-y-4" aria-live="polite">
                  <div className="flex flex-wrap gap-3 text-sm">
                    <span className="tag">{traceResult.cluster}</span>
                    <span className="tag">{traceResult.visited_addresses.length} addresses visited</span>
                    <span className="tag">{traceResult.edges.length} edges returned</span>
                    <span className="tag">Depth {traceResult.max_depth}</span>
                  </div>
                  {traceResult.truncated && (
                    <p className="field-error" role="status">
                      Trace reached a configured result or fan-out limit. The returned graph is truncated; increase limits only within the available bounds or narrow the investigation.
                    </p>
                  )}
                  {traceResult.edges.length === 0 ? (
                    <p className="muted text-sm">
                      No outgoing movements were found in the currently persisted evidence for this wallet. This does not prove that the wallet had no outgoing activity.
                    </p>
                  ) : (
                    <div className="overflow-x-auto">
                      <table className="data-table w-full">
                        <thead>
                          <tr><th>Hop</th><th>From</th><th>To</th><th>Asset / amount</th><th>Slot</th><th>Instruction</th><th>Program</th><th>Provider</th><th>Observed</th><th>Transaction</th></tr>
                        </thead>
                        <tbody>
                          {traceResult.edges.map((edge) => (
                            <tr key={`${edge.signature}-${edge.instruction_index}-${edge.inner_instruction_index ?? "outer"}-${edge.depth}`}>
                              <td>{edge.depth}</td>
                              <td><code title={edge.source}>{shortSignature(edge.source)}</code></td>
                              <td><code title={edge.destination}>{shortSignature(edge.destination)}</code></td>
                              <td>
                                {formatRawAmount(edge.raw_amount, edge.decimals)}
                                {edge.kind === "native_transfer" ? " SOL" : edge.mint ? ` · ${shortSignature(edge.mint)}` : " · Token"}
                              </td>
                              <td>{edge.slot.toLocaleString()}</td>
                              <td>{edge.instruction_index}{edge.inner_instruction_index === null ? "" : `.${edge.inner_instruction_index}`}</td>
                              <td><code title={edge.program}>{shortSignature(edge.program)}</code></td>
                              <td>{edge.provider}</td>
                              <td>{new Date(edge.observed_at).toLocaleString()}</td>
                              <td>
                                <a className="text-link" href={`https://explorer.solana.com/tx/${encodeURIComponent(edge.signature)}?cluster=${encodeURIComponent(traceResult.cluster)}`} target="_blank" rel="noreferrer">
                                  <code title={edge.signature}>{shortSignature(edge.signature)}</code>
                                </a>
                              </td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  ) : (
                    <p className="muted text-sm">No outgoing trace edges were found in the persisted movement records for this wallet.</p>
                  )}
                  <div className="space-y-2">
                    <h3 className="font-semibold">Wallet coverage</h3>
                    {trace.coverage.map((item) => (
                      <div key={item.address} className="rounded-lg border p-3 text-sm">
                        <code title={item.address}>{shortSignature(item.address)}</code>
                        <p className="muted mt-1">
                          {item.signatures_decoded.toLocaleString()} / {item.signatures_indexed.toLocaleString()} signatures decoded
                          · {item.has_pending_signatures ? "pending decode" : "no pending signatures"}
                          · {item.history_exhausted ? "provider history exhausted" : "history not exhausted"}
                        </p>
                      </div>
                    ))}
                  </div>
                  <p className="muted text-sm">{trace.coverage_notice}</p>
                  {trace.truncated && (
                    <p className="text-sm" role="status">The trace reached a configured safety limit. The returned edges are a partial result.</p>
                  )}
                  )}

                  <div className="space-y-2">
                    <h3 className="font-semibold">Address coverage</h3>
                    <div className="overflow-x-auto">
                      <table className="data-table w-full">
                        <thead><tr><th>Address</th><th>Indexed</th><th>Decoded</th><th>Pending</th><th>History exhausted</th><th>Coverage</th></tr></thead>
                        <tbody>
                          {traceResult.coverage.map((item) => (
                            <tr key={item.address}>
                              <td><code title={item.address}>{shortSignature(item.address)}</code></td>
                              <td>{item.signatures_indexed.toLocaleString()}</td>
                              <td>{item.signatures_decoded.toLocaleString()}</td>
                              <td>{item.has_pending_signatures ? "Yes" : "No"}</td>
                              <td>{item.history_exhausted ? "Yes" : "No"}</td>
                              <td>{item.coverage_complete ? "Complete for indexed provider history" : "Partial / unknown"}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>

                  <div className="space-y-2">
                    <h3 className="font-semibold">Visited addresses</h3>
                    <div className="flex flex-wrap gap-2">
                      {traceResult.visited_addresses.map((item) => (
                        <code className="rounded border px-2 py-1 text-xs" key={item} title={item}>{shortSignature(item)}</code>
                      ))}
                    </div>
                  </div>
                  <p className="muted text-sm">{traceResult.coverage_notice}</p>
                </div>
              )}
            </div>
          </section>

          {coverage && (
            <section className="panel">
              <div className="panel-heading"><h2>Network coverage context</h2><span className="tag">Partial</span></div>
              <div className="panel-body space-y-2">
                <p className="muted text-sm">Cluster-wide provider observations are separate from this wallet’s signature checkpoint.</p>
                <p className="text-sm">Finalized observations: {coverage.finalized_observations.toLocaleString()} · unresolved metadata gaps: {coverage.unresolved_metadata_gaps.toLocaleString()}</p>
                <ul className="list-disc space-y-1 pl-5 text-sm muted">
                  {coverage.limitations.map((item) => <li key={item}>{item}</li>)}
                </ul>
              </div>
            </section>
          )}
        </>
      )}
    </div>
  );
}
