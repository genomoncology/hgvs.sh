import { parentPort, workerData } from "node:worker_threads";
import { createClient, openVcf } from "hgvs-sh";

const { url, mode, variant, count } = workerData;
const client = mode === "file" ? null : createClient({ url, maxRetries: 0 });

try {
  if (mode === "file") {
    const v = await openVcf(workerData.path, { lookup: false });
    const answer = await v.count();
    if (workerData.running) v.rows();
    parentPort.postMessage(answer);
    if (workerData.hold) parentPort.on("message", () => v.close());
  } else if (mode === "batch") {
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
  client?.close();
}
