"""Typed exception hierarchy mirroring the hgvs.sh service and client contract."""

from __future__ import annotations

from typing import Any


class HgvsError(Exception):
    """Base class for all hgvs.sh client and service errors."""

    code: str
    message: str
    details: Any
    request_id: str | None
    status: int | None
    docs_url: str | None
    completed: list[Any] | None
    first_unfinished: int | None
    more: dict[str, Any]  # The fields that are newer than this client.

    def __init__(
        self,
        code: str,
        message: str,
        *,
        details: Any = None,
        request_id: str | None = None,
        status: int | None = None,
        docs_url: str | None = None,
        completed: list[Any] | None = None,
        first_unfinished: int | None = None,
        more: dict[str, Any] | None = None,
    ) -> None:
        self.code = code
        self.message = message
        self.details = details
        self.request_id = request_id
        self.status = status
        self.docs_url = docs_url
        self.completed = completed
        self.first_unfinished = first_unfinished
        self.more = more or {}
        super().__init__(f"{code}: {message}")

    def __reduce__(self) -> tuple[Any, ...]:
        return (
            _rebuild_error,
            (
                type(self),
                self.code,
                self.message,
                self.details,
                self.request_id,
                self.status,
                self.docs_url,
                self.completed,
                self.first_unfinished,
                self.more,
            ),
        )


def _rebuild_error(
    cls: type[HgvsError],
    code: str,
    message: str,
    details: Any,
    request_id: str | None,
    status: int | None,
    docs_url: str | None,
    completed: list[Any] | None,
    first_unfinished: int | None,
    more: dict[str, Any] | None = None,
) -> HgvsError:
    return cls(
        code,
        message,
        details=details,
        request_id=request_id,
        status=status,
        docs_url=docs_url,
        completed=completed,
        first_unfinished=first_unfinished,
        more=more,
    )


class InvalidVcfError(HgvsError):
    """The VCF header or a data row could not be read."""


class UsageError(HgvsError):
    """A file request is incompatible with the supplied settings."""


class InvalidInputError(HgvsError):
    """Raised for invalid_input or unsupported_syntax refusals."""


class ReferenceMismatchError(HgvsError):
    """Raised when a stated reference sequence does not match the assembly."""


class NotFoundError(HgvsError):
    """Raised when a referenced accession, record or gene is not found."""


class LimitError(HgvsError):
    """Raised when a request or response exceeds service or client limits."""


class AuthError(HgvsError):
    """Raised on HTTP 401 or 403 authentication and authorization failures."""


class RateLimitError(HgvsError):
    """Raised on HTTP 429 rate-limit exhaustion."""


class ConfigError(HgvsError):
    """Raised for an invalid URL, config file, profile, or setting."""


class TransportError(HgvsError):
    """Raised for connection errors, timeouts, broken replies, HTTP 5xx, or a list that changed."""


_TRANSPORT_CODES = frozenset(
    {
        "connection_error",
        "timeout",
        "tls_error",
        "invalid_response",
        "list_changed",
        "redirect",
        "internal_error",
        "service_unavailable",
    }
)
_CONFIG_CODES = frozenset({"invalid_config", "invalid_url", "unsupported_config", "client_closed"})
_LIMIT_CODES = frozenset({"limit_exceeded", "limit.indel_span", "response_too_large"})
_INPUT_CODES = frozenset({"invalid_input", "unsupported_syntax"})
_AUTH_CODES = frozenset({"auth_required", "invalid_api_key", "forbidden"})
_RATE_LIMIT_CODES = frozenset({"rate_limited", "concurrency_limited"})


def _classify(status: int | None, code: str) -> type[HgvsError]:
    if code == "invalid_vcf":
        return InvalidVcfError
    if code in {"usage", "invalid_filter", "invalid_sort", "invalid_columns", "role_needed", "sample_needed"}:
        return UsageError
    if status in (401, 403):
        return AuthError
    if status == 429:
        return RateLimitError
    if status == 413 or code in _LIMIT_CODES:
        return LimitError
    if code in _CONFIG_CODES:
        return ConfigError
    if code in _INPUT_CODES:
        return InvalidInputError
    if code == "reference_mismatch":
        return ReferenceMismatchError
    if code in ("not_found", "gene_not_found"):
        return NotFoundError
    if (status is not None and 500 <= status <= 599) or code in _TRANSPORT_CODES:
        return TransportError
    if code in _AUTH_CODES:
        return AuthError
    if code in _RATE_LIMIT_CODES:
        return RateLimitError
    return HgvsError


def _make_error(
    status: int | None,
    code: str,
    message: str,
    details: Any = None,
    request_id: str | None = None,
    docs_url: str | None = None,
    completed: list[Any] | None = None,
    first_unfinished: int | None = None,
    more: dict[str, Any] | None = None,
) -> HgvsError:
    cls = _classify(status, code)
    return cls(
        code,
        message,
        details=details,
        request_id=request_id,
        status=status,
        docs_url=docs_url,
        completed=completed,
        first_unfinished=first_unfinished,
        more=more,
    )
