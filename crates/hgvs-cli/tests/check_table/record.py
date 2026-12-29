"""Record what a service answers to the names of these tests: record.py URL > replies.json

The address of the service and the numbers of its requests are left out. So are ClinVar's counts of the
submissions about tumors, which would stand in the note of nearly every row here.
"""

import json
import pathlib
import sys
import urllib.request


def call(url, body=None):
    """One reply as JSON."""
    data = json.dumps(body).encode() if body else None
    head = {"content-type": "application/json"}
    with urllib.request.urlopen(urllib.request.Request(url, data, head), timeout=60) as reply:
        return json.load(reply)


def main():
    """Ask for the names, their frequencies and the other build."""
    url = sys.argv[1].rstrip("/")
    names = pathlib.Path(__file__).with_name("names.txt").read_text().splitlines()
    search = call(url + "/search", {"variants": names, "assembly": "GRCh38"})
    older = call(url + "/search", {"variants": names, "assembly": "GRCh37"})
    places = sorted({row["hgvs_g"] for row in search["results"] if "hgvs_g" in row})
    annotate = call(url + "/annotate", {"variants": places, "assembly": "GRCh38", "fields": ["gnomad"]})
    for row in search["results"] + older["results"]:
        for left_out in ("docs_url", "request_id"):
            row.get("error", {}).pop(left_out, None)
        for record in (row.get("clinvar") or {}).get("records", []):
            record.pop("somatic_only", None)
    replies = {
        "info": call(url + "/info"),
        "search": search,
        "on_grch37": older,
        "annotate": annotate,
    }
    json.dump(replies, sys.stdout, indent=1, ensure_ascii=False)
    print()


main()
