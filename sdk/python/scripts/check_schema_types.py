"""Verify that Python dataclasses and Literal enums match schemas/*.json."""

from __future__ import annotations

import ast
import json
from pathlib import Path
import sys


REPO_ROOT = Path(__file__).resolve().parents[3]
SCHEMAS_DIR = REPO_ROOT / "schemas"
TYPES_FILE = REPO_ROOT / "sdk/python/python/hgvs_sh/_types.py"

# Maps schema filename -> Python dataclass name for top-level response objects.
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

# Nested object defs that correspond 1-to-1 to frozen dataclasses.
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
    "Problem",
    "ProjectedProtein",
    "ProteinPrediction",
    "ReadAs",
    "Reading",
    "SameNumber",
    "ServiceLimits",
    "TranscriptName",
    "ValidationIssue",
}

# Enum defs that must match Literal type aliases in _types.py.
ENUM_DEFS: set[str] = {
    "EditKind",
    "GnomadStatus",
    "NamePrediction",
    "Prediction",
    "Region",
    "Shift",
    "Strand",
}


def parse_python_types(path: Path) -> tuple[dict[str, dict[str, bool]], dict[str, set[str]]]:
    tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
    classes: dict[str, dict[str, bool]] = {}
    literals: dict[str, set[str]] = {}
    for node in tree.body:
        if isinstance(node, ast.ClassDef):
            fields: dict[str, bool] = {}
            for base in node.bases:
                fields |= classes.get(base.id, {}) if isinstance(base, ast.Name) else {}
            for item in node.body:
                if isinstance(item, ast.AnnAssign) and isinstance(item.target, ast.Name) and item.target.id != "_parts":
                    has_default = item.value is not None
                    # Python keeps some words for itself, and `with_` stands for `with`.
                    fields[item.target.id.rstrip("_")] = has_default
            classes[node.name] = fields
        elif isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name):
            values = extract_literal_values(node.value)
            if values is not None:
                literals[node.targets[0].id] = values
        elif isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name) and node.value is not None:
            values = extract_literal_values(node.value)
            if values is not None:
                literals[node.target.id] = values
    return classes, literals


def extract_literal_values(node: ast.AST) -> set[str] | None:
    if not isinstance(node, ast.Subscript):
        return None
    if isinstance(node.value, ast.Name) and node.value.id == "Literal":
        items = node.slice.elts if isinstance(node.slice, ast.Tuple) else [node.slice]
        values: set[str] = set()
        for elt in items:
            if isinstance(elt, ast.Constant) and isinstance(elt.value, str):
                values.add(elt.value)
            else:
                return None
        return values
    return None


def collect_object_fields(schema: dict[str, object]) -> tuple[set[str], set[str]]:
    if "properties" in schema and isinstance(schema["properties"], dict):
        props = set(schema["properties"].keys())
        req = set(schema.get("required", []))  # type: ignore[arg-type]
        return props, req
    variants = schema.get("anyOf") or schema.get("oneOf")
    if isinstance(variants, list):
        all_props: set[str] = set()
        common_req: set[str] | None = None
        for variant in variants:
            if isinstance(variant, dict) and isinstance(variant.get("properties"), dict):
                v_props = set(variant["properties"].keys())
                v_req = set(variant.get("required", []))
                all_props |= v_props
                common_req = v_req if common_req is None else (common_req & v_req)
        return all_props, common_req or set()
    raise SystemExit(f"Unsupported object schema shape: {schema}")


def check_class(
    errors: list[str],
    classes: dict[str, dict[str, bool]],
    class_name: str,
    schema: dict[str, object],
    drop_status: bool,
) -> None:
    if class_name not in classes:
        errors.append(f"Missing dataclass {class_name} in {TYPES_FILE}")
        return
    expected_fields, required_fields = collect_object_fields(schema)
    if drop_status:
        expected_fields.discard("status")
        required_fields.discard("status")
    shapes = [schema, *schema.get("anyOf", []), *schema.get("oneOf", [])]  # type: ignore[misc]
    if any(shape.get("additionalProperties") is True for shape in shapes):
        # Fields that the client doesn't know stay together in one of its own.
        expected_fields.add("more")
    actual = classes[class_name]
    actual_fields = set(actual.keys())
    if actual_fields != expected_fields:
        missing = sorted(expected_fields - actual_fields)
        extra = sorted(actual_fields - expected_fields)
        errors.append(
            f"{class_name}: fields mismatch (missing={missing}, extra={extra})"
        )
        return
    for field_name in sorted(expected_fields):
        is_optional_in_schema = field_name not in required_fields
        has_default_in_py = actual[field_name]
        if is_optional_in_schema and not has_default_in_py:
            errors.append(f"{class_name}.{field_name}: optional in schema but required in Python")
        if not is_optional_in_schema and has_default_in_py:
            errors.append(f"{class_name}.{field_name}: required in schema but has default in Python")


def main() -> None:
    if not TYPES_FILE.is_file():
        sys.exit(f"Missing Python types file: {TYPES_FILE}")
    classes, literals = parse_python_types(TYPES_FILE)
    errors: list[str] = []
    seen_defs: dict[str, dict[str, object]] = {}

    for filename, (class_name, drop_status) in RESPONSE_SCHEMAS.items():
        schema = json.loads((SCHEMAS_DIR / filename).read_text(encoding="utf-8"))
        check_class(errors, classes, class_name, schema, drop_status)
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
        check_class(errors, classes, def_name, seen_defs[def_name], drop_status=False)

    batch = json.loads((SCHEMAS_DIR / "parse-batch-response.json").read_text(encoding="utf-8"))
    for variant in batch["$defs"]["ParseBatchItem"]["oneOf"]:
        if variant["properties"]["status"]["const"] == "error":
            check_class(errors, classes, "ItemError", variant, drop_status=True)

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
        actual_vals = literals.get(enum_name)
        if actual_vals != expected_vals:
            errors.append(
                f"Literal {enum_name}: expected {sorted(expected_vals)}, got {sorted(actual_vals or [])}"
            )

    if errors:
        sys.exit("Python types out of sync with schemas/:\n- " + "\n- ".join(errors))
    print(f"Python types verified against {len(RESPONSE_SCHEMAS)} schemas.")


if __name__ == "__main__":
    main()
