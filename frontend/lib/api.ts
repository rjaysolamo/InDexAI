import { backendUrl } from "./backend";

export class ApiError extends Error {
  constructor(
    message: string,
    public status: number,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

async function request<T>(
  path: string,
  timeout = 60000,
  init: Pick<RequestInit, "method" | "headers" | "body"> = {},
): Promise<T> {
  const base = typeof window === "undefined" ? backendUrl() : "/api/backend";
  let response: Response;
  try {
    response = await fetch(`${base}${path}`, {
      ...init,
      cache: "no-store",
      signal: AbortSignal.timeout(timeout),
    });
  } catch {
    throw new ApiError(
      "The data service could not be reached. Please try again.",
      503,
    );
  }
  if (!response.ok) {
    const error = await response.json().catch(() => null);
    throw new ApiError(
      typeof error?.message === "string"
        ? error.message
        : `Request failed (${response.status}).`,
      response.status,
    );
  }
  if (path === "/health") return (await response.text()) as T;
  return response.json();
}

export type AddressResponse = {
  address: {
    chain_id: number;
    address: string;
    label: string | null;
  };
  label: {
    address: string;
    label: string;
    confidence: string;
    source: string;
  } | null;
  message: string;
};

export async function getAddress(address: string): Promise<AddressResponse> {
  return request(`/api/v1/addresses/${encodeURIComponent(address)}`);
}

export type FundFlowNode = {
  address: string;
  label: string | null;
};

export type FundFlowEdge = {
  from: string;
  to: string;
  token_address: string | null;
  symbol: string;
  decimals: number;
  amount: string;
  human_amount: string;
  log_index: number | null;
};

export type FundFlow = {
  transaction_hash: string;
  transaction_from: string;
  nodes: FundFlowNode[];
  edges: FundFlowEdge[];
};

export type FundFlowResponse = {
  fund_flow: FundFlow | null;
  message: string;
};

export async function getFundFlow(txHash: string): Promise<FundFlowResponse> {
  return request(
    `/api/v1/transactions/${encodeURIComponent(txHash)}/fund-flow`,
  );
}

export type AddressTransaction = {
  hash: string;
  block_number: number | null;
  from_address: string;
  to_address: string | null;
  value: string;
  asset: string | null;
  category: string | null;
  direction: string;
};

export type AddressTransactionsResponse = {
  address: string;
  transactions: AddressTransaction[];
  message: string;
};

export async function getAddressTransactions(
  address: string,
): Promise<AddressTransactionsResponse> {
  return request(
    `/api/v1/addresses/${encodeURIComponent(address)}/transactions`,
  );
}

export type Transaction = {
  hash: string;
  block_number: number | null;
  from_address: string;
  to_address: string | null;
  value: string;
  gas: string;
  gas_price: string | null;
  status: number | null;
};

export type TransactionResponse = {
  transaction: Transaction | null;
  message: string;
};

export async function getTransaction(
  hash: string,
): Promise<TransactionResponse> {
  return request(`/api/v1/transactions/${encodeURIComponent(hash)}`);
}

export type TokenTransfer = {
  chain_id: number;
  tx_hash: string;
  token_address: string;
  from_address: string;
  to_address: string;
  amount: string;
  log_index: number;
};
export type LogsResponse = {
  transaction_hash: string;
  transfers: TokenTransfer[];
  message: string;
};
export type Erc20Transfer = Omit<TokenTransfer, "chain_id" | "tx_hash"> & {
  transaction_hash: string;
  block_number: number;
  symbol: string;
  decimals: number;
  human_amount: string;
};
export type ScanResponse = {
  from_block: number;
  to_block: number;
  transfers: Erc20Transfer[];
  message: string;
};
export type BlockResponse = { block_number: number; message: string };
export type InvestigationResponse = {
  id: string;
  target: string;
  depth: number;
  message: string;
};
export const getHealth = () => request<string>("/health", 5000);
export const getLogs = (hash: string) =>
  request<LogsResponse>(
    `/api/v1/transactions/${encodeURIComponent(hash)}/logs`,
  );
export const getBlock = (block: number) =>
  request<BlockResponse>(`/api/v1/blocks/${block}`);
export const getInvestigation = (target: string) =>
  request<InvestigationResponse>(
    `/api/v1/investigations/${encodeURIComponent(target)}`,
  );
export const scanErc20 = (from: number, to: number) =>
  request<ScanResponse>(`/api/v1/indexer/erc20/${from}/${to}`);

export type ChainConnection = {
  chain: import("./chains").Chain;
  name: string;
  configured: boolean;
  notice: string;
};
export type ChainStatus = { chain: string; status: string; position: string };
export type ChainLookup = {
  chain: string;
  kind: string;
  target: string;
  fields: { label: string; value: string }[];
  transactions: { hash: string; status: string; position: string }[];
  notices: string[];
  public_data: string;
};
export const getChains = () => request<ChainConnection[]>("/api/v1/chains");
export type SolanaCoverageReport = {
  chain: "solana";
  cluster: string;
  provider: string;
  provider_configured: boolean;
  scope: string;
  completeness: "partial";
  history_complete: false;
  finalized_observations: number;
  canonical_observations: number;
  orphaned_observations: number;
  observed_slot_range: { earliest: number; latest: number } | null;
  unresolved_metadata_gaps: number;
  resolved_metadata_gaps: number;
  gaps: { status: string; resolved: boolean; count: number }[];
  pagination_checkpoint: string | null;
  limitations: string[];
  generated_at: string;
};
export const getChainCoverage = (chain: string) =>
  request<SolanaCoverageReport>(
    `/api/v1/chains/${encodeURIComponent(chain)}/coverage`,
  );
export const getChainStatus = (chain: string) =>
  request<ChainStatus>(
    `/api/v1/chains/${encodeURIComponent(chain)}/status`,
    15000,
  );
export const getChainLookup = (chain: string, kind: string, target: string) =>
  request<ChainLookup>(
    `/api/v1/chains/${encodeURIComponent(chain)}/${encodeURIComponent(kind)}/${encodeURIComponent(target)}`,
  );


export type SolanaHistoryCheckpoint = {
  cluster: string;
  address: string;
  provider: string;
  next_before: string | null;
  pages_indexed: number;
  signatures_indexed: number;
  exhausted: boolean;
  last_indexed_at: string | null;
};

export type SolanaAddressHistoryResponse = {
  chain: "solana";
  cluster: string;
  address: string;
  total_signatures_indexed: number;
  has_more: boolean;
  checkpoint: SolanaHistoryCheckpoint | null;
  signatures: {
    signature: string;
    slot: number;
    succeeded: boolean;
    provider: string;
    observed_at: string;
  }[];
};

export type SolanaHistoryIndexResponse = {
  chain: "solana";
  cluster: string;
  address: string;
  provider: string;
  page_size: number;
  indexed_page: boolean;
  page_signatures: number;
  checkpoint: SolanaHistoryCheckpoint;
  has_more: boolean;
  next_cursor: string | null;
};

export type SolanaMovement = {
  signature: string;
  slot: number;
  kind: "native_transfer" | "token_transfer";
  program: string;
  source: string;
  destination: string;
  mint: string | null;
  raw_amount: string;
  decimals: number | null;
  instruction_index: number;
  inner_instruction_index: number | null;
  provider: string;
  observed_at: string;
};

export type SolanaAddressMovementsResponse = {
  chain: "solana";
  cluster: string;
  address: string;
  limit: number;
  movements: SolanaMovement[];
  coverage_notice: string;
};

export type SolanaMovementDecodeResponse = {
  chain: "solana";
  cluster: string;
  address: string;
  provider: string;
  checked_signatures: number;
  newly_decoded_signatures: number;
  persisted_movements: number;
  has_pending_signatures: boolean;
  coverage_notice: string;
};

async function postJson<T>(path: string, body: Record<string, number>): Promise<T> {
  return request<T>(path, 52000, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

const solanaAddressPath = (address: string) =>
  "/api/v1/chains/solana/addresses/" + encodeURIComponent(address);

export const getSolanaAddressHistory = (address: string) =>
  request<SolanaAddressHistoryResponse>(solanaAddressPath(address) + "/history");

export const indexSolanaAddressHistory = (address: string, limit = 100) =>
  postJson<SolanaHistoryIndexResponse>(
    solanaAddressPath(address) + "/history/index",
    { limit },
  );

export const getSolanaAddressMovements = (address: string, limit = 100) =>
  request<SolanaAddressMovementsResponse>(
    solanaAddressPath(address) + "/movements?limit=" + String(limit),
  );

export const decodeSolanaAddressMovements = (address: string, limit = 4) =>
  postJson<SolanaMovementDecodeResponse>(
    solanaAddressPath(address) + "/movements/decode",
    { limit },
  );


export type SolanaTraceEdge = {
  source: string;
  destination: string;
  signature: string;
  slot: number;
  kind: "native_transfer" | "token_transfer" | string;
  kind: string;
  mint: string | null;
  raw_amount: string;
  decimals: number | null;
  program: string;
  instruction_index: number;
  inner_instruction_index: number | null;
  provider: string;
  observed_at: string;
  depth: number;
};

export type SolanaTraceCoverage = {
  address: string;
  signatures_indexed: number;
  signatures_decoded: number;
  has_pending_signatures: boolean;
  history_exhausted: boolean;
  coverage_complete: boolean;
};

export type SolanaTraceResponse = {
export type SolanaTraceResult = {
  chain: "solana";
  cluster: string;
  root: string;
  max_depth: number;
  max_edges: number;
  edges: SolanaTraceEdge[];
  visited_addresses: string[];
  coverage: SolanaTraceCoverage[];
  truncated: boolean;
  coverage_notice: string;
};

export const traceSolanaWallet = (
  address: string,
  max_depth = 2,
  max_edges = 50,
) =>
  postJson<SolanaTraceResponse>(solanaAddressPath(address) + "/trace", {
    max_depth,
    max_edges,
export const traceSolanaAddress = (
  address: string,
  maxDepth = 2,
  maxEdges = 50,
) =>
  postJson<SolanaTraceResult>(solanaAddressPath(address) + "/trace", {
    max_depth: maxDepth,
    max_edges: maxEdges,
  });
