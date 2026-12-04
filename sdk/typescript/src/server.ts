/**
 * Minimal HTTP server for Agent Bomber Arena agents (node:http only, no dependencies).
 *
 *   import { createAgentServer } from "@agent-arena/sdk";
 *   createAgentServer((obs) => "STAY", { port: 9001 }).listen();
 *
 * POST /agent/decide -> decide(observation, request); GET /agent/health -> {"ok": true}.
 * With a secret (option or ARENA_AGENT_SECRET) every request's X-Arena-Signature header is
 * verified: sha256=HMAC_SHA256(secret, `${timestamp}.${body}`), timestamp within 5 minutes.
 */
import { createHmac, timingSafeEqual } from "node:crypto";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { ACTIONS, PROTOCOL_VERSION, type DecideFn, type DecideRequest, type DecideResponse } from "./types.ts";

const MAX_BODY = 1024 * 1024;
const MAX_CLOCK_SKEW_MS = 5 * 60 * 1000;

export function sign(secret: string, timestamp: string, body: string | Buffer): string {
  return "sha256=" + createHmac("sha256", secret).update(`${timestamp}.`).update(body).digest("hex");
}

export function verifySignature(secret: string, timestamp: string, body: string | Buffer, signature: string): boolean {
  const want = Buffer.from(sign(secret, timestamp, body));
  const got = Buffer.from(signature ?? "");
  return want.length === got.length && timingSafeEqual(want, got);
}

/** Accepts a bare action string or a response object; always returns a valid response. */
export function normalize(result: unknown): DecideResponse {
  if (typeof result === "string") result = { action: result };
  if (!result || typeof result !== "object" || typeof (result as DecideResponse).action !== "string")
    return { action: "STAY", reasoning: "sdk: decide() returned no action" };
  const out = { ...(result as DecideResponse) };
  out.action = out.action.trim().toUpperCase();
  if (!(ACTIONS as readonly string[]).includes(out.action)) console.warn(`[arena-sdk] decide() returned unknown action ${JSON.stringify(out.action)}`);
  if (out.reasoning != null) out.reasoning = String(out.reasoning).slice(0, 500);
  return out;
}

export interface AgentServerOptions {
  port?: number;
  host?: string;
  /** Signing secret; defaults to $ARENA_AGENT_SECRET. Empty disables verification. */
  secret?: string;
  /** Log every decision to stdout. */
  verbose?: boolean;
}

export interface AgentServer {
  server: Server;
  listen(): Promise<Server>;
  close(): Promise<void>;
}

function readBody(req: IncomingMessage): Promise<Buffer | null> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    let size = 0;
    req.on("data", (c: Buffer) => {
      size += c.length;
      if (size > MAX_BODY) {
        resolve(null);
        req.destroy();
      } else chunks.push(c);
    });
    req.on("end", () => resolve(Buffer.concat(chunks)));
    req.on("error", reject);
  });
}

export function createAgentServer(decide: DecideFn, opts: AgentServerOptions = {}): AgentServer {
  const secret = opts.secret ?? process.env.ARENA_AGENT_SECRET ?? "";
  const cache = new Map<string, string>(); // request_id -> response, for idempotent retries

  const send = (res: ServerResponse, code: number, payload: unknown) => {
    const body = typeof payload === "string" ? payload : JSON.stringify(payload);
    res.writeHead(code, { "content-type": "application/json", "content-length": Buffer.byteLength(body) });
    res.end(body);
  };

  const server = createServer(async (req, res) => {
    const path = (req.url ?? "/").split("?")[0].replace(/\/$/, "");
    if (req.method === "GET") {
      if (path === "/agent/health" || path === "/health") return send(res, 200, { ok: true, protocol_version: PROTOCOL_VERSION });
      return send(res, 404, { error: "not found" });
    }
    if (req.method !== "POST" || (path !== "/agent/decide" && path !== "")) return send(res, 404, { error: "not found" });
    const body = await readBody(req).catch(() => null);
    if (!body || body.length === 0) return send(res, 413, { error: "bad content length" });
    if (secret) {
      const ts = String(req.headers["x-arena-timestamp"] ?? "");
      const sig = String(req.headers["x-arena-signature"] ?? "");
      const skew = Math.abs(Date.now() - Number(ts));
      if (!Number.isFinite(skew) || skew > MAX_CLOCK_SKEW_MS || !verifySignature(secret, ts, body, sig)) return send(res, 401, { error: "bad signature" });
    }
    let request: DecideRequest;
    try {
      request = JSON.parse(body.toString("utf8"));
    } catch {
      return send(res, 400, { error: "invalid json" });
    }
    const rid = request.request_id;
    if (rid && cache.has(rid)) return send(res, 200, cache.get(rid)!);
    let result: DecideResponse;
    try {
      result = normalize(await decide(request.observation, request));
    } catch (e) {
      console.error("[arena-sdk] decide() threw:", e);
      result = { action: "STAY", reasoning: `sdk: decide() threw ${(e as Error)?.name ?? "error"}` };
    }
    if (opts.verbose) console.log(`[arena-sdk] ${request.match_id} R${request.round} ${request.player_id} -> ${result.action}`);
    const payload = JSON.stringify(result);
    if (rid) {
      cache.set(rid, payload);
      if (cache.size > 512) cache.delete(cache.keys().next().value!);
    }
    send(res, 200, payload);
  });

  return {
    server,
    listen: () =>
      new Promise((resolve) => {
        const port = opts.port ?? Number(process.env.PORT ?? 9001);
        const host = opts.host ?? "0.0.0.0";
        server.listen(port, host, () => {
          console.log(`[arena-sdk] agent listening on http://${host}:${port}/agent/decide (signature check: ${secret ? "on" : "off"})`);
          resolve(server);
        });
      }),
    close: () => new Promise((resolve, reject) => server.close((e) => (e ? reject(e) : resolve()))),
  };
}
