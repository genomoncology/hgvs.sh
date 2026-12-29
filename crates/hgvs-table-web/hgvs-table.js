// What a page uses. hgvs-table.d.ts describes it. The work happens in hgvs-table-worker.js.

export class TableError extends Error {
  constructor({ code, message, ...more }) {
    super(message);
    this.name = 'TableError';
    this.code = code;
    Object.assign(this, more);
  }
}

/** What a `Retry-After` header asks for, in milliseconds. It holds seconds or a date. */
const toWait = (header) => {
  const seconds = Number(header || NaN);
  const wait = Number.isNaN(seconds) ? Date.parse(header) - Date.now() : seconds * 1000;
  return wait > 0 ? Math.min(Math.ceil(wait), Number.MAX_SAFE_INTEGER / 2) : undefined;
};

/** A worker that answers each message by its number. */
class Reader {
  #worker = new Worker(new URL('./hgvs-table-worker.js', import.meta.url), { type: 'module' });
  #open = new Map();
  #last = 0;
  #end;

  constructor() {
    this.#worker.onmessage = ({ data }) => {
      if (data.stopped) return this.stop(new TableError(data.stopped));
      const { yes, no } = this.#open.get(data.id);
      this.#open.delete(data.id);
      if (data.fault) no(new TableError(data.fault));
      else yes(data.ok);
    };
    this.#worker.onerror = (event) => {
      event.preventDefault?.();
      const message = `The reader couldn't be loaded: ${event.message || "its files didn't arrive"}`;
      this.stop(new TableError({ code: 'load_failed', message }));
    };
  }

  ask(what, more) {
    if (this.#end) return Promise.reject(this.#end);
    return new Promise((yes, no) => {
      this.#open.set(++this.#last, { yes, no });
      this.#worker.postMessage({ id: this.#last, do: what, ...more });
    });
  }

  /** Every open call and every later one fails for this reason. */
  stop(reason) {
    if (this.#end) return;
    this.#end = reason;
    this.#worker.terminate();
    for (const { no } of this.#open.values()) no(reason);
    this.#open.clear();
  }
}

export async function openTable(file, { assembly, isCsv = /\.csv$/i.test(file.name ?? '') } = {}) {
  const bytes = typeof file === 'string' ? new TextEncoder().encode(file) : new Uint8Array(await file.arrayBuffer());
  const reader = new Reader();
  try {
    return new Table(reader, await reader.ask('open', { bytes, isCsv, assembly }));
  } catch (error) {
    reader.stop(error);
    throw error;
  }
}

class Table {
  #reader;

  constructor(reader, sheets) {
    this.#reader = reader;
    this.sheets = sheets;
  }

  async plan(choices = {}) {
    const { sheet, tables = [] } = choices;
    const plan = await this.#reader.ask('plan', {
      choices: { sheet: sheet === undefined ? sheet : String(sheet), tables: tables.map((table) => table ?? null) },
    });
    this.sheets = plan.sheets;
    return plan;
  }

  question(to) {
    return this.#reader.ask('question', { to });
  }

  pending(start, count) {
    return this.#reader.ask('pending', { start, count });
  }

  agree(row) {
    return this.#reader.ask('agree', { row });
  }

  async nextLookup({ row, most } = {}) {
    const reader = this.#reader;
    const { isDone, id: request, ...lookup } = await reader.ask('next_request', { row, most });
    if (isDone) return null;
    return {
      ...lookup,
      reply: (status, body, retryAfter) => reader.ask('reply', { request, status, body, wait: toWait(retryAfter) }),
      failed: (message) => reader.ask('lose', { request, message: message && String(message) }),
      stop: () => reader.ask('stop', { request }),
    };
  }

  progress() {
    return this.#reader.ask('progress');
  }

  retry() {
    return this.#reader.ask('retry');
  }

  reasons() {
    return this.#reader.ask('reasons');
  }

  rows(which = {}) {
    return this.#reader.ask('rows', { which });
  }

  differences() {
    return this.#reader.ask('differences');
  }

  summary() {
    return this.#reader.ask('summary');
  }

  correct(row, text) {
    return this.#reader.ask('correct', { row, text });
  }

  save({ as } = {}) {
    return this.#reader.ask('save', { as });
  }

  takeFile() {
    return this.#reader.ask('take_file');
  }

  written() {
    return this.#reader.ask('written');
  }

  close() {
    this.#reader.stop(new TableError({ code: 'closed', message: 'The table is closed.' }));
  }
}
