"""Verify that TypeScript interfaces and literal unions match schemas/*.json."""

from __future__ import annotations

import json
from pathlib import Path
import re
import sys


REPO_ROOT = Path(__file__).resolve().parents[3]
SCHEMAS_DIR = REPO_ROOT / "schemas"
TYPES_FILE = REPO_ROOT / "sdk/typescript/src/types.ts"

# Maps schema filename -> (TypeScript interface name, has_ok_discriminant)
RESPONSE_SCHEMAS: dict[str, tuple[str, bool]] = {
    "info.json": ("ServiceInfo", False),
    "annotation.json": ("AnnotationResult", True),
    "parse-response.json": ("ParseResult", True),
    "validation-response.json": ("ValidationResult", True),
    "normalize-response.json": ("NormalizeResult", True),
    "search-response.json": ("SearchResult", True),
    "gene-response.json": ("Gene", True),
    "g-to-c-response.json": ("GToCResult", True),
    "c-to-g-response.json": ("CToGResult", True),
    "c-to-p-response.json": ("ProteinProjectionResult", True),
}

NESTED_OBJECT_DEFS: set[str] = {
    "AlleleKey",
    "AlsoListed",
    "AsHaplotype",
    "AssemblyInfo",
    "CanonicalHas",
    "ClinVar",
    "ClinVarClassification",
    "ClinVarCombination",
    "ClinVarCondition",
    "ClinVarPartner",
    "ClinVarRecord",
    "ClinVarStatement",
    "ClinVarSubmission",
    "DnaChange",
    "GeneClassification",
    "GeneCount",
    "GeneGroup",
    "GeneLocation",
    "GeneNeighbors",
    "GeneOrigins",
    "GeneProtein",
    "GeneReason",
    "GeneRecord",
    "GeneStatement",
    "GeneTranscript",
    "GeneUse",
    "GeneVariant",
    "GeneVariantName",
    "Gnomad",
    "GnomadGroup",
    "ListedByName",
    "NameLocation",
    "NameNote",
    "OlderCount",
    "OnlyTogether",
    "ProjectedProtein",
    "Problem",
    "ProteinPrediction",
    "ReadAs",
    "Reading",
    "SameNumber",
    "ServiceLimits",
    "TranscriptName",
    "ValidationIssue",
}

ENUM_DEFS: set[str] = {
    "EditKind",
    "GnomadStatus",
    "NamePrediction",
    "Prediction",
    "Region",
    "Shift",
    "Strand",
}


def to_camel(name: str) -> str:
    parts = name.split("_")
    return parts[0] + "".join(part[:1].upper() + part[1:] for part in parts[1:])


def parse_ts_types(path: Path) -> tuple[dict[str, dict[str, bool]], dict[str, set[str]]]:
    text = path.read_text(encoding="utf-8")
    interfaces: dict[str, dict[str, bool]] = {}
    unions: dict[str, set[str]] = {}

    for match in re.finditer(r"export interface (\w+)(?: extends (\w+))?\s*\{([^}]*)\}", text, flags=re.DOTALL):
        name, base, body = match.groups()
        fields = dict(interfaces.get(base, {}))
        for line in body.splitlines():
            stripped = line.strip()
            if not stripped or stripped.startswith("//") or stripped.startswith("/*"):
                continue
            field_match = re.match(r"(?:readonly\s+)?(\w+)(\?)?\s*:", stripped)
            if field_match:
                fields[field_match.group(1)] = field_match.group(2) == "?"
        interfaces[name] = fields

    for match in re.finditer(r"export type (\w+)\s*=\s*([^;]+);", text, flags=re.DOTALL):
        name, rhs = match.group(1), match.group(2)
        lits = set(re.findall(r'"([^"]+)"', rhs))
        if lits:
            unions[name] = lits

    return interfaces, unions


def collect_object_fields(schema: dict[str, object]) -> tuple[set[str], set[str]]:
    if "properties" in schema and isinstance(schema["properties"], dict):
        props = {to_camel(k) for k in schema["properties"].keys()}
        req = {to_camel(k) for k in schema.get("required", [])}  # type: ignore[union-attr]
        return props, req
    variants = schema.get("anyOf") or schema.get("oneOf")
    if isinstance(variants, list):
        all_props: set[str] = set()
        common_req: set[str] | None = None
        for variant in variants:
            if isinstance(variant, dict) and isinstance(variant.get("properties"), dict):
                v_props = {to_camel(k) for k in variant["properties"].keys()}
                v_req = {to_camel(k) for k in variant.get("required", [])}
                all_props |= v_props
                common_req = v_req if common_req is None else (common_req & v_req)
        return all_props, common_req or set()
    raise SystemExit(f"Unsupported object schema shape: {schema}")


def check_interface(
    errors: list[str],
    interfaces: dict[str, dict[str, bool]],
    iface_name: str,
    schema: dict[str, object],
    has_ok_discriminant: bool,
    extra_optional: set[str] | None = None,
) -> None:
    if iface_name not in interfaces:
        errors.append(f"Missing interface {iface_name} in {TYPES_FILE}")
        return
    expected_fields, required_fields = collect_object_fields(schema)
    if has_ok_discriminant:
        expected_fields.add("ok")
        required_fields.add("ok")
    shapes = [schema, *schema.get("anyOf", []), *schema.get("oneOf", [])]  # type: ignore[misc]
    if any(shape.get("additionalProperties") is True for shape in shapes):
        # Fields that the client doesn't know stay together in one of its own.
        expected_fields.add("more")
    if iface_name == "SearchResult":
        # The client names the kind of answer.
        expected_fields.add("kind")
        required_fields.add("kind")
    if extra_optional:
        expected_fields |= extra_optional

    actual = interfaces[iface_name]
    actual_fields = set(actual.keys())
    if actual_fields != expected_fields:
        missing = sorted(expected_fields - actual_fields)
        extra = sorted(actual_fields - expected_fields)
        errors.append(f"{iface_name}: fields mismatch (missing={missing}, extra={extra})")
        return

    for field_name in sorted(expected_fields):
        is_optional_in_schema = field_name not in required_fields
        is_optional_in_ts = actual[field_name]
        if is_optional_in_schema and not is_optional_in_ts:
            errors.append(f"{iface_name}.{field_name}: optional in schema but required in TypeScript")
        if not is_optional_in_schema and is_optional_in_ts:
            errors.append(f"{iface_name}.{field_name}: required in schema but optional in TypeScript")


def main() -> None:
    if not TYPES_FILE.is_file():
        sys.exit(f"Missing TypeScript types file: {TYPES_FILE}")
    interfaces, unions = parse_ts_types(TYPES_FILE)
    errors: list[str] = []
    seen_defs: dict[str, dict[str, object]] = {}

    for filename, (iface_name, has_ok) in RESPONSE_SCHEMAS.items():
        schema = json.loads((SCHEMAS_DIR / filename).read_text(encoding="utf-8"))
        extra_opt = {"canonical"} if iface_name == "AnnotationResult" else None
        check_interface(errors, interfaces, iface_name, schema, has_ok, extra_optional=extra_opt)
        defs = schema.get("$defs", {})
        if isinstance(defs, dict):
            for def_name, def_schema in defs.items():
                if isinstance(def_schema, dict):
                    seen_defs[def_name] = def_schema

    error_schema = json.loads((SCHEMAS_DIR / "error.json").read_text(encoding="utf-8"))
    for def_name, def_schema in error_schema.get("$defs", {}).items():
        if isinstance(def_schema, dict):
            seen_defs[def_name] = def_schema

    for def_name in sorted(NESTED_OBJECT_DEFS):
        if def_name not in seen_defs:
            errors.append(f"Schema $defs missing expected object {def_name}")
            continue
        check_interface(errors, interfaces, def_name, seen_defs[def_name], False)

    batch = json.loads((SCHEMAS_DIR / "parse-batch-response.json").read_text(encoding="utf-8"))
    for variant in batch["$defs"]["ParseBatchItem"]["oneOf"]:
        if variant["properties"]["status"]["const"] == "error":
            check_interface(errors, interfaces, "ItemError", variant, has_ok_discriminant=True)

    for enum_name in sorted(ENUM_DEFS):
        if enum_name not in seen_defs:
            errors.append(f"Schema $defs missing expected enum {enum_name}")
            continue
        variants = seen_defs[enum_name].get("oneOf")
        if not isinstance(variants, list):
            errors.append(f"Schema enum {enum_name} lacks oneOf")
            continue
        expected_vals = {
            v["const"] for v in variants if isinstance(v, dict) and isinstance(v.get("const"), str)
        }
        actual_vals = unions.get(enum_name)
        if actual_vals != expected_vals:
            errors.append(
                f"Union {enum_name}: expected {sorted(expected_vals)}, got {sorted(actual_vals or [])}"
            )

    if errors:
        sys.exit("TypeScript types out of sync with schemas/:\n- " + "\n- ".join(errors))
    print(f"TypeScript types verified against {len(RESPONSE_SCHEMAS)} schemas.")


if __name__ == "__main__":
    main()
