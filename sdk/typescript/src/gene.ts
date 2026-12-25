/** Give the service's answers about genes this package's names. A field that is newer stays in `more`. */

import type { Gene, GeneVariant } from "./types.js";

const camel = (name: string): string =>
  name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

function read(known: unknown, unknown?: unknown): unknown {
  if (Array.isArray(known)) {
    const rest = Array.isArray(unknown) ? unknown : [];
    return known.map((item, i) => read(item, rest[i]));
  }
  if (known === null || typeof known !== "object") {
    return known;
  }
  const rest =
    unknown !== null && typeof unknown === "object" && !Array.isArray(unknown)
      ? (unknown as Record<string, unknown>)
      : {};
  const out: Record<string, unknown> = {};
  for (const [name, value] of Object.entries(known)) {
    const inner = Object.hasOwn(rest, name) ? rest[name] : undefined;
    out[camel(name)] = name === "releases" ? value : read(value, inner);
  }
  const more = Object.entries(rest).filter(([name]) => !Object.hasOwn(known, name));
  if (more.length > 0) {
    out.more = Object.fromEntries(more);
  }
  return out;
}

export function readGene(json: string, unknown?: string): Gene {
  const rest = unknown ? JSON.parse(unknown) : undefined;
  return { ok: true, status: "ok", ...(read(JSON.parse(json), rest) as Record<string, unknown>) } as unknown as Gene;
}

export function readVariants(json: string, unknown?: string): GeneVariant[] {
  const rest = unknown ? JSON.parse(unknown) : undefined;
  return read(JSON.parse(json), rest) as GeneVariant[];
}
