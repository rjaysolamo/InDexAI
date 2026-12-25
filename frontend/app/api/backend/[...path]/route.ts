import { isChain, validIdentifier } from "@/lib/chains";
import { backendUrl } from "@/lib/backend";

const allowed =
  /^(?:health|api\/v1\/(?:addresses\/0x[0-9a-fA-F]{40}(?:\/transactions)?|transactions\/0x[0-9a-fA-F]{64}(?:\/(?:logs|fund-flow))?|investigations\/0x(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})|blocks\/[0-9]+|indexer\/erc20\/[0-9]+\/[0-9]+))$/;

export async function GET(
  request: Request,
  { params }: { params: Promise<{ path: string[] }> },
) {
  const { path } = await params;
  const endpoint = path.join("/");
  const chain = path[3] ?? "";
  const isSolanaAddressResource =
    path.length === 7 &&
    path[0] === "api" &&
    path[1] === "v1" &&
    path[2] === "chains" &&
    path[3] === "solana" &&
    path[4] === "addresses" &&
    validIdentifier("solana", "address", path[5]) &&
    (path[6] === "history" || path[6] === "movements");
  const isChainRoute =
    endpoint === "api/v1/chains" ||
    (path[0] === "api" &&
      path[1] === "v1" &&
      path[2] === "chains" &&
      isChain(chain) &&
      path[3] !== "ethereum" &&
      ((path.length === 5 && (path[4] === "status" || path[4] === "coverage")) ||
        (path.length === 6 &&
          (path[4] === "address" || path[4] === "transaction") &&
          validIdentifier(chain, path[4], path[5]))));
  if (!allowed.test(endpoint) && !isChainRoute && !isSolanaAddressResource) {
    return Response.json({ message: "Unknown API endpoint." }, { status: 404 });
  }
  try {
    const search = new URL(request.url).search;
    const upstream = await fetch(`${backendUrl()}/${endpoint}${search}`, {
      cache: "no-store",
      signal: AbortSignal.any([request.signal, AbortSignal.timeout(55000)]),
    });
    return new Response(await upstream.text(), {
      status: upstream.status,
      headers: {
        "Content-Type":
          upstream.headers.get("Content-Type") ?? "application/json",
        "Cache-Control": "no-store",
      },
    });
  } catch {
    return Response.json(
      { message: "The data service could not be reached. Please try again." },
      { status: 503 },
    );
  }
}


export async function POST(
  request: Request,
  { params }: { params: Promise<{ path: string[] }> },
) {
  const { path } = await params;
  const endpoint = path.join("/");
  const isSolanaAddress =
    path[0] === "api" &&
    path[1] === "v1" &&
    path[2] === "chains" &&
    path[3] === "solana" &&
    path[4] === "addresses" &&
    validIdentifier("solana", "address", path[5]);
  const isHistoryIndex =
    path.length === 8 &&
    isSolanaAddress &&
    path[6] === "history" &&
    path[7] === "index";
  const isSolanaTrace =
    path.length === 7 &&
    isSolanaAddress &&
    path[6] === "trace";
  const isMovementDecode =
    path.length === 8 &&
    isSolanaAddress &&
    path[6] === "movements" &&
    path[7] === "decode";

  if (!isHistoryIndex && !isMovementDecode && !isSolanaTrace) {
    return Response.json({ message: "Unknown API endpoint." }, { status: 404 });
  }

  if (!(request.headers.get("content-type") ?? "").toLowerCase().includes("application/json")) {
    return Response.json(
      { message: "A JSON request body is required." },
      { status: 415 },
    );
  }

  let body: string;
  try {
    body = await request.text();
    if (new TextEncoder().encode(body).byteLength > 1024) {
      return Response.json(
        { message: "Request body is too large." },
        { status: 413 },
      );
    }
    const parsed: unknown = JSON.parse(body);
    if (isSolanaTrace) {
      const value = parsed as Record<string, unknown>;
      const depth = value.max_depth ?? 2;
      const edges = value.max_edges ?? 50;
      if (
        !parsed ||
        typeof parsed !== "object" ||
        Array.isArray(parsed) ||
        Object.keys(value).some((key) => key !== "max_depth" && key !== "max_edges") ||
        typeof depth !== "number" || !Number.isInteger(depth) || depth < 1 || depth > 4 ||
        typeof edges !== "number" || !Number.isInteger(edges) || edges < 1 || edges > 100
      ) {
        return Response.json({ message: "Invalid trace options." }, { status: 400 });
      }
    } else {
    if (
      !parsed ||
      typeof parsed !== "object" ||
      Array.isArray(parsed) ||
      Object.keys(parsed).some((key) => key !== "limit")
    ) {
      return Response.json(
        { message: "A JSON object containing only the limit field is required." },
        { status: 400 },
      );
    }
    const limit = (parsed as { limit?: unknown }).limit;
    const maximum = isHistoryIndex ? 1000 : 100;
    if (
      limit !== undefined &&
      (typeof limit !== "number" ||
        !Number.isInteger(limit) ||
        limit < 1 ||
        limit > maximum)
    ) {
      return Response.json(
        { message: "The requested batch limit is outside the allowed range." },
        { status: 400 },
      );
    }
    }
  } catch {
    return Response.json(
      { message: "Invalid JSON request body." },
      { status: 400 },
    );
  }

  try {
    const upstream = await fetch(`${backendUrl()}/${endpoint}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body,
      cache: "no-store",
      signal: AbortSignal.any([request.signal, AbortSignal.timeout(55000)]),
    });
    return new Response(await upstream.text(), {
      status: upstream.status,
      headers: {
        "Content-Type":
          upstream.headers.get("Content-Type") ?? "application/json",
        "Cache-Control": "no-store",
      },
    });
  } catch {
    return Response.json(
      { message: "The data service could not be reached. Please try again." },
      { status: 503 },
    );
  }
}
