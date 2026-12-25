"""Record what a service answers to the names of these tests: record.py URL > replies.json

The address of the service and the numbers of its requests are left out.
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


def genes_of(rows, transcripts):
    """The genes of answers on a default transcript that only the protein change confirms."""
    names = {row["hgvs_g"]: row.get("names", []) for row in transcripts}
    for row in rows:
        read = row.get("read_as", {})
        if read.get("chose_default_transcript") and read.get("protein_agrees"):
            gene, change = row["input"].split(" ", 1)
            taken = read["name"].split(":")[0]
            yield change, {gene, *(name["gene"] for name in names[row["hgvs_g"]] if name["transcript"] == taken)}


def main():
    """Ask for the names, their frequencies, the other build, and the genes' other transcripts."""
    url = sys.argv[1].rstrip("/")
    names = pathlib.Path(__file__).with_name("names.txt").read_text().splitlines()
    search = call(url + "/search", {"variants": names, "assembly": "GRCh38"})
    older = call(url + "/search", {"variants": names, "assembly": "GRCh37"})
    places = sorted({row["hgvs_g"] for row in search["results"] if "hgvs_g" in row})
    annotate = call(url + "/annotate", {"variants": places, "assembly": "GRCh38", "fields": ["gnomad"]})
    body = {"variants": places, "assembly": "GRCh38", "transcripts": "all", "fields": ["names"]}
    transcripts = call(url + "/annotate", body)
    genes, others = {}, set()
    for change, of in genes_of(search["results"], transcripts["results"]):
        for gene in of:
            if gene not in genes:
                reply = call(f"{url}/gene/{gene}?assembly=GRCh38")
                genes[gene] = {key: reply[key] for key in ("status", "assembly", "gene", "transcripts")}
            others |= {f"{row['transcript']}:{change}" for row in genes[gene]["transcripts"]}
    others = sorted(others - set(names))
    for at in range(0, len(others), 200):
        part = {"variants": others[at : at + 200], "assembly": "GRCh38"}
        search["results"] += call(url + "/search", part)["results"]
    for row in search["results"] + older["results"]:
        for left_out in ("docs_url", "request_id"):
            row.get("error", {}).pop(left_out, None)
    replies = {
        "info": call(url + "/info"),
        "search": search,
        "on_grch37": older,
        "annotate": annotate,
        "transcripts": transcripts,
        "genes": genes,
    }
    json.dump(replies, sys.stdout, indent=1, ensure_ascii=False)
    print()


main()
