import { parentPort, workerData } from "node:worker_threads";
import { createClient } from "hgvs-sh";

const { url, mode, variant, count } = workerData;
const client = createClient({ url, maxRetries: 0 });

try {
  if (mode === "batch") {
    const out = [];
    for (let i = 0; i < count; i += 1) {
      const res = await client.parse(variant);
      out.push(res.hgvs);
    }
    parentPort.postMessage({ ok: true, results: out });
  } else if (mode === "slow") {
    parentPort.postMessage({ started: true });
    const res = await client.parse(variant);
    parentPort.postMessage({ ok: true, hgvs: res.hgvs });
  }
} catch (err) {
  parentPort.postMessage({
    ok: false,
    name: err?.name,
    code: err?.code,
    message: err?.message,
  });
} finally {
  client.close();
}
