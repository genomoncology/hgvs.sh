/** Typed error hierarchy mirroring the hgvs.sh service and Python client contract. */

export interface HgvsErrorFields {
  details?: unknown;
  requestId?: string;
  status?: number;
  docsUrl?: string;
  completed?: Array<unknown>;
  firstUnfinished?: number;
  more?: Readonly<Record<string, unknown>>;
}

export class HgvsError extends Error {
  readonly code: string;
  readonly details: unknown;
  readonly requestId: string | undefined;
  readonly status: number | undefined;
  readonly docsUrl: string | undefined;
  completed: Array<unknown> | undefined;
  firstUnfinished: number | undefined;
  /** The fields that are newer than this package, as the service sent them. */
  readonly more: Readonly<Record<string, unknown>> | undefined;

  constructor(code: string, message: string, fields: HgvsErrorFields = {}) {
    super(message);
    this.name = new.target.name;
    this.code = code;
    this.details = fields.details;
    this.requestId = fields.requestId;
    this.status = fields.status;
    this.docsUrl = fields.docsUrl;
    this.completed = fields.completed;
    this.firstUnfinished = fields.firstUnfinished;
    this.more = fields.more;
  }
}

export class InvalidVcfError extends HgvsError {}
export class UsageError extends HgvsError {}
export class InvalidInputError extends HgvsError {}
export class ReferenceMismatchError extends HgvsError {}
export class NotFoundError extends HgvsError {}
export class LimitError extends HgvsError {}
export class AuthError extends HgvsError {}
export class RateLimitError extends HgvsError {}
export class ConfigError extends HgvsError {}
export class TransportError extends HgvsError {}

export interface NativeErrorPayload {
  code: string;
  message: string;
  status?: number;
  details?: unknown;
  requestId?: string;
  docsUrl?: string;
  completed?: Array<unknown>;
  firstUnfinished?: number;
  more?: Readonly<Record<string, unknown>>;
}

const TRANSPORT_CODES = new Set([
  "connection_error",
  "timeout",
  "tls_error",
  "invalid_response",
  "list_changed",
  "redirect",
  "internal_error",
  "service_unavailable",
]);
const CONFIG_CODES = new Set([
  "invalid_config",
  "invalid_url",
  "unsupported_config",
  "client_closed",
]);
const LIMIT_CODES = new Set([
  "limit_exceeded",
  "limit.indel_span",
  "response_too_large",
]);
const INPUT_CODES = new Set(["invalid_input", "unsupported_syntax"]);
const AUTH_CODES = new Set(["auth_required", "invalid_api_key", "forbidden"]);
const RATE_LIMIT_CODES = new Set(["rate_limited", "concurrency_limited"]);

function classify(status: number | undefined, code: string): typeof HgvsError {
  if (code === "invalid_vcf") return InvalidVcfError;
  if (["usage", "invalid_filter", "invalid_sort", "invalid_columns", "role_needed", "sample_needed"].includes(code)) return UsageError;
  if (status === 401 || status === 403) {
    return AuthError;
  }
  if (status === 429) {
    return RateLimitError;
  }
  if (status === 413 || LIMIT_CODES.has(code)) {
    return LimitError;
  }
  if (CONFIG_CODES.has(code)) {
    return ConfigError;
  }
  if (INPUT_CODES.has(code)) {
    return InvalidInputError;
  }
  if (code === "reference_mismatch") {
    return ReferenceMismatchError;
  }
  if (code === "not_found" || code === "gene_not_found") {
    return NotFoundError;
  }
  if ((status !== undefined && status >= 500 && status <= 599) || TRANSPORT_CODES.has(code)) {
    return TransportError;
  }
  if (AUTH_CODES.has(code)) {
    return AuthError;
  }
  if (RATE_LIMIT_CODES.has(code)) {
    return RateLimitError;
  }
  return HgvsError;
}

export function makeError(payload: NativeErrorPayload): HgvsError {
  const Cls = classify(payload.status, payload.code);
  return new Cls(payload.code, payload.message, {
    details: payload.details,
    requestId: payload.requestId,
    status: payload.status,
    docsUrl: payload.docsUrl,
    completed: payload.completed,
    firstUnfinished: payload.firstUnfinished,
    more: payload.more,
  });
}
