import { spawn } from "node:child_process";
import { once } from "node:events";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const ROOT = path.resolve(__dirname, "../../..");

export const PG_HOST = process.env.HTTPGRES_TEST_PG_HOST || "127.0.0.1";
export const PG_PORT = process.env.HTTPGRES_TEST_PG_PORT || "5432";
export const GATEWAY_PORT = process.env.HTTPGRES_TEST_GATEWAY_PORT || "18190";
export const ENDPOINT = `http://127.0.0.1:${GATEWAY_PORT}`;
export const WS_HOST = `127.0.0.1:${GATEWAY_PORT}`;
export const DATABASE_URL = `postgresql://httpgres_a:password_a@${PG_HOST}/db_a`;

export async function waitHealthy(url = ENDPOINT, attempts = 40) {
  for (let i = 0; i < attempts; i++) {
    try {
      const res = await fetch(`${url}/health`);
      if (res.ok) return;
    } catch {
      // retry
    }
    await delay(250);
  }
  throw new Error("gateway did not become healthy");
}

export function spawnGateway() {
  const bin = path.join(ROOT, "target/debug/httpgres");
  const gateway = spawn(
    bin,
    [
      "--listen-addr",
      `127.0.0.1:${GATEWAY_PORT}`,
      "--upstream-host",
      PG_HOST,
      "--upstream-port",
      PG_PORT,
    ],
    { cwd: ROOT, stdio: ["ignore", "pipe", "pipe"] },
  );
  gateway.stderr.on("data", () => {});
  return gateway;
}

export async function stopGateway(gateway) {
  if (gateway && !gateway.killed) {
    gateway.kill("SIGTERM");
    await once(gateway, "exit").catch(() => {});
  }
}
