"use client";

import Link from "next/link";
import { useCallback, useEffect, useState } from "react";
import {
  ApiError,
  decodeSolanaAddressMovements,
  getSolanaAddressHistory,
  getSolanaAddressMovements,
  indexSolanaAddressHistory,
  type SolanaAddressHistoryResponse,
  type SolanaAddressMovementsResponse,
  type SolanaMovement,
} from "@/lib/api";
import { formatRawAmount } from "@/lib/solana";
import { shortAddress } from "@/lib/format";

type Props = { address: string };

function errorMessage(error: unknown) {
  return error instanceof ApiError
    ? error.message
    : "Solana wallet activity could not be loaded. Please try again.";
}

function movementAmount(movement: SolanaMovement) {
  const decimals =
    movement.decimals ??
    (movement.kind === "native_transfer" ? 9 : null);
  return formatRawAmount(movement.raw_amount, decimals);
}

export default function SolanaWalletActivity({ address }: Props) {
  const [history, setHistory] = useState<SolanaAddressHistoryResponse | null>(null);
  const [activity, setActivity] = useState<SolanaAddressMovementsResponse | null>(null);
  const [initialLoading, setInitialLoading] = useState(true);
  const [busy, setBusy] = useState<"index" | "decode" | null>(null);
  const [decodePending, setDecodePending] = useState<boolean | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  const refresh = useCallback(async () => {
    const [historyResult, movementResult] = await Promise.allSettled([
      getSolanaAddressHistory(address),
      getSolanaAddressMovements(address, 100),
    ]);
    if (historyResult.status === "fulfilled") {
      setHistory(historyResult.value);
    }
    if (movementResult.status === "fulfilled") {
      setActivity(movementResult.value);
    }
    const failed = [historyResult, movementResult].find(
      (result) => result.status === "rejected",
    );
    if (failed?.status === "rejected") throw failed.reason;
  }, [address]);

  useEffect(() => {
    let active = true;

    async function load() {
      const [historyResult, movementResult] = await Promise.allSettled([
        getSolanaAddressHistory(address),
        getSolanaAddressMovements(address, 100),
      ]);
      if (!active) return;

      if (historyResult.status === "fulfilled") {
        setHistory(historyResult.value);
      }
      if (movementResult.status === "fulfilled") {
        setActivity(movementResult.value);
      }

      const failed = [historyResult, movementResult].find(
        (result) => result.status === "rejected",
      );
      setError(
        failed?.status === "rejected" ? errorMessage(failed.reason) : "",
      );
      setInitialLoading(false);
    }

    void load();
    return () => {
      active = false;
    };
  }, [address]);

  async function indexNextPage() {
    setBusy("index");
    setError("");
    setNotice("");
    try {
      const result = await indexSolanaAddressHistory(address, 100);
      if (result.page_signatures > 0) setDecodePending(true);
      setNotice(
        result.indexed_page
          ? "Indexed " + result.page_signatures + " signatures from the provider."
          : "The provider reports no additional history pages.",
      );
      await refresh();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  async function decodeNextBatch() {
    setBusy("decode");
    setError("");
    setNotice("");
    try {
      const result = await decodeSolanaAddressMovements(address, 4);
      setDecodePending(result.has_pending_signatures);
      setNotice(
        "Checked " +
          result.checked_signatures +
          " signatures; decoded " +
          result.newly_decoded_signatures +
          " and saved " +
          result.persisted_movements +
          " movements.",
      );
      await refresh();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  const indexedCount =
    history?.checkpoint?.signatures_indexed ??
    history?.total_signatures_indexed ??
    0;
  const pagesIndexed = history?.checkpoint?.pages_indexed ?? 0;
  const historyExhausted = history?.checkpoint?.exhausted ?? false;
  const movements = activity?.movements ?? [];

  return (
    <section className="panel mb-6">
      <div className="panel-heading">
        <div>
          <h2>Solana wallet activity</h2>
          <p className="muted mt-1">
            Index finalized signature history, decode transfer evidence, and inspect persisted movements.
          </p>
        </div>
        <span className="rounded bg-amber-50 px-2 py-1 text-xs font-medium text-amber-800">
          Partial coverage
        </span>
      </div>

      <div className="panel-body">
        <div className="grid gap-3 sm:grid-cols-3">
          <div className="rounded-md border border-gray-200 p-3">
            <p className="muted text-xs">Indexed signatures</p>
            <p className="mt-1 text-xl font-semibold tabular-nums">
              {indexedCount.toLocaleString()}
            </p>
          </div>
          <div className="rounded-md border border-gray-200 p-3">
            <p className="muted text-xs">Indexed pages</p>
            <p className="mt-1 text-xl font-semibold tabular-nums">
              {pagesIndexed.toLocaleString()}
            </p>
          </div>
          <div className="rounded-md border border-gray-200 p-3">
            <p className="muted text-xs">Decoded movements</p>
            <p className="mt-1 text-xl font-semibold tabular-nums">
              {movements.length.toLocaleString()}
            </p>
          </div>
        </div>

        <div className="mt-4 flex flex-wrap gap-2">
          <button
            type="button"
            className="button primary"
            onClick={indexNextPage}
            disabled={initialLoading || busy !== null || historyExhausted}
          >
            {busy === "index"
              ? "Indexing…"
              : historyExhausted
                ? "Provider history exhausted"
                : "Index next 100 signatures"}
          </button>
          <button
            type="button"
            className="button secondary"
            onClick={decodeNextBatch}
            disabled={
              initialLoading ||
              busy !== null ||
              indexedCount === 0 ||
              decodePending === false
            }
          >
            {busy === "decode"
              ? "Decoding…"
              : decodePending === false
                ? "All indexed signatures decoded"
                : "Decode next 4 signatures"}
          </button>
        </div>

        {initialLoading && (
          <p className="muted mt-4" role="status">
            Loading persisted Solana activity…
          </p>
        )}
        {notice && (
          <p className="mt-4 text-sm text-emerald-700" role="status">
            {notice}
          </p>
        )}
        {error && (
          <p className="field-error mt-4" role="alert">
            {error}
          </p>
        )}

        <div className="mt-5 border-t border-gray-100 pt-4">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <h3 className="font-semibold">Normalized asset movements</h3>
            <span className="muted text-xs">
              {activity?.cluster ?? "Configured cluster"}
            </span>
          </div>
          {activity?.coverage_notice && (
            <p className="muted mb-3 text-xs">{activity.coverage_notice}</p>
          )}

          {movements.length === 0 ? (
            <div className="rounded-md border border-dashed border-gray-300 px-4 py-8 text-center">
              <p className="text-sm font-medium">No decoded movements yet</p>
              <p className="muted mt-1 text-sm">
                Index address history, then decode its signatures. A signature may contain no transfer involving this wallet.
              </p>
            </div>
          ) : (
            <div className="overflow-x-auto rounded-md border border-gray-200">
              <table className="w-full min-w-[760px] text-left text-sm">
                <thead className="border-b border-gray-200 bg-gray-50 text-xs text-gray-500">
                  <tr>
                    <th className="px-3 py-2.5 font-medium">Direction</th>
                    <th className="px-3 py-2.5 font-medium">Asset / amount</th>
                    <th className="px-3 py-2.5 font-medium">Counterparty</th>
                    <th className="px-3 py-2.5 font-medium">Slot</th>
                    <th className="px-3 py-2.5 font-medium">Signature</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-gray-100">
                  {movements.map((movement, movementIndex) => {
                    const outgoing = movement.source === address;
                    const selfTransfer =
                      outgoing && movement.destination === address;
                    const direction = selfTransfer
                      ? "SELF"
                      : outgoing
                        ? "OUT"
                        : "IN";
                    const counterparty = outgoing
                      ? movement.destination
                      : movement.source;
                    const asset =
                      movement.kind === "native_transfer"
                        ? "SOL"
                        : movement.mint ?? "Token mint unavailable";
                    const rowKey =
                      movement.signature +
                      ":" +
                      movement.instruction_index +
                      ":" +
                      (movement.inner_instruction_index ?? "outer") +
                      ":" +
                      movementIndex;
                    const directionClass =
                      direction === "IN"
                        ? "bg-emerald-50 text-emerald-700"
                        : direction === "OUT"
                          ? "bg-red-50 text-red-700"
                          : "bg-gray-100 text-gray-600";
                    return (
                      <tr key={rowKey} className="align-top hover:bg-gray-50">
                        <td className="px-3 py-3">
                          <span className={"rounded px-2 py-1 text-xs font-semibold " + directionClass}>
                            {direction}
                          </span>
                        </td>
                        <td className="px-3 py-3">
                          <p className="font-medium tabular-nums">
                            {movementAmount(movement)} {asset === "SOL" ? "SOL" : ""}
                          </p>
                          <p className="muted mt-1 text-xs">
                            {movement.kind === "native_transfer" ? "Native SOL" : "SPL / Token-2022"}
                          </p>
                          {movement.mint && (
                            <p className="muted mt-1 font-mono text-[11px]" title={movement.mint}>
                              Mint {shortAddress(movement.mint)}
                            </p>
                          )}
                        </td>
                        <td className="px-3 py-3">
                          <Link
                            className="font-mono text-xs hover:underline"
                            href={"/chain/solana/address/" + encodeURIComponent(counterparty)}
                            title={counterparty}
                          >
                            {shortAddress(counterparty)}
                          </Link>
                        </td>
                        <td className="px-3 py-3 tabular-nums">
                          {movement.slot.toLocaleString()}
                        </td>
                        <td className="px-3 py-3">
                          <a
                            className="font-mono text-xs text-blue-700 hover:underline"
                            href={
                              "https://explorer.solana.com/tx/" +
                              encodeURIComponent(movement.signature) +
                              "?cluster=" +
                              encodeURIComponent(activity?.cluster ?? "mainnet-beta")
                            }
                            target="_blank"
                            rel="noreferrer"
                            title={movement.signature}
                          >
                            {shortAddress(movement.signature)}
                          </a>
                          <p className="muted mt-1 text-[11px]">
                            {movement.observed_at}
                          </p>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
