"use client";
import Link from "next/link";
import { useEffect, useState } from "react";
import {
  getChains,
  getChainCoverage,
  getChainStatus,
  type ChainConnection,
  type SolanaCoverageReport,
} from "@/lib/api";

export default function ChainConnections() {
  const [chains, setChains] = useState<ChainConnection[]>([]);
  const [statuses, setStatuses] = useState<Record<string, string>>({});
  const [coverage, setCoverage] = useState<SolanaCoverageReport | null>(null);
  const [coverageError, setCoverageError] = useState("");
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let active = true;
    async function load() {
      try {
        const connections = await getChains();
        if (!active) return;
        setChains(connections);
        await Promise.all(
          connections.map(async (chain) => {
            let status = "Not configured";
            if (chain.configured) {
              try {
                const data = await getChainStatus(chain.chain);
                status = `Connected · Latest ${chain.chain === "solana" ? "slot" : "height"}: ${data.position}`;
              } catch {
                status = "Provider unavailable — retry connection";
              }
            }
            if (active)
              setStatuses((previous) => ({
                ...previous,
                [chain.chain]: status,
              }));
          }),
        );
        try {
          const report = await getChainCoverage("solana");
          if (active) setCoverage(report);
        } catch {
          if (active)
            setCoverageError("Solana coverage report could not be loaded.");
        }
      } catch {
        if (active)
          setError("Chain connections could not be loaded. Please try again.");
      }
    }
    void load();
    return () => {
      active = false;
    };
  }, [attempt]);

  return (
    <>
      <button
        className="button secondary mb-4"
        onClick={() => {
          setError("");
          setStatuses({});
          setCoverage(null);
          setCoverageError("");
          setAttempt((value) => value + 1);
        }}
      >
        Refresh connections
      </button>
      {error && (
        <p role="alert" className="field-error">
          {error}
        </p>
      )}
      {!chains.length && !error && <p role="status">Loading connections…</p>}
      <div className="grid gap-4 md:grid-cols-2">
        {chains.map((chain) => (
          <section className="panel panel-body chain-card" key={chain.chain}>
            <h2>{chain.name}</h2>
            <p role="status" className="muted">
              {statuses[chain.chain] ?? "Checking connection…"}
            </p>
            <p>{chain.notice}</p>
            {chain.chain === "solana" && (
              <div className="mt-4 border-t pt-4">
                <h3 className="font-semibold">Indexing coverage</h3>
                {coverageError && (
                  <p className="field-error" role="alert">
                    {coverageError}
                  </p>
                )}
                {!coverage && !coverageError && (
                  <p className="muted" role="status">
                    Loading coverage report…
                  </p>
                )}
                {coverage && (
                  <div className="mt-2 space-y-2">
                    <p className="muted">
                      Partial · {coverage.finalized_observations} finalized
                      transaction observations · {coverage.unresolved_metadata_gaps} unresolved metadata gaps
                    </p>
                    <p className="text-sm">
                      Observed slots:{" "}
                      {coverage.observed_slot_range
                        ? `${coverage.observed_slot_range.earliest.toLocaleString()}–${coverage.observed_slot_range.latest.toLocaleString()}`
                        : "No finalized observations recorded"}
                    </p>
                    <p className="text-sm">
                      Orphaned observations: {coverage.orphaned_observations}
                    </p>
                    <p className="text-sm">
                      Pagination checkpoint:{" "}
                      {coverage.pagination_checkpoint ?? "Not tracked"}
                    </p>
                    {coverage.gaps.length > 0 && (
                      <ul className="list-disc space-y-1 pl-5 text-sm">
                        {coverage.gaps.map((gap) => (
                          <li key={`${gap.status}-${gap.resolved}`}>
                            {gap.status} {gap.resolved ? "resolved" : "unresolved"}: {gap.count}
                          </li>
                        ))}
                      </ul>
                    )}
                    <ul className="list-disc space-y-1 pl-5 text-sm muted">
                      {coverage.limitations.map((limitation) => (
                        <li key={limitation}>{limitation}</li>
                      ))}
                    </ul>
                  </div>
                )}
              </div>
            )}
            <Link className="button secondary mt-4" href={`/chain/${chain.chain}`}>
              Explore {chain.name}
            </Link>
          </section>
        ))}
      </div>
      <p className="muted mt-4">
        Default public connections use mainnet. Provider availability and
        retained history vary. Ethereum remains available in search and the
        Ethereum indexer.
      </p>
    </>
  );
}
