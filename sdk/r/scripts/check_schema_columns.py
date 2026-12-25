"""Verify that R data.frame column definitions match schemas/*.json."""

from __future__ import annotations

import json
from pathlib import Path
import re
import sys


REPO_ROOT = Path(__file__).resolve().parents[3]
SCHEMAS_DIR = REPO_ROOT / "schemas"
COLUMNS_FILE = REPO_ROOT / "sdk/r/R/columns.R"

# Top-level response schemas and how their fields map to R columns or nested structures.
RESPONSE_SCHEMAS: dict[str, str] = {
    "info.json": "info",
    "parse-response.json": "parse",
    "validation-response.json": "validate",
    "normalize-response.json": "normalize",
    "g-to-c-response.json": "g_to_c",
    "c-to-g-response.json": "c_to_g",
    "c-to-p-response.json": "c_to_p",
    "annotation.json": "annotate",
    "search-response.json": "search",
    "gene-response.json": "gene",
}

NESTED_OBJECT_DEFS: dict[str, str] = {
    "AssemblyInfo": "info_assembly",
    "ServiceLimits": "info_limits",
    "ValidationIssue": "validate_issue",
    "AlleleKey": "allele_key",
    "ProjectedProtein": "projected_protein",
    "TranscriptName": "annotate_name",
    "ProteinPrediction": "annotate_protein",
    "NameLocation": "annotate_location",
    "NameNote": "name_note",
    "SameNumber": "same_number",
    "ClinVar": "annotate_clinvar",
    "OnlyTogether": "annotate_clinvar_only_together",
    "ClinVarCombination": "annotate_clinvar_combination",
    "ClinVarPartner": "annotate_clinvar_partner",
    "AsHaplotype": "annotate_clinvar_as_haplotype",
    "ListedByName": "annotate_clinvar_listed_by_name",
    "ClinVarCondition": "annotate_clinvar_condition",
    "ClinVarRecord": "annotate_clinvar_record",
    "ClinVarSubmission": "annotate_clinvar_submission",
    "ClinVarClassification": "annotate_clinvar_classification",
    "ClinVarStatement": "annotate_clinvar_statement",
    "Gnomad": "annotate_gnomad",
    "GnomadGroup": "annotate_gnomad_group",
    "DnaChange": "search_change",
    "CanonicalHas": "search_canonical_has",
    "OlderCount": "search_older_count",
    "AlsoListed": "search_also_listed",
    "Reading": "search_reading",
    "ReadAs": "search_read_as",
    "GeneClassification": "gene_classification",
    "GeneCount": "gene_count",
    "GeneGroup": "gene_group",
    "GeneLocation": "gene_location",
    "GeneNeighbors": "gene_neighbors",
    "GeneOrigins": "gene_origins",
    "GeneProtein": "gene_protein",
    "GeneReason": "gene_reason",
    "GeneRecord": "gene_record",
    "GeneStatement": "gene_statement",
    "GeneTranscript": "gene_transcript",
    "GeneUse": "gene_use",
    "GeneVariant": "gene_variant",
    "GeneVariantName": "gene_variant_name",
    "Problem": "problem",
}


def collect_object_fields(schema: dict[str, object]) -> set[str]:
    if "properties" in schema and isinstance(schema["properties"], dict):
        return set(schema["properties"].keys())
    variants = schema.get("anyOf") or schema.get("oneOf")
    if isinstance(variants, list):
        all_props: set[str] = set()
        for variant in variants:
            if isinstance(variant, dict) and isinstance(variant.get("properties"), dict):
                all_props |= set(variant["properties"].keys())
        return all_props
    raise SystemExit(f"Unsupported object schema shape: {schema}")


def parse_r_schema_registry(path: Path) -> dict[str, set[str]]:
    """Parse `.hgvs_schema_fields <- list(name = c(...), ...)` from R/columns.R."""
    text = path.read_text(encoding="utf-8")
    match = re.search(
        r"\.hgvs_schema_fields\s*<-\s*list\((.*?)\n\)",
        text,
        flags=re.DOTALL,
    )
    if not match:
        sys.exit(f"Could not find .hgvs_schema_fields registry in {path}")
    body = match.group(1)
    registry: dict[str, set[str]] = {}
    for entry in re.finditer(r"([a-z0-9_]+)\s*=\s*c\((.*?)\)", body, flags=re.DOTALL):
        key = entry.group(1)
        vals = set(re.findall(r'"([^"]+)"', entry.group(2)))
        registry[key] = vals
    return registry


def main() -> None:
    if not COLUMNS_FILE.is_file():
        sys.exit(f"Missing R columns definition file: {COLUMNS_FILE}")

    registry = parse_r_schema_registry(COLUMNS_FILE)
    errors: list[str] = []
    seen_defs: dict[str, dict[str, object]] = {}

    for filename, reg_key in RESPONSE_SCHEMAS.items():
        schema = json.loads((SCHEMAS_DIR / filename).read_text(encoding="utf-8"))
        expected = collect_object_fields(schema)
        if filename != "info.json":
            expected.discard("status")
        actual = registry.get(reg_key)
        if actual is None:
            errors.append(f"Missing registry entry '{reg_key}' for {filename}")
        elif actual != expected:
            missing = sorted(expected - actual)
            extra = sorted(actual - expected)
            errors.append(
                f"{filename} ({reg_key}): fields mismatch (missing={missing}, extra={extra})"
            )
        defs = schema.get("$defs", {})
        if isinstance(defs, dict):
            for def_name, def_schema in defs.items():
                if isinstance(def_schema, dict):
                    seen_defs[def_name] = def_schema

    for def_name, reg_key in NESTED_OBJECT_DEFS.items():
        if def_name not in seen_defs:
            errors.append(f"Schema $defs missing expected object {def_name}")
            continue
        expected = collect_object_fields(seen_defs[def_name])
        actual = registry.get(reg_key)
        if actual is None:
            errors.append(f"Missing registry entry '{reg_key}' for $defs/{def_name}")
        elif actual != expected:
            missing = sorted(expected - actual)
            extra = sorted(actual - expected)
            errors.append(
                f"$defs/{def_name} ({reg_key}): fields mismatch (missing={missing}, extra={extra})"
            )

    if errors:
        sys.exit("R column definitions out of sync with schemas/:\n- " + "\n- ".join(errors))
    print(f"R column definitions verified against {len(RESPONSE_SCHEMAS)} schemas.")


if __name__ == "__main__":
    main()
