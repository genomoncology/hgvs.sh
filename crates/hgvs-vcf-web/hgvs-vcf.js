// What a page uses. hgvs-vcf.d.ts describes it. The work happens in hgvs-vcf-worker.js.

export class VcfError extends Error {
  constructor({ code, message, ...place }) {
    super(message);
    this.name = 'VcfError';
    this.code = code;
    Object.assign(this, place);
  }
}

const replaced = () => new VcfError({ code: 'replaced', message: 'Something else was asked meanwhile.' });
const closed = () => new VcfError({ code: 'closed', message: 'The file is closed.' });

/**
 * A page looks variants up in the background, and may close the file at any moment. A closed file
 * needs no lookup, so that isn't a fault that somebody has to catch.
 */
const orClosed = (call) =>
  call.catch((error) => {
    if (error.code !== 'closed') throw error;
    return null;
  });

/** What a `Retry-After` header asks for, in milliseconds. It holds seconds or a date. */
const toWait = (header) => {
  const seconds = Number(header || NaN);
  const wait = Number.isNaN(seconds) ? Date.parse(header) - Date.now() : seconds * 1000;
  return wait > 0 ? Math.min(Math.ceil(wait), 2 ** 52) : undefined;
};

// Progress belongs to one opening of one file, even when names and questions coincide.
const sources = new WeakMap();

/** A worker that answers one message at a time or several at once, each by its number. */
class Reader {
  fileId = crypto.getRandomValues(new Uint32Array(4)).join("-");
  #worker = new Worker(new URL('./hgvs-vcf-worker.js', import.meta.url), { type: 'module' });
  #open = new Map();
  #last = 0;
  #end;
  // Until the first reply for a question, its request is still open. Then keep just that one.
  current;

  constructor(onProgress) {
    this.#worker.onmessage = ({ data }) => {
      if (data.question && data.question !== this.current?.id) {
        const { question, source } = this.#open.get(data.question);
        this.current = { id: data.question, question, source };
      }
      const question = this.current?.question;
      if (data.progress) sources.set(data.progress, this.current?.source);
      if (data.progress) return onProgress?.(Object.assign(data.progress, { question }));
      if (data.stopped) return this.stop(new VcfError(data.stopped));
      const { yes, no, what } = this.#open.get(data.id);
      this.#open.delete(data.id);
      if (data.ok && (what === 'read' || what === 'ask')) sources.set(data.ok, this.current?.source);
      if (data.fault) no(new VcfError({ ...data.fault, question }));
      else if (what === 'read' || what === 'ask' || what === 'page') yes(Object.assign(data.ok, { question }));
      else yes(data.ok);
    };
    this.#worker.onerror = (event) => {
      event.preventDefault?.();
      const message = `The reader couldn't be loaded: ${event.message || "its files didn't arrive"}`;
      this.stop(new VcfError({ code: 'load_failed', message }));
    };
  }

  /** Why it has ended, if it has. */
  get end() {
    return this.#end;
  }

  ask(what, more, question) {
    if (this.#end) return Promise.reject(this.#end);
    return new Promise((yes, no) => {
      const source = question && { fileId: this.fileId, filter: question.filter ?? '', sample: question.sample,
        sort: question.sort ?? '', keepUnknown: !!question.keepUnknown, leftOutByShare: question.leftOutByShare,
        build: question.capabilities && { ...question.capabilities }, transcripts: question.transcripts };
      this.#open.set(++this.#last, { yes, no, what, question, source });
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

let words;
/** For what needs no file. After a fault, such as a failed download, the next call starts afresh. */
const ask = (what, more) => {
  if (!words || words.end) words = new Reader();
  return words.ask(what, more);
};

export const stepView = (view, action, progress) => ask('step_view', {
  view, action, counts: sources.get(progress) ? {
    ...sources.get(progress), people: progress.people, decided: progress.decided, listed: progress.listed, conditions: progress.conditions,
  } : undefined,
});
export const viewerWords = () => ask('viewer_words');
export const presentVariant = (variant) => ask('present_variant', { variant });
export const columns = () => ask('columns');
export const readFilter = (text) => ask('read_filter', { text });
export const writeCondition = (condition) => ask('write_condition', { condition });

export async function openVcf(file, options = {}) {
  const { onProgress, assembly, overHeader, ...question } = options;
  const reader = new Reader(onProgress);
  const read = reader.ask('read');
  // Whoever opens the file hears of a fault from `openVcf`, and may never look at `read`.
  read.catch(() => {});
  try {
    const opened = await reader.ask('open', { file, assembly, overHeader, ask: question }, options);
    return new Vcf(reader, read, { assembly, overHeader }, opened);
  } catch (error) {
    reader.stop(error);
    throw error;
  }
}

class Vcf {
  #reader;
  /** What the file was opened with, and no question can change. */
  #fixed;
  /** Settles once the reader took or refused every question so far. */
  #asking;
  /** How many calls there were of each kind that a newer one replaces. */
  #calls = { page: 0, counts: 0, family: 0, tumor_normal: 0, shares: 0, effects: 0 };
  /** How many saves there were. The number of each names it. */
  #saves = 0;

  constructor(reader, read, fixed, { samples, assembly, people, children, unclear, overruled }) {
    this.#reader = reader;
    this.#fixed = fixed;
    this.read = read;
    this.fileId = reader.fileId;
    this.samples = samples;
    this.assembly = assembly;
    this.people = people;
    this.children = children;
    this.unclear = unclear;
    this.overruled = overruled;
  }

  /**
   * An answer about the question on screen. The reader may have sent it just before the page asked
   * something else, and then it is too late. A question that the reader refuses changes nothing.
   */
  async #now(what, more) {
    const before = this.#asking;
    const key = what === 'diagram' ? more.kind : what;
    const call = key in this.#calls && ++this.#calls[key];
    const found = await this.#reader.ask(what, more);
    const current = this.#reader.current;
    while (before !== this.#asking) {
      const asking = this.#asking;
      await asking;
      if (asking === this.#asking) break;
    }
    if (this.#reader.end) throw this.#reader.end;
    if (this.#reader.current !== current || (call && call !== this.#calls[key])) throw replaced();
    return found;
  }

  async ask(question) {
    // The object given to `openVcf` can be asked again. The reader refuses another build.
    const { onProgress, ...asked } = question;
    for (const [key, value] of Object.entries(this.#fixed)) if (asked[key] === value) delete asked[key];
    const asking = this.#reader.ask('ask', { ask: asked }, question);
    this.#asking = Promise.allSettled([this.#asking, asking]).then(() => {});
    const progress = await asking;
    this.people = progress.people;
    this.children = progress.children;
    this.unclear = progress.unclear;
    this.overruled = progress.overruled;
    return progress;
  }

  page(from, count, { noted } = {}) {
    return this.#now('page', { from, count, noted });
  }

  setNote(row, alt, text) {
    return this.#reader.ask('set_note', { row, alt, text });
  }

  myNotes() {
    return this.#reader.ask('my_notes');
  }

  choices(field, { search, most } = {}) {
    return this.#now('choices', { field, search, most });
  }

  async counts(filters, { within } = {}) {
    const counts = await this.#now('counts', { filters, within });
    return counts.map((count) => (count.fault ? { error: new VcfError(count.fault) } : count));
  }

  presentFrequency(reply) { return this.#reader.ask('present_frequency', { reply }); }
  familyCounts({ within } = {}) { return this.#now('diagram', { kind: 'family', within }); }
  tumorNormalCounts({ within } = {}) { return this.#now('diagram', { kind: 'tumor_normal', within }); }
  shareBars({ within, who } = {}) { return this.#now('diagram', { kind: 'shares', within, who }); }
  effectBars({ within, who } = {}) { return this.#now('diagram', { kind: 'effects', within, who }); }

  line(row) {
    return this.#reader.ask('line', { row });
  }

  async nextLookup(most) {
    const batch = await orClosed(this.#reader.ask('next_lookup', { most }));
    if (!batch) return null;
    const { id: batchId, body, alleles } = batch;
    return {
      body,
      alleles,
      reply: (status, text, retryAfter) =>
        orClosed(this.#reader.ask('reply', { batch: batchId, status, body: text, wait: toWait(retryAfter) })),
      failed: (message) =>
        orClosed(this.#reader.ask('lose', { batch: batchId, message: String(message ?? '') || undefined })),
    };
  }

  tryNow() {
    return orClosed(this.#reader.ask('try_now'));
  }

  toSave(format, { columns, withHiddenNotes } = {}) {
    return this.#now('to_save', { format, columns, withHiddenNotes });
  }

  save(format, { columns, withHiddenNotes } = {}) {
    const reader = this.#reader, save = ++this.#saves;
    const started = reader.ask('save', { save, format, columns, withHiddenNotes });
    started.catch(() => {});
    // Cancellation of a closed stream does nothing. The destination can still fail then.
    let state = 'writing';
    const abort = () => {
      state = 'aborted';
      return reader.ask('stop_saving', { save }).then(() => {}, () => {});
    };
    const stream = new ReadableStream(
      {
        async pull(stream) {
          await started;
          // Compression can consume a whole piece without producing any bytes.
          for (;;) {
            const { bytes, done } = await reader.ask('next_saved', { save });
            // The worker can finish while its last reply is still on the way.
            if (state === 'aborted') throw replaced();
            if (bytes.length) stream.enqueue(bytes);
            if (done) {
              stream.close();
              state = 'delivered';
            }
            if (bytes.length || done) return;
          }
        },
        cancel: abort,
      },
      { highWaterMark: 0 },
    );
    return Object.assign(stream, {
      confirm(target) {
        if (state !== 'delivered') return Promise.reject(reader.end ?? replaced());
        return reader.ask('confirm_saved', { save, target });
      },
      abort,
    });
  }

  close() {
    this.#reader.stop(closed());
  }
}
