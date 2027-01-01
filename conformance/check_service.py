"""Fail when a service sends something that the client loses or changes, or has no type for.

    python3 conformance/check_service.py HGVS_BINARY URL    check the service at URL
    python3 conformance/check_service.py HGVS_BINARY        check this check against the examples

The client passes on a field that it doesn't know, but nobody can say so who only uses it. This puts
a recorder between the command and the service, compares each reply with what the command printed, and
looks for each field in `schemas/`. Run it with the client and the service that are about to be released.
"""
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python/tests"))
from server import LoopbackServer, ScriptedReply, load_conformance

RECORDED = load_conformance("search/replies.json")["GRCh38"]
ELSEWHERE = load_conformance("elsewhere/replies.json")["search"]["GRCh38"]
# ClinVar files its record as a haplotype.
HAPLOTYPE = "NM_000448.3:c.987del"
# Each kind of answer to a search, and a list.
SEARCHES = [
    {"operation": "search", "request": {"variant": name}, "reply": RECORDED["single"][name]["reply"]}
    for name in ("SHOX R168W", "BRAF V640E", "SOD1 V119L", "KRAS G12X", "KCND3:c.1798G>A (p.Gly600Arg)",
                 "F7 R304Q", "SERPINA1 K217X", "BRCA2 c.6174delT", "BRCA2 6174delT")
] + [{"operation": "search", "reply": RECORDED["paper"]["reply"],
      "request": {"variants": [row["input"] for row in RECORDED["paper"]["reply"]["results"]]}}]
SEARCHES.append({"operation": "search", "request": {"variant": HAPLOTYPE}, "reply": {
    **{key: value for key, value in ELSEWHERE.items() if key != "results"},
    **next(row for row in ELSEWHERE["results"] if row["input"] == HAPLOTYPE)}})
# A number that ClinVar lists, and three that only dbSNP does: without a record, merged, and with a record that lacks it.
SEARCHES += [{"operation": "search", "request": {"variant": reply["input"]}, "reply": reply}
             for reply in map(load_conformance, ("search/number.json", "search/number-dbsnp.json",
                                                 "search/number-merged.json", "search/number-dbsnp-record.json"))]
FLAGS = {"transcripts": "--transcripts", "fields": "--fields"}
SHARED = {"assembly", "canonical_set", "not_held", "releases"}
# The schemas whose file isn't named after the operation: of a single reply, and of a list.
SCHEMAS = {"info": ("info", None), "annotate": ("annotation", "batch-response"),
           "validate": ("validation-response", "validation-batch-response")}


def forward(url):
    def handler(call):
        request = urllib.request.Request(url.rstrip("/") + call.path, call.body or None,
                                         {"Content-Type": "application/json"}, method=call.method)
        try:
            with urllib.request.urlopen(request, timeout=60) as reply:
                return ScriptedReply(reply.status, reply.read())
        except urllib.error.HTTPError as reply:
            return ScriptedReply(reply.code, reply.read())
    return handler


def ask(binary, handler, operation, request):
    """Return the service's reply beside what the command printed for it."""
    replies = []

    def record(call):
        replies.append(handler(call))
        return replies[-1]

    args = [binary, "--json", "--max-retries", "0", operation]
    args += request.get("variants") or ([request["variant"]] if "variant" in request else [])
    for key, flag in FLAGS.items():
        if key in request:
            args += [flag, ",".join(request[key])]
    with LoopbackServer(handler=record) as server:
        out = subprocess.run([*args, "--url", server.url], capture_output=True, text=True,
                             env={"SystemRoot": os.environ["SystemRoot"]} if os.name == "nt" else {})
    assert len(replies) == 1, f"{operation}: expected one request, saw {len(replies)}: {out.stderr}"
    sent = replies[0].body
    return replies[0].status, sent if isinstance(sent, dict) else json.loads(sent), out


def differences(sent, shown, path=""):
    if isinstance(sent, dict) and isinstance(shown, dict):
        for key in sent.keys() | shown.keys():
            at = f"{path}.{key}" if path else key
            if key not in shown:
                yield f"the client leaves out {at}"
            elif key not in sent:
                yield f"the client adds {at}"
            else:
                yield from differences(sent[key], shown[key], at)
    elif isinstance(sent, list) and isinstance(shown, list) and len(sent) == len(shown):
        for i, (one, other) in enumerate(zip(sent, shown)):
            yield from differences(one, other, f"{path}[{i}]")
    elif sent != shown:
        yield f"the client changes {path}"


def schema_of(operation, status, sent):
    single, many = SCHEMAS.get(operation, (f"{operation}-response", f"{operation}-batch-response"))
    name = "error" if status != 200 else many if "results" in sent else single
    return json.loads((ROOT / f"schemas/{name}.json").read_text())


def shapes(root, schema):
    """Return the schema, the one that it names, and its alternatives."""
    found = [schema]
    if "$ref" in schema:
        found += shapes(root, root["$defs"][schema["$ref"].rsplit("/", 1)[1]])
    for one in schema.get("anyOf", []) + schema.get("oneOf", []) + schema.get("allOf", []):
        found += shapes(root, one)
    return found


def untyped(root, schema, value, path=""):
    """Find the fields of a reply that its schema doesn't list."""
    here = shapes(root, schema)
    if isinstance(value, list):
        items = [one["items"] for one in here if "items" in one]
        for i, one in enumerate(value):
            yield from untyped(root, {"anyOf": items}, one, f"{path}[{i}]")
    elif isinstance(value, dict):
        lists = [one["properties"] for one in here if "properties" in one]
        # An object without a list of fields, such as the releases, holds data by name.
        for name, one in value.items() if lists else ():
            at = f"{path}.{name}" if path else name
            known = [fields[name] for fields in lists if name in fields]
            if known:
                yield from untyped(root, {"anyOf": known}, one, at)
            else:
                yield f"the client passes on {at}, but has no type for it"


def forms(root, schema):
    """Return each form that a value may have: its fields, those always there, its items and its fixed values."""
    if "$ref" in schema:
        place = root
        for name in schema["$ref"].removeprefix("#/").split("/"):
            place = place[name]
        schema = {**place, **{key: value for key, value in schema.items() if key != "$ref"}}
    fixed = schema.get("enum", [schema["const"]] if "const" in schema else [])
    found = [({name: [one] for name, one in schema.get("properties", {}).items()}, set(schema.get("required", [])),
              [schema["items"]] if "items" in schema else [], set(map(json.dumps, fixed)))]
    choices = [[one] for one in schema.get("allOf", [])] + [schema[key] for key in ("anyOf", "oneOf") if key in schema]
    for choice in choices:
        found = [({name: one[0].get(name, []) + other[0].get(name, []) for name in one[0].keys() | other[0].keys()},
                  one[1] | other[1], one[2] + other[2], one[3] | other[3])
                 for one in found for part in choice for other in forms(root, part)]
    return found


def unread(service, sent, client, read, path=""):
    """Find what a reply may leave out or say by the service's own schema, and the client can't read."""
    ours = [form for one in read for form in forms(client, one)]
    for fields, always, items, fixed in [form for one in sent for form in forms(service, one)]:
        if not any(needed <= always for _, needed, _, _ in ours):
            lacks = min((sorted(needed - always) for _, needed, _, _ in ours), key=len)
            yield from (f"{path}.{name}" if path else name for name in lacks)
        if all(known for *_, known in ours):
            yield from (f"{path} {value}" for value in sorted(fixed - set().union(*(known for *_, known in ours))))
        for name, one in fields.items():
            if known := [schema for form in ours for schema in form[0].get(name, [])]:
                yield from unread(service, one, client, known, f"{path}.{name}" if path else name)
        if items and (known := [schema for form in ours for schema in form[2]]):
            yield from unread(service, items, client, known, f"{path}[]")


# The service always sends these, and its schema doesn't say so.
UNSAID = re.compile(r"assembly|releases|(.*\.)?clinvar\.records|readings\[\]\.canonical_has\.transcript")


def compare_schemas(url):
    """Find the kinds of answer that the service describes and the client refuses, before anyone asks for one."""
    with urllib.request.urlopen(url.rstrip("/") + "/openapi.json", timeout=60) as reply:
        service = json.load(reply)
    for path, route in sorted(service["paths"].items()):
        operation = path.rsplit("/", 1)[1]
        if "post" in route:
            sent = route["post"]["responses"]["200"]["content"]["application/json"]["schema"]
            # The first is the reply to one name. Each row of a list has the same schema.
            client = schema_of(operation, 200, {})
            found = sorted(set(unread(service, sent["anyOf"][:1], client, [client])))
            yield from (f"{operation}: the client can't do without {one}, or can't read it" for one in found
                        if not UNSAID.fullmatch(one))


def compare(status, sent, out):
    """Return the differences, and whether the reply held an answer."""
    if status != 200:
        shown = json.loads(out.stderr)["error"]
        # The client adds the wait and the request ID from the headers.
        found = differences(sent.get("error", sent), shown, "error")
        return [d for d in found if not d.startswith("the client adds")], False
    if not out.stdout:
        return [f"the client can't read the reply: {out.stderr.strip()}"], False
    shown = [json.loads(line) for line in out.stdout.splitlines()]
    if "results" not in sent:
        return list(differences(sent, shown[0])), True
    shared = {key: value for key, value in sent.items() if key in SHARED}
    beside = {key: value for key, value in sent.items() if key not in {*SHARED, "results"}}
    rows = []
    for row in sent["results"]:
        # A refused row is printed without the shared fields. Look for those in the answers.
        row = row if row.get("status") == "error" else {**shared, **row}
        rows.append({**row, "envelope": beside} if beside else row)
    found = list(differences(rows, shown, "results"))
    answered = any(row.get("status") == "ok" for row in rows)
    return found, answered


def refusal(sent):
    rows = sent.get("results") or [sent]
    codes = {row.get("error", {}).get("code", "no error code") for row in rows}
    return ", ".join(sorted(codes))


def requests():
    seen = {}
    for entry in load_conformance("additions/extra-fields.json"):
        seen.setdefault((entry["fixture"], json.dumps(entry["request"])), entry)
    return list(seen.values()) + SEARCHES


def example(entry):
    return entry["reply"] if "reply" in entry else load_conformance(entry["fixture"])


def survey(binary, handler):
    """Return the problems, a line for each request the service refused, and the operations."""
    problems, skipped, answered, operations = [], [], set(), set()
    for entry in requests():
        operation = entry["operation"]
        kind = f"{operation} {'batch' if 'variants' in entry['request'] else 'single'}"
        operations.add(kind)
        status, sent, out = ask(binary, handler, operation, entry["request"])
        found, answer = compare(status, sent, out)
        schema = schema_of(operation, status, sent)
        found += untyped(schema, schema, sent)
        problems += [f"{operation} {json.dumps(entry['request'])}: {d}" for d in found]
        if answer:
            answered.add(kind)
        else:
            skipped.append(f"Skipped {operation} {json.dumps(entry['request'])}: {refusal(sent)}")
    problems += [f"{kind}: no answer to compare" for kind in sorted(operations - answered)]
    return problems, skipped, operations


def check(binary, url):
    problems, skipped, operations = survey(binary, forward(url))
    problems += compare_schemas(url)
    if skipped:
        print("\n".join(skipped), flush=True)
    if problems:
        sys.exit("\n".join(problems))
    print(f"The client passes on every field, and has a type for each, in {len(operations)} kinds of reply from {url}")


def dotted(path):
    text = ""
    for part in path:
        text += f"[{part}]" if isinstance(part, int) else f".{part}" if text else part
    return text


def check_self(binary):
    for entry in requests():
        good = example(entry)
        found, answer = compare(*ask(binary, lambda _: ScriptedReply(200, good),
                                     entry["operation"], entry["request"]))
        assert answer and not found, (entry["request"], found)
    table = load_conformance("additions/extra-fields.json")
    for entry in table:
        newer = load_conformance(entry["fixture"])
        place = newer
        for part in entry["path"][:-1]:
            place = place[part]
        place[entry["path"][-1]] = entry["value"]
        operation, request, path = entry["operation"], entry["request"], entry["path"]
        found, _ = compare(*ask(binary, lambda _: ScriptedReply(200, newer), operation, request))
        assert not found, (entry["name"], found)
        schema = schema_of(operation, 200, newer)
        told = [] if "releases" in path[:-1] else [f"the client passes on {dotted(path)}, but has no type for it"]
        assert list(untyped(schema, schema, newer)) == told, entry["name"]
        # A client that lost the field would be noticed.
        status, _, out = ask(binary, lambda _: ScriptedReply(200, load_conformance(entry["fixture"])), operation, request)
        found, _ = compare(status, newer, out)
        if "results" in newer and path[0] != "results":
            path = ["results", 0, *([] if len(path) == 1 else path)]
        if path[-1] == 0:
            path = [*path, "envelope"]
        assert f"the client leaves out {dotted(path)}" in found, (entry["name"], found)
    # A service whose schema promises less than the client needs, and one with a new word in a fixed list.
    client = schema_of("search", 200, {})
    assert not list(unread(client, [client], client, [client]))
    service = json.loads(json.dumps(client))
    service["$defs"]["DnaChange"]["required"].remove("transcript")
    service["properties"]["status"] = {"enum": ["ok", "partly"]}
    told = set(unread(service, [service], client, [client]))
    assert told == {"changes[].transcript", "readings[].changes[].transcript", 'status "partly"'}, told
    # A service that refuses one request and answers another of its kind.
    asked = requests()
    refused = next(entry for entry in asked if entry["operation"] == "annotate" and "variant" in entry["request"])
    replies = iter(asked)

    def refuse_one(_):
        entry = next(replies)
        if entry == refused:
            return ScriptedReply(422, {"error": {"code": "invalid_input", "message": "Refused"}})
        return ScriptedReply(200, example(entry))

    problems, skipped, _ = survey(binary, refuse_one)
    # The recorded numbers of dbSNP keep three fields that the client passes on and has no type for yet.
    assert {re.sub(r".* passes on (?:.*\.)?(\w+), but has no type for it", r"\1", one) for one in problems} == {
        "label", "rsid", "frequency"}, problems
    assert skipped == [f"Skipped annotate {json.dumps(refused['request'])}: invalid_input"], skipped
    print(f"The service check notices each of {len(table)} added fields")


if __name__ == "__main__":
    check(*sys.argv[1:]) if len(sys.argv) == 3 else check_self(sys.argv[1])
