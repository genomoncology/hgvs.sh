// Reads the table away from the page. It asks the module what to do next, and answers the page
// between two steps. The module imports nothing, so it can't send anything, and this script loads
// nothing but the module.

/** The module's memory and its functions. */
let module;
async function start() {
  const response = await fetch(new URL('./hgvs-table.wasm', import.meta.url));
  if (!response.ok) throw new Error(`hgvs-table.wasm answered with ${response.status}`);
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

function send(bytes, isFile) {
  const { memory, table_room, table_call, table_answer } = module;
  const at = table_room(bytes.length);
  new Uint8Array(memory.buffer, at, bytes.length).set(bytes);
  const length = table_call(isFile);
  const found = JSON.parse(decoder.decode(new Uint8Array(memory.buffer, table_answer(), length)));
  if (found.fault) throw new Fault(found.fault);
  return found.ok;
}

const ask = (what, more) => send(encoder.encode(JSON.stringify({ do: what, ...more })), false);

/** Calls that the module can't answer yet. Each looks again after every step. */
let waiting = [];

function settle(waiter, error, found, transfer) {
  waiting = waiting.filter((other) => other !== waiter);
  const { id } = waiter.message;
  if (!error) return postMessage({ id, ok: found }, transfer ?? []);
  if (!(error instanceof Fault)) throw error;
  postMessage({ id, fault: error.fault });
}

/** Another choice ends the calls before it that still wait. */
function drop(...kinds) {
  const error = new Fault({ code: 'replaced', message: 'Something else was asked meanwhile.' });
  for (const waiter of waiting.filter(({ message }) => kinds.includes(message.do))) settle(waiter, error);
}

/** Whether one of them got its answer. That can be what another one waited for. */
function serve() {
  const before = waiting.length;
  for (const waiter of [...waiting]) {
    if (!waiting.includes(waiter)) continue;
    let found;
    try {
      found = waiter.look();
    } catch (error) {
      settle(waiter, error);
      continue;
    }
    if (found !== undefined && found !== null) settle(waiter, null, found, found.bytes && [found.bytes.buffer]);
  }
  return waiting.length < before;
}

/** Looks again when the service may be asked again. */
let alarm;
function setAlarm(wait) {
  clearTimeout(alarm);
  // A timer can't wait longer than this. Then it only looks at the time.
  alarm = setTimeout(() => run(() => {}), Math.min(wait, 2 ** 31 - 1));
}

/** What gets its answer at once. */
const calls = {
  reply: ({ request, status, body, wait }) => ask('reply', { id: request, status, body, wait, now: Date.now() }),
  lose: ({ request, message }) => ask('lose', { id: request, message, now: Date.now() }),
  stop: ({ request }) => ask('stop', { id: request }),
  retry: () => ask('retry'),
  agree: ({ row }) => ask('agree', { row }),
  take_file: () => ask('take_file'),
};

/** What can need some steps first. */
const looks = {
  open({ bytes, isCsv, assembly }) {
    send(bytes, true);
    ask('open', { isCsv, assembly, today: new Date().toISOString().slice(0, 10) });
    return () => ask('opened');
  },
  plan({ choices }) {
    ask('plan', { choices });
    drop('plan', 'save');
    return () => ask('planned');
  },
  question: ({ to }) => () => ask('question', { to }),
  pending: ({ start, count }) => () => ask('pending', { start, count }),
  next_request({ row, most }) {
    return () => {
      const next = ask('next_request', { row, most, now: Date.now() });
      if (next?.wait) setAlarm(next.wait);
      if (next === 'done') return { isDone: true };
      return next?.request;
    };
  },
  correct: ({ row, text }) => () => ask('correct', { row, text }),
  progress: () => () => ask('progress'),
  rows: ({ which }) => () => ask('rows', which),
  reasons: () => () => ask('reasons'),
  differences: () => () => ask('differences'),
  summary: () => () => ask('summary'),
  written: () => () => ask('written'),
  save({ as }) {
    drop('save');
    let isBegun = false;
    return () => {
      isBegun ||= Boolean(ask('save', { as }));
      const saved = isBegun && ask('saved');
      if (!saved) return null;
      const { length, ...more } = saved;
      const { memory, table_file } = module;
      return { ...more, bytes: new Uint8Array(memory.buffer, table_file(), length).slice() };
    };
  },
};

/** Lets messages from the page in between two steps. */
const { port1, port2 } = new MessageChannel();
const breathe = () =>
  new Promise((done) => {
    port1.onmessage = done;
    port2.postMessage(null);
  });

let isWorking = false;
async function work() {
  if (isWorking) return;
  isWorking = true;
  try {
    // Looking can give the module work, and its work can be what a call waits for. So this ends only
    // when neither did anything. What waits then, waits for the page.
    for (;;) {
      const hasAnswered = serve();
      if (ask('step')) await breathe();
      else if (!hasAnswered) break;
    }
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

async function run(call) {
  try {
    await started;
    call();
    await work();
  } catch (error) {
    stop(error);
  }
}

self.onmessage = ({ data }) =>
  run(() => {
    try {
      if (data.do in calls) return postMessage({ id: data.id, ok: calls[data.do](data) ?? null });
      // This can end older calls and put another list in the place of `waiting`.
      const look = looks[data.do](data);
      waiting.push({ message: data, look });
    } catch (error) {
      if (!(error instanceof Fault)) throw error;
      postMessage({ id: data.id, fault: error.fault });
    }
  });
