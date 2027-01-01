// Runs the reader away from the page. It asks the module what to do next, reads that part of the
// file, and answers the page between two steps. The module imports nothing, so it can't send
// anything, and this script loads nothing but the module.

/** How often the page hears about the work, in milliseconds. */
const PAUSE = 100;

/** The module's memory and its three functions. */
let module;
async function start() {
  const response = await fetch(new URL('./hgvs-vcf.wasm', import.meta.url));
  if (!response.ok) throw new Error(`hgvs-vcf.wasm answered with ${response.status}`);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  module = instance.exports;
}
// The page may send its first message before the module is there, so nothing here waits for it.
const started = start();
started.catch(() => {});

const encoder = new TextEncoder();
const decoder = new TextDecoder();

class Fault extends Error {
  constructor(fault) {
    super(fault.message);
    this.fault = fault;
  }
}

const replaced = () => new Fault({ code: 'replaced', message: 'Something else was asked meanwhile.' });

function send(bytes, isPiece) {
  const { memory, room, call, answer } = module;
  const at = room(bytes.length);
  new Uint8Array(memory.buffer, at, bytes.length).set(bytes);
  const length = call(isPiece);
  const found = JSON.parse(decoder.decode(new Uint8Array(memory.buffer, answer(), length)));
  if (found.fault) throw new Fault(found.fault);
  return found.ok;
}

const ask = (what, more) => send(encoder.encode(JSON.stringify({ do: what, ...more })), false);

let file;
// The request that installed the current question. A refusal leaves it alone.
let question;
let isWorking = false;
let told = 0;
/** What the page heard last, as text. */
let last;

/**
 * Calls that the module can't answer yet. Each looks again after every step, and answers when it
 * has something. Those that share a queue use the same place in the module, so each waits until the
 * one before it has its answer.
 */
let waiting = [];

/** @param queue `text` for what reads rows again, or else the name of the call */
function wait(message, queue, look) {
  waiting.push({ message, queue, look });
}

function settle(waiter, error, found, transfer) {
  waiting = waiting.filter((other) => other !== waiter);
  const { id } = waiter.message;
  if (!error) return postMessage({ id, question, ok: found }, transfer);
  if (!(error instanceof Fault)) throw error;
  postMessage({ id, question, fault: error.fault });
}

function drop(isOld, error = replaced()) {
  for (const waiter of waiting.filter(isOld)) settle(waiter, error);
}

/** Whether one of them got its answer. The next in its queue may then have given the module work. */
function serve() {
  const queues = new Set();
  const before = waiting.length;
  for (const waiter of waiting) {
    if (queues.has(waiter.queue)) continue;
    let found;
    try {
      found = waiter.look();
    } catch (error) {
      settle(waiter, error);
      continue;
    }
    if (found === undefined || found === null) queues.add(waiter.queue);
    else settle(waiter, null, found, found.bytes && [found.bytes.buffer]);
  }
  return waiting.length < before;
}

/** The calls about one row that the reading hasn't come to, and `my_notes` behind a note among them.
 *  They hold up nothing else, and no new question ends them. */
let ahead = [];

/** Queue lines without starting a waiting save until every note that's ready has been written. */
function meet() {
  const before = ahead;
  ahead = [];
  for (const message of before) {
    const isHeld = ahead.some(({ do: what }) => what === 'set_note');
    if (message.do === 'my_notes' ? isHeld : !ask('knows_row', { row: message.row })) ahead.push(message);
    else answer(message);
  }
}

function answer(message) {
  try {
    if (message.do in waits) waits[message.do](message);
    else {
      const ok = calls[message.do](message) ?? null;
      // A read or write in progress can delay the next update beyond this answer.
      if (message.do === 'set_note' || message.do === 'confirm_saved') tell(true);
      postMessage({ id: message.id, ok });
    }
  } catch (error) {
    if (!(error instanceof Fault)) throw error;
    postMessage({ id: message.id, question, fault: error.fault });
  }
}

const calls = {
  step_view: ({ view, action, counts }) => ask('step_view', { view, action, counts }),
  viewer_words: () => ask('viewer_words'),
  present_variant: ({ variant }) => ask('present_variant', { variant }),
  present_frequency: ({ reply = null }) => ask('present_frequency', { reply: JSON.stringify(reply) }),
  columns: () => ask('columns'),
  read_filter: ({ text }) => ask('read_filter', { text }),
  write_condition: ({ condition }) => ask('write_condition', { condition }),
  next_lookup({ most }) {
    const batch = ask('next_lookup', { most, now: Date.now() });
    // The page stops asking now. It has to hear that a saved file needs nothing, or it would be no
    // news when the file needs something again.
    if (!batch) tell(true);
    return batch;
  },
  reply: ({ batch, status, body, wait }) => ask('reply', { id: batch, status, body, wait, now: Date.now() }),
  lose: ({ batch, message }) => ask('lose', { id: batch, message, now: Date.now() }),
  try_now: () => ask('try_again'),
  set_note: ({ row, alt, text }) => ask('set_note', { row, alt, text }),
  my_notes: () => ask('my_notes'),
  confirm_saved: ({ save, target }) => ask('confirm_saved', { save, target }),
  stop_saving({ save }) {
    drop(({ message }) => message.save === save);
    ask('stop_saving', { save });
  },
};

const waits = {
  open(message) {
    file = message.file;
    ask('open', { size: file.size, assembly: message.assembly, overHeader: message.overHeader, ask: message.ask });
    question = message.id;
    wait(message, 'open', () => ask('header'));
  },
  read(message) {
    wait(message, 'read', () => {
      const state = file && ask('state');
      return state?.isRead && state.hasCaughtUp ? ask('progress') : null;
    });
  },
  ask(message) {
    ask('ask', { ask: message.ask });
    question = message.id;
    last = undefined;
    drop(({ queue, message: { do: what } }) => queue !== 'open' && queue !== 'read' && what !== 'line');
    wait(message, 'ask', () => (ask('state').hasCaughtUp ? ask('progress') : null));
  },
  page(message) {
    drop((waiter) => waiter.message.do === 'page');
    wait(message, 'text', () => ask('page', { from: message.from, count: message.count, noted: message.noted }));
  },
  line(message) {
    wait(message, 'text', () => ask('line', { row: message.row }));
  },
  choices(message) {
    const { field, search, most } = message;
    wait(message, 'choices', () => ask('choices', { field, search, most }));
  },
  counts(message) {
    const { filters, within } = message;
    drop(({ queue }) => queue === 'counts');
    wait(message, 'counts', () => ask('counts', { filters, within }));
  },
  diagram({ kind, within, who, ...message }) {
    const queue = `diagram:${kind}`;
    drop((waiter) => waiter.queue === queue);
    wait({ kind, within, who, ...message }, queue, () => ask('diagram', { kind, within, who }));
  },
  to_save(message) {
    const { format, columns, withHiddenNotes } = message;
    wait(message, 'to_save', () => ask('to_save', { format, columns, withHiddenNotes }));
  },
  save(message) {
    const { save, format, columns, withHiddenNotes } = message;
    wait(message, 'start', () => ask('save', { save, format, columns, withHiddenNotes }));
  },
  next_saved(message) {
    wait(message, 'save', () => {
      const found = ask('next_saved', { save: message.save });
      return found && { bytes: found.bytes ? Uint8Array.from(found.bytes) : encoder.encode(found.text), done: found.done };
    });
  },
};

/** Ends the wait for a service that gave no answer, and with it wakes the page. */
let alarm;
function setAlarm(again) {
  clearTimeout(alarm);
  if (!again) return;
  // A timer can't wait longer than this. Then it only looks at the time.
  const wait = Math.min(Math.max(again - Date.now(), 0), 2 ** 31 - 1);
  alarm = setTimeout(async () => {
    try {
      ask('try_again', { now: Date.now() });
      // Only a step finds out whether a saved file needs lookups now. Then the page hears of both.
      await work();
    } catch (error) {
      stop(error);
    }
  }, wait);
}

function tell(isLast) {
  const now = performance.now();
  if (!file || (!isLast && now - told < PAUSE)) return;
  told = now;
  const progress = ask('progress');
  if (isLast) setAlarm(progress?.held?.again);
  const text = JSON.stringify(progress);
  if (!progress || text === last) return;
  last = text;
  postMessage({ question, progress });
}

/** Lets messages from the page in between two steps. */
const { port1, port2 } = new MessageChannel();
const breathe = () =>
  new Promise((done) => {
    port1.onmessage = done;
    port2.postMessage(null);
  });

/** The queue whose first call fails when the module can't have its part of the file. */
const QUEUES = { view: 'text', saving: 'save' };

async function read({ from, to, why }) {
  let bytes;
  try {
    bytes = new Uint8Array(await file.slice(from, to).arrayBuffer());
  } catch {
    const { isRead } = ask('state');
    try {
      return ask('lose_file', { message: "This file can't be read any more. Open it again." });
    } catch (error) {
      if (!(error instanceof Fault)) throw error;
      // Once the file was read to its end, only its rows and a saved file need it again.
      return drop(({ queue }) => !isRead || queue === 'text' || queue === 'save', error);
    }
  }
  try {
    send(bytes, true);
  } catch (error) {
    if (!(error instanceof Fault)) throw error;
    if (why === 'scan') return drop(({ queue }) => queue === 'open' || queue === 'read' || queue === 'save', error);
    const first = waiting.find(({ queue }) => queue === QUEUES[why]);
    if (first) settle(first, error);
  }
}

async function work() {
  if (isWorking || !file) return;
  isWorking = true;
  try {
    for (;;) {
      const step = ask('step');
      if (step === 'idle') {
        if (serve()) continue;
        break;
      }
      if (step === 'busy') await breathe();
      else await read(step.read);
      meet();
      serve();
      tell(false);
    }
    tell(true);
  } finally {
    isWorking = false;
  }
}

/** The module can't go on after this, so the page must close it. */
function stop(error) {
  if (error instanceof WebAssembly.RuntimeError || error instanceof RangeError) {
    const message = 'The reader stopped, most likely because the file needs more memory than this browser gives to a page.';
    return postMessage({ stopped: { code: 'out_of_memory', message } });
  }
  const stopped = module
    ? { code: 'io_error', message: `The reader stopped: ${error.message}` }
    : { code: 'load_failed', message: `The reader couldn't be loaded: ${error.message}` };
  postMessage({ stopped });
}

self.onmessage = async ({ data }) => {
  try {
    await started;
    if (['line', 'set_note', 'my_notes'].includes(data.do)) {
      ahead.push(data);
      meet();
    } else answer(data);
    serve();
    await work();
  } catch (error) {
    stop(error);
  }
};
