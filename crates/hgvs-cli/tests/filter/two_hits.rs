//! A whole file can answer what one row cannot.
use super::{HEADER, in_a_page::Page, pipe, rows, summary};
use hgvs_loopback::Call;
use serde_json::json;

const CASES: &str = include_str!("../../../../conformance/files/two_hits.tsv");
const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\tD\tM\n";
const ROLES: [&str; 6] = ["--child", "K", "--father", "D", "--mother", "M"];

fn service(call: &Call) -> (u16, String, Vec<(String, String)>) {
    super::lookups::reply_to(call, &|input| {
        let pos = input.split('|').nth(1).unwrap();
        let gene = CASES
            .lines()
            .find(|s| s.split('\t').nth(2) == Some(pos))
            .unwrap()
            .split('\t')
            .next()
            .unwrap();
        let mut names = vec![];
        if gene != "." {
            names.push(json!({"gene":gene,"canonical":true,"transcript":"NM_000001.1","hgvs_c":"NM_000001.1:c.1A>C","consequence":"missense"}));
        }
        json!({"names":names,"clinvar":{"status":"no_match"}})
    })
}

#[test]
fn two_hits_names_the_partners_and_counts_every_unresolved_allele() {
    let mut cases: Vec<Vec<_>> = CASES
        .lines()
        .skip(1)
        .map(|s| s.split('\t').collect())
        .collect();
    for (sex, column) in [("male", 8), ("female", 9)] {
        cases.reverse();
        let mut file = format!("{HEADER}{COLUMNS}");
        let mut expected = Vec::new();
        for (i, r) in cases.iter().enumerate() {
            let pass = if r[7] == "yes" { "PASS" } else { "Low" };
            file += &format!(
                "{}\t{}\t.\tA\t{}\t50\t{pass}\t.\tGT:PS\t{}\t{}\t{}\n",
                r[1], r[2], r[3], r[4], r[5], r[6]
            );
            for (alt, answer) in r[3].split(',').zip(r[column].split(';')) {
                if matches!(answer, "no" | "out") {
                    continue;
                }
                let mut partners = Vec::new();
                if answer != "?" {
                    for key in answer.split(',') {
                        let (pos, base) = key.split_at(key.len() - 1);
                        let row = cases.iter().position(|p| p[2] == pos).unwrap() + 1;
                        partners
                            .push(json!({"row":row,"change":format!("{}|{pos}|A|{base}",r[1])}));
                    }
                    partners.sort_by_key(|p| p["row"].as_u64());
                }
                expected.push(json!([i + 1, alt, partners, answer != "?"]));
            }
        }
        let filter = "pass and two_hits";
        let args = [
            &[
                "--json",
                "vcf",
                "-",
                "--fields",
                "clinvar",
                "--filter",
                filter,
                "--sex",
                sex,
                "--batch-size",
                "3",
                "--parallel",
                "2",
                "--keep-unknown",
            ][..],
            &ROLES,
        ]
        .concat();
        let (out, calls) = pipe(service, &file, &args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(summary(&out)["alleles_unknown"], 15);
        for ruled_out in ["|106|", "|123|", "|148|"] {
            assert!(!calls.iter().any(|call| call.body.contains(ruled_out)));
        }
        let mut found = Vec::new();
        for row in rows(&out) {
            for a in row["alts"].as_array().unwrap() {
                let matched = row["matched"].as_array().unwrap().contains(&a["alt"]);
                found.push(json!([row["row"], a["alt"], a["partners"], matched]));
            }
        }
        assert_eq!(found, expected);
        check_session(&file, sex, filter, &expected);
    }
}

fn check_session(file: &str, sex: &str, filter: &str, expected: &[serde_json::Value]) {
    let mut ask = json!({"filter":"two_hits and (pass and quality > 0)","roles":{"child":"K","father":"D","mother":"M","sex":sex},"keepUnknown":true});
    let mut page = Page::open(&service, file, &ask).unwrap();
    let look = json!({"do":"page","from":0,"count":100});
    for line in [
        "two_hits and (pass and quality > 0)",
        "position = 101 and two_hits",
        filter,
    ] {
        ask["filter"] = json!(line);
        page.ask(&json!({"do":"ask","ask":ask})).unwrap();
        page.work().unwrap();
        let result = page.wait(&look).unwrap();
        let entries = result["entries"].as_array().unwrap();
        if line.starts_with("position") {
            assert!(entries.is_empty());
            continue;
        }
        assert_eq!(page.progress()["unknown"], 15);
        let found: Vec<_> = entries
            .iter()
            .map(|a| {
                json!([
                    a["row"],
                    a["alt"],
                    a["partners"],
                    a["partners"].as_array().is_some_and(|ps| !ps.is_empty())
                ])
            })
            .collect();
        assert_eq!(found, expected);
    }
    ask["filter"] = json!("pass");
    page.ask(&json!({"do":"ask","ask":ask})).unwrap();
    page.work().unwrap();
    let plain = page.wait(&look).unwrap();
    assert!(plain["entries"][0].get("partners").is_none());
    let mut page = Page::open(&service, file, &ask).unwrap();
    let counts = page.counts(&[filter], "").unwrap();
    assert_eq!(counts[0]["results"], expected.len() - 15);
    assert_eq!(counts[0]["unknown"], 15);
}

#[test]
fn two_changes_at_one_place_need_a_gene_in_common() {
    // On row 1 both lie in TWO, and on row 2 each has a gene of its own.
    let service = |call: &Call| {
        super::lookups::reply_to(call, &|input| {
            let genes: &[_] = match input {
                "chr1|201|A|C" => &["ONE", "TWO"],
                "chr1|202|A|C" => &["THREE", "FOUR"],
                "chr1|202|A|G" => &["FIVE"],
                _ => &["TWO"],
            };
            let name = |gene| json!({"gene":gene,"canonical":true,"transcript":"NM_000001.1","hgvs_c":"NM_000001.1:c.1A>C","consequence":"missense"});
            let names: Vec<_> = genes.iter().map(name).collect();
            json!({"names":names,"clinvar":{"status":"no_match"}})
        })
    };
    let row = |pos| format!("1\t{pos}\t.\tA\tC,G\t50\tPASS\t.\tGT\t1/2\t0/1\t1/1\n");
    let file = format!("{HEADER}{COLUMNS}{}{}", row(201), row(202));
    let args = [
        &["--json", "vcf", "-", "--filter", "two_hits", "--fields"][..],
        &["clinvar", "--keep-unknown"],
        &ROLES,
    ];
    let (out, _) = pipe(service, &file, &args.concat());
    let rows = rows(&out);
    assert_eq!(rows.len(), 1);
    let partners: Vec<_> = (0..2).map(|i| &rows[0]["alts"][i]["partners"]).collect();
    assert_eq!(
        json!(partners),
        json!([
            [{"row":1,"change":"1|201|A|G","gene":"TWO"}],
            [{"row":1,"change":"1|201|A|C","gene":"TWO"}]
        ])
    );
}

#[test]
fn two_hits_refuses_ambiguous_filters_and_offline_use_before_sending() {
    for line in [
        "not two_hits",
        "pass or two_hits",
        "pass and (two_hits or quality > 3)",
        "not (pass and two_hits)",
        "two_hits = missing",
        "two_hits",
    ] {
        let (out, calls) = pipe(service, "", &["vcf", "-", "--no-lookup", "--filter", line]);
        let said = String::from_utf8_lossy(&out.stderr);
        let fix = if line == "two_hits" {
            "--no-lookup"
        } else {
            "pass and two_hits"
        };
        assert!(said.contains(fix) && said.contains("two_hits"), "{said}");
        assert!(calls.is_empty());
    }
}

#[test]
fn rare_runs_before_the_gene_request_on_both_readers() {
    let file = format!(
        "{HEADER}{COLUMNS}chr7\t117559401\t.\tG\tA\t50\tPASS\t.\tGT\t0/1\t0/1\t0/0\nchr7\t117559590\t.\tATCT\tA\t50\tPASS\t.\tGT\t0/1\t0/0\t0/1\n"
    );
    let service = |call: &Call| {
        super::frequency::with_gnomad(call, &|c| {
            super::lookups::reply_to(
                c,
                &|_| json!({"names":[{"gene":"ONE","transcript":"NM_000001.1","canonical":true,"hgvs_c":"NM_000001.1:c.1G>A","consequence":"missense"}],"clinvar":{"status":"no_match"}}),
            )
        })
    };
    let args = [
        &[
            "--json",
            "vcf",
            "-",
            "--filter",
            "rare and two_hits",
            "--fields",
            "clinvar",
        ][..],
        &ROLES,
    ]
    .concat();
    let (out, calls) = pipe(service, &file, &args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(rows(&out).is_empty());
    assert_eq!(summary(&out)["alleles_unknown"], 0);
    let asks_gene = |call: &Call| call.body.contains("names");
    let asked = super::asked(&calls.into_iter().filter(asks_gene).collect::<Vec<_>>());
    assert_eq!(asked, [json!(["chr7|117559401|G|A"])]);
    let roles = json!({"child":"K","father":"D","mother":"M"});
    let check = |call: &Call| {
        assert!(
            !asks_gene(call) || !call.body.contains("117559590"),
            "{}",
            call.body
        );
        service(call)
    };
    let mut page = Page::open(
        &check,
        &file,
        &json!({"filter":"two_hits and rare","roles":roles}),
    )
    .unwrap();
    assert_eq!(page.progress()["results"], 0);
    assert_eq!(page.progress()["unknown"], 0);
    page.service = &service;
    page.ask(&json!({"do":"ask","ask":{"filter":"two_hits","roles":roles}}))
        .unwrap();
    page.work().unwrap();
    assert_eq!(page.progress()["results"], 2);
}

#[test]
fn phase_alone_does_not_need_parent_columns_or_adjacent_rows() {
    let mut file = format!(
        "{HEADER}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tK\n1\t113\t.\tA\tC\t50\tPASS\t.\tGT:PS\t0|1:4\n"
    );
    file += &"1\t106\t.\tA\tC\t50\tLow\t.\tGT\t0/0\n".repeat(5000);
    file += "chr1\t114\t.\tA\tC\t50\tPASS\t.\tPS:GT\t4:1|0\n";
    let (out, _) = pipe(
        service,
        &file,
        &[
            "--json",
            "vcf",
            "-",
            "--fields",
            "clinvar",
            "--child",
            "K",
            "--filter",
            "(TWO_HITS AND pass)",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows = rows(&out);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0]["alts"][0]["partners"],
        json!([{"row":5002,"change":"1|114|A|C"}])
    );
    assert_eq!(
        rows[1]["alts"][0]["partners"],
        json!([{"row":1,"change":"1|113|A|C"}])
    );
}

// Each gene stands for an independent two-site family. Enumerate all assignments of
// parental copies consistent with the calls. Unanimity across assignments is proof.
#[test]
fn two_hits_agrees_with_all_possible_transmissions_in_500_families() {
    let (file, expected) = random_families();
    check_families(&file, &expected);
}

fn random_families() -> (String, Vec<(usize, Option<usize>)>) {
    let mut dice = super::generated::Dice(7149);
    let mut file = format!("{HEADER}{COLUMNS}");
    let mut expected = Vec::new();
    let mut sites = vec![String::new(); 1000];
    for family in 0..500 {
        let mut possible = vec![(0, 0), (0, 1), (1, 0), (1, 1)];
        let mut phase = [None, None];
        let mut unresolved = false;
        let mut impossible = false;
        for site in 0..2 {
            let n = family + 500 * site;
            let dad = dice.pick(&["0/0", "0/1", "0/1", "./."]);
            let mum = dice.pick(&["0/0", "0/1", "0/0", "./."]);
            let kid = dice.pick(&[
                "./.", "1/1", "0/0", "0/1", "0|1:2", "1|0:2", "1|0:3", "0/1:2",
            ]);
            let quality = dice.pick(&[".", "50", "50", "50", "10"]);
            impossible |= matches!(kid, "1/1" | "0/0") || quality == "10";
            unresolved |= kid == "./." || quality == ".";
            if kid.contains('|') {
                phase[site] = kid.split_once(':')
            }
            if (dad, mum) == ("0/1", "0/0") || (dad, mum) == ("0/0", "0/1") {
                possible.retain(|&(a, b)| [a, b][site] == usize::from(mum == "0/1"));
            }
            sites[n] = format!(
                "1\t{}\t.\tA\tC\t{quality}\tPASS\t.\tGT:PS\t{kid}\t{dad}\t{mum}\n",
                n + 1
            );
        }
        let opposite = possible.iter().all(|(a, b)| a != b);
        let same = possible.iter().all(|(a, b)| a == b);
        let linked = match phase {
            [Some((a, x)), Some((b, y))] if x == y => Some(a != b),
            _ => None,
        };
        if impossible || same || (!opposite && linked == Some(false)) {
            continue;
        }
        for (row, other) in [(family + 1, family + 501), (family + 501, family + 1)] {
            expected.push((
                row,
                (!unresolved && linked.unwrap_or(opposite)).then_some(other),
            ));
        }
    }
    file += &sites.concat();
    expected.sort_unstable();
    (file, expected)
}

fn check_families(file: &str, expected: &[(usize, Option<usize>)]) {
    let service = |call: &Call| {
        super::lookups::reply_to(call, &|input| {
            let pos: usize = input.split('|').nth(1).unwrap().parse().unwrap();
            let gene = format!("G{}", (pos - 1) % 500);
            json!({"names":[{"gene":gene,"transcript":"NM_000001.1","canonical":true,"hgvs_c":"NM_000001.1:c.1A>C"}],"clinvar":{"status":"no_match"}})
        })
    };
    let args = [
        &[
            "--json",
            "vcf",
            "-",
            "--filter",
            "quality > 30 and two_hits",
            "--fields",
            "clinvar",
            "--keep-unknown",
        ][..],
        &ROLES,
    ]
    .concat();
    let (out, _) = pipe(service, file, &args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let got: Vec<_> = rows(&out)
        .iter()
        .map(|r| {
            let partners = &r["alts"][0]["partners"];
            let row = partners[0]["row"].as_u64().map(|n| n as usize);
            assert_eq!(
                r["matched"],
                if row.is_some() {
                    json!(["C"])
                } else {
                    json!([])
                }
            );
            (r["row"].as_u64().unwrap() as usize, row)
        })
        .collect();
    assert_eq!(got, expected);
    let mut page=Page::open(&service,file,&json!({"filter":"quality > 30 and two_hits","roles":{"child":"K","father":"D","mother":"M"},"keepUnknown":true})).unwrap();
    let result = page
        .wait(&json!({"do":"page","from":0,"count":1000}))
        .unwrap();
    let seen: Vec<_> = result["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["row"].as_u64().unwrap() as usize,
                e["partners"][0]["row"].as_u64().map(|n| n as usize),
            )
        })
        .collect();
    assert_eq!(seen, expected);
}

#[test]
fn a_gene_without_a_default_transcript_can_be_shared() {
    let svc = |call: &Call| {
        let (status, body, headers) = service(call);
        let mut reply: serde_json::Value = serde_json::from_str(&body).unwrap();
        for row in reply["results"].as_array_mut().unwrap() {
            if row["input"].as_str().unwrap().contains("|101|") {
                row["names"] = json!([]);
                row["names_available"] = json!(0);
                row["genes_without_canonical"] = json!(["Separate"]);
            }
        }
        (status, reply.to_string(), headers)
    };
    let (out, _) = pipe(
        svc,
        PAIR,
        &[
            "--json", "vcf", "-", "--filter", "two_hits", "--fields", "clinvar",
        ],
    );
    assert_eq!(
        rows(&out)
            .iter()
            .map(|r| r["row"].clone())
            .collect::<Vec<_>>(),
        [1, 2]
    );
}

#[test]
fn pc_is_shared_even_when_lrfn4_comes_first() {
    let file = include_str!("../../../../conformance/files/pc.vcf");
    let replies: serde_json::Value =
        serde_json::from_str(include_str!("../../../../conformance/files/pc.json")).unwrap();
    let service = |call: &Call| super::lookups::reply_to(call, &|input| replies[input].clone());
    let expected = json!([
        [1, [{"row":2,"change":"11|66851944|C|T","gene":"PC"}]],
        [2, [{"row":1,"change":"11|66860169|G|T","gene":"PC"}]]
    ]);
    let (out, _) = pipe(
        service,
        file,
        &[
            "--json", "vcf", "-", "--filter", "two_hits", "--fields", "names",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let found: Vec<_> = rows(&out)
        .iter()
        .map(|r| json!([r["row"], r["alts"][0]["partners"]]))
        .collect();
    assert_eq!(json!(found), expected);
    let mut page = Page::open(&service, file, &json!({"filter":"two_hits"})).unwrap();
    let result = page
        .wait(&json!({"do":"page","from":0,"count":10}))
        .unwrap();
    let found: Vec<_> = result["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| json!([e["row"], e["partners"]]))
        .collect();
    assert_eq!(json!(found), expected);
    hgvs_loopback::serve(
        |call| super::in_a_page::complete(&service, call),
        |url| {
            let v =
                hgvs_sh::Vcf::read_with_cancel(std::io::Cursor::new(file), hgvs_sh::Cancel::new())
                    .unwrap()
                    .with_client(&hgvs_sh::Client::new(url).unwrap());
            let rows = v
                .rows()
                .filter("two_hits")
                .columns(["row"])
                .collect()
                .unwrap();
            let genes: Vec<_> = rows
                .iter()
                .map(|r| r.partners.as_ref().unwrap()[0].gene.as_deref())
                .collect();
            assert_eq!(genes, [Some("PC"), Some("PC")]);
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn two_hits_lists_a_partner_once_even_with_two_shared_genes() {
    let mut file = format!("{HEADER}{COLUMNS}");
    for (i, parents) in ["0/1\t0/0", "0/0\t0/1", "0/0\t0/1", "0/0\t0/1"]
        .iter()
        .enumerate()
    {
        file += &format!("1\t{}\t.\tA\tC\t50\tPASS\t.\tGT\t0/1\t{parents}\n", i + 1);
    }
    let service = |call: &Call| {
        super::lookups::reply_to(call, &|input| {
            let name = |gene, id, tx| json!({"gene":gene,"gene_id":id,"canonical":true,"transcript":tx,"hgvs_c":format!("{tx}:c.1A>C"),"consequence":"missense"});
            let first = match input {
                "chr1|1|A|C" => name("OLD", 1, "NM_000001.1"),
                "chr1|2|A|C" => name("NEW", 1, "NM_000001.1"),
                "chr1|3|A|C" => name("OLD", 2, "NM_000001.1"),
                _ => name("OTHER", 3, "NM_000001.1"),
            };
            let second = if input == "chr1|4|A|C" {
                "UNRELATED"
            } else {
                "SECOND"
            };
            json!({"names":[first,name(second,4,"NM_000002.1")],"clinvar":{"status":"no_match"}})
        })
    };
    let args = [
        &[
            "--json", "vcf", "-", "--filter", "two_hits", "--fields", "clinvar", "--sample", "D",
        ][..],
        &ROLES,
    ]
    .concat();
    let (out, _) = pipe(service, &file, &args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let positions: Vec<_> = rows(&out).iter().map(|r| r["pos"].clone()).collect();
    assert_eq!(positions, [1, 2, 3]);
    assert_eq!(
        summary(&out)["alleles_unknown"],
        0,
        "row 4 is a definite no"
    );
    assert_eq!(
        rows(&out)[0]["alts"][0]["partners"],
        json!([
            {"row":2,"change":"1|2|A|C","gene":"SECOND"},
            {"row":3,"change":"1|3|A|C","gene":"OLD"}
        ])
    );
    let mut page = Page::open(
        &service,
        &file,
        &json!({"filter":"two_hits","roles":{"child":"K","father":"D","mother":"M"}}),
    )
    .unwrap();
    let values = page
        .wait(&json!({"do":"page","from":0,"count":10}))
        .unwrap();
    assert_eq!(
        values["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["row"].clone())
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(page.progress()["unknown"], 0);
    assert_eq!(
        values["entries"][2]["partners"],
        json!([{"row":1,"change":"1|1|A|C","gene":"OLD"}])
    );
    let args = [&args[..], &["--transcripts", "NM_000003.1"]].concat();
    let (out, _) = pipe(service, &file, &args);
    assert!(rows(&out).is_empty(), "an explicit non-overlap is no gene");
    assert_eq!(summary(&out)["alleles_unknown"], 4);
}

#[test]
fn a_missing_gene_after_a_lookup_failure_is_counted_even_when_hidden() {
    let file = format!("{HEADER}{COLUMNS}chr9\t1\t.\tA\tC\t50\tPASS\t.\tGT\t0/1\t0/1\t0/0\n");
    let args = [
        &[
            "--json", "vcf", "-", "--filter", "two_hits", "--fields", "clinvar",
        ][..],
        &ROLES,
    ]
    .concat();
    let (out, _) = pipe(super::lookups::service, &file, &args);
    assert_eq!(summary(&out)["alleles_unknown"], 1);
    assert_eq!(summary(&out)["rows_unknown"], 1);
    assert!(rows(&out).is_empty());
}

#[test]
fn a_possible_second_hit_keeps_both_rows_in_doubt() {
    let file = r#"##fileformat=VCFv4.2
##reference=GRCh38
##FORMAT=<ID=GT,Number=1,Type=String,Description="g">
##FORMAT=<ID=PS,Number=1,Type=Integer,Description="p">
#CHROM	POS	ID	REF	ALT	QUAL	FILTER	INFO	FORMAT	K	D	M
1	94008251	.	C	T	50	PASS	.	GT:PS	0|1:7	0/1:.	0/0:.
1	94011395	.	A	G	50	PASS	.	GT:PS	0|1:7	0/0:.	0/1:.
7	117587778	.	G	T	50	PASS	.	GT:PS	0/1:.	0/1:.	0/0:.
7	117642566	.	G	A	.	PASS	.	GT:PS	0/1:.	0/0:.	0/1:.
12	102840493	.	G	A	50	PASS	.	GT:PS	0/1:.	0/0:.	0/0:.
17	80104542	.	T	G	50	PASS	.	GT:PS	0/1:.	0/1:.	0/1:.
"#;
    let service = |call: &Call| {
        super::lookups::reply_to(call, &|input| {
            let gene = match input.split('|').next().unwrap() {
                "chr1" => "ABCA4",
                "chr7" => "CFTR",
                "chr12" => "LONE1",
                _ => "LONE2",
            };
            json!({"names":[{"gene":gene,"transcript":"NM_000001.1","canonical":true,"hgvs_c":"NM_000001.1:c.1A>C"}],"clinvar":{"status":"no_match"}})
        })
    };
    for (filter, matches, unknown) in [
        ("quality > 30 and two_hits", 0, 4),
        ("pass and two_hits", 2, 2),
    ] {
        let args = [
            &[
                "--json",
                "vcf",
                "-",
                "--filter",
                filter,
                "--fields",
                "clinvar",
                "--keep-unknown",
            ][..],
            &ROLES,
        ]
        .concat();
        let (out, calls) = pipe(service, file, &args);
        assert_eq!(summary(&out)["alleles_unknown"], unknown);
        assert_eq!(summary(&out)["alleles_matched"], matches);
        assert_eq!(
            rows(&out)
                .iter()
                .map(|r| r["row"].clone())
                .collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        assert_eq!(super::asked(&calls).len(), 1);
        let mut page=Page::open(&service,file,&json!({"filter":filter,"roles":{"child":"K","father":"D","mother":"M"},"keepUnknown":true})).unwrap();
        let shown = page
            .wait(&json!({"do":"page","from":0,"count":20}))
            .unwrap();
        assert_eq!(
            shown["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["row"].clone())
                .collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        assert_eq!(page.progress()["unknown"], unknown);
    }
}

#[test]
fn only_the_displayed_overlap_can_supply_a_gene() {
    let file = include_str!("../../../../conformance/files/two_hits.vcf");
    for shared in [true, false] {
        let svc = |call: &Call| {
            super::lookups::reply_to(call, &|input| {
                let first = input.contains("|101|");
                let name = |symbol, tx, canonical| json!({"gene":symbol,"transcript":tx,"canonical":canonical,"hgvs_c":format!("{tx}:c.1A>C"),"consequence":"missense"});
                let hidden = name(
                    if !shared || first { "XX" } else { "YY" },
                    "NM_000001.1",
                    true,
                );
                let visible = name(
                    if shared || first { "AA" } else { "BB" },
                    if first { "NM_000002.1" } else { "NM_000003.1" },
                    true,
                );
                json!({"names":[hidden,visible],"clinvar":{"status":"no_match"}})
            })
        };
        let line = "transcript in (NM_000002.1, NM_000003.1) and two_hits";
        for scope in ["canonical", "NM_000002.1,NM_000003.1"] {
            let shared = scope == "canonical" || shared;
            let (out, _) = pipe(
                svc,
                file,
                &[
                    "--tsv",
                    "vcf",
                    "-",
                    "--filter",
                    line,
                    "--columns",
                    "position,matched",
                    "--transcripts",
                    scope,
                ],
            );
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let table = String::from_utf8(out.stdout).unwrap();
            for pos in ["101", "102"] {
                assert_eq!(table.contains(pos), shared, "{table}");
            }
            let transcripts = if scope == "canonical" {
                json!(scope)
            } else {
                json!(scope.split(',').collect::<Vec<_>>())
            };
            let mut page = Page::open(
                &svc,
                file,
                &json!({"filter":line,"transcripts":transcripts}),
            )
            .unwrap();
            assert_eq!(page.progress()["results"], if shared { 2 } else { 0 });
        }
    }
}

#[test]
fn only_an_effective_genotype_can_exclude_a_hit() {
    for (format, kid, dad, other, yes, unknown) in [
        ("GT:PS:DP", "0|1:7", "1/1:.:0", "1|0:7", 2, 0),
        ("GT:PS:AD", "0|1:7", "1/1:.:0,0", "1|0:7", 2, 0),
        ("GT:DP", "0/1", "1/1:0", "0/1", 0, 2),
        ("GT:AD", "0/1", "1/1:0,0", "0/1", 0, 2),
        ("GT", "0/1", "1", "0/1", 0, 0),
        ("GT", "0/1", "1/1", "0/1", 0, 0),
    ] {
        let file = format!(
            "{HEADER}{COLUMNS}1\t101\t.\tA\tC\t50\tPASS\t.\t{format}\t{kid}\t{dad}\t0/0\n1\t102\t.\tA\tG\t50\tPASS\t.\t{format}\t{other}\t0/0\t0/1\n"
        );
        let args = [
            &[
                "--json", "vcf", "-", "--filter", "two_hits", "--fields", "clinvar",
            ][..],
            &ROLES,
        ]
        .concat();
        let (out, _) = pipe(service, &file, &args);
        assert_eq!(summary(&out)["alleles_matched"], yes, "{dad}");
        assert_eq!(summary(&out)["alleles_unknown"], unknown, "{dad}");
        let mut page = Page::open(
            &service,
            &file,
            &json!({"filter":"two_hits","roles":{"child":"K","father":"D","mother":"M"}}),
        )
        .unwrap();
        assert_eq!(page.progress()["results"], yes, "{dad}");
        assert_eq!(page.progress()["unknown"], unknown, "{dad}");
    }
}

const PAIR: &str = include_str!("../../../../conformance/files/two_hits.vcf");

#[test]
fn counts_wait_for_both_transmissions() {
    let line = "pass and two_hits";
    let mut page = Page::open(&service, PAIR, &json!({"columns":["position"]})).unwrap();
    let counts = json!({"do":"counts","filters":[line]});
    assert!(page.wait(&counts).unwrap()[0].get("soFar").is_some());
    assert!(page.look_up(20));
    let immediate = page.ask(&counts).unwrap();
    assert!(
        immediate.is_null() || immediate[0]["results"] == 2,
        "{immediate}"
    );
    assert_eq!(page.wait(&counts).unwrap()[0]["results"], 2);
    for (kind, key) in [
        ("family", "whole"),
        ("shares", "total"),
        ("effects", "total"),
    ] {
        let call = json!({"do":"diagram","kind":kind,"within":line});
        page.wait(&call).unwrap();
        page.work().unwrap();
        let d = page.wait(&call).unwrap();
        assert_eq!(d[key]["count"], 2, "{kind} {d}");
    }
}

#[test]
fn the_command_counts_only_the_completed_pair() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/files/two_hits.vcf"
    );
    let (out, _) = pipe(
        |call| super::in_a_page::complete(&service, call),
        "",
        &[
            "--json",
            "vcf",
            path,
            "--counts",
            "--filter",
            "pass and two_hits",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    for (group, part) in [
        ("family", "whole"),
        ("shares", "total"),
        ("effects", "total"),
    ] {
        let row = rows
            .iter()
            .find(|r| r["group"] == group && r["part"] == part)
            .unwrap();
        assert_eq!(row["count"], 2, "{row}");
    }
}

#[test]
fn choices_and_conditions_use_final_partners() {
    let file = format!("{PAIR}1\t103\t.\tA\tC\t41\tPASS\t.\tGT\t0/1\t0/1\t0/0\n");
    for keep in [false, true] {
        let mut page = Page::open(
            &service,
            &file,
            &json!({"filter":"pass and two_hits","keepUnknown":keep}),
        )
        .unwrap();
        let choices = page.wait(&json!({"do":"choices","field":"gene"})).unwrap();
        assert_eq!(
            choices["values"],
            json!([{"value":"Separate","count":2}]),
            "{choices}"
        );
    }
    let same = file
        .replace("0/1\t0/0\t0/1", "0/1\t0/1\t0/0")
        .replace("\t.\tPASS", "\t41\tPASS");
    let mut page = Page::open(
        &service,
        &same,
        &json!({"filter":"two_hits and quality > 100"}),
    )
    .unwrap();
    let conditions = page.progress()["conditions"].clone();
    assert_eq!(conditions[0]["variants"], 0, "{conditions}");
    assert_eq!(conditions[1]["variants"], 0);
}

#[test]
fn an_undecided_frequency_preserves_both_genes_without_offering_a_false_fix() {
    for (kid, failed) in [("0/1", false), ("./.", false), ("0/1", true)] {
        let service = |call: &Call| {
            let (status, data, headers) = super::frequency::with_gnomad(call, &|c| {
                super::lookups::reply_to(c, &|_| {
                    json!({
                        "names":[{"gene":"CFTR","canonical":true,"transcript":"NM_000001.1","hgvs_c":"NM_000001.1:c.1G>A","consequence":"missense"}],"clinvar":{"status":"no_match"}
                    })
                })
            });
            if failed && call.body.contains("gnomad") && !call.body.contains("names") {
                let mut data: serde_json::Value = serde_json::from_str(&data).unwrap();
                for item in data["results"].as_array_mut().unwrap() {
                    if item["input"].as_str().unwrap().contains("|117642566|") {
                        *item = json!({"status":"error", "input":item["input"], "error":{"code":"internal_error","message":"No frequency."}});
                    }
                }
                (status, data.to_string(), headers)
            } else {
                (status, data, headers)
            }
        };
        let file = format!(
            "{HEADER}{COLUMNS}7\t117559401\t.\tG\tA\t50\tPASS\t.\tGT\t0/1\t0/1\t0/0\n7\t117642566\t.\tG\tA\t50\tPASS\t.\tGT\t{kid}\t0/0\t0/1\n"
        );
        let line = "rare and two_hits";
        let args = [
            &[
                "--tsv",
                "vcf",
                "-",
                "--filter",
                line,
                "--columns",
                "position,gene,matched",
            ][..],
            &ROLES,
        ]
        .concat();
        let (out, calls) = pipe(service, &file, &args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success()
                && summary(&out)["alleles_unknown"] == 2
                && err.contains("a second hit"),
            "{err}"
        );
        assert!(!err.contains("gnomad_max_af = missing"), "{err}");
        let names = super::asked(
            &calls
                .into_iter()
                .filter(|c| c.body.contains("names"))
                .collect::<Vec<_>>(),
        );
        assert_eq!(names, [json!(["chr7|117559401|G|A", "chr7|117642566|G|A"])]);
        let args = [&args[..], &["--keep-unknown"]].concat();
        let (out, _) = pipe(service, &file, &args);
        let table = String::from_utf8(out.stdout).unwrap();
        assert_eq!(table.matches("CFTR").count(), 2, "{table}");
        let mut page=Page::open(&service,&file,&json!({"filter":line,"keepUnknown":true,"columns":["position","gene","matched"],"roles":{"child":"K","father":"D","mother":"M"}})).unwrap();
        assert_eq!(page.progress()["unknown"], 2, "{}", page.progress());
        assert_eq!(page.save("tsv").unwrap(), table);
    }
}

#[test]
fn a_share_cannot_be_recovered_independently_of_its_partner() {
    let file = PAIR
        .replace("GT\t0/1", "GT:DP:AD:AF\t0/1:10:5,5:0.5")
        .replace("0.5\t0/0", "0.16\t0/0")
        .replace("10:5,5:0.16", "9:9,0:0.16");
    let line = "allele_fraction >= 0.1 and two_hits";
    let args = ["--filter", line, "--fields", "clinvar"];
    let (out, _) = pipe(
        service,
        &file,
        &[&["--json", "vcf", "-"][..], &args].concat(),
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("left-out-by-share"));
    let args = [&["--left-out-by-share"][..], &args].concat();
    let (out, calls) = pipe(service, &file, &[&["vcf", "-"][..], &args].concat());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success()
            && calls.is_empty()
            && err.contains("two_hits")
            && err.contains("--left-out-by-share"),
        "{err}"
    );
    let fault =
        super::in_a_page::fault(&service, &file, &["--filter", line, "--left-out-by-share"])
            .unwrap();
    assert!(fault.to_string().contains("two_hits"));
}

#[test]
fn guide_the_writer_to_the_usable_form_and_point_at_the_bad_occurrence() {
    for line in [
        "two_hits = true",
        "two_hits > 1",
        "two_hits and not two_hits",
    ] {
        let (out, _) = pipe(service, "", &["--json", "vcf", "-", "--filter", line]);
        let fault: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        let message = fault["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("two_hits") && !message.contains("not two_hits"),
            "{message}"
        );
        let page = super::in_a_page::fault(&service, PAIR, &["--filter", line]).unwrap();
        assert_eq!(page["message"], message, "{page}");
        if line.contains("not") {
            assert_eq!(fault["error"]["details"]["position"], 18);
            assert_eq!(page["position"], 18, "{page}");
        }
    }
}

#[test]
fn a_broken_row_or_batch_means_start_from_the_first_change() {
    for malformed in [true, false] {
        let mut file = format!("{HEADER}{COLUMNS}");
        for n in 101..113 {
            file += &format!("1\t{n}\t.\tA\tC\t41\tPASS\t.\tGT\t0/1\t0/1\t0/0\n");
        }
        if malformed {
            file += "broken\n";
        }
        let respond = |call: &Call| {
            if !malformed && call.body.contains("|105|") {
                (200, "{}".into(), vec![])
            } else {
                service(call)
            }
        };
        let args = [
            &[
                "--json",
                "vcf",
                "-",
                "--batch-size",
                "2",
                "--parallel",
                "1",
                "--fields",
                "clinvar",
                "--filter",
                "two_hits",
            ][..],
            &ROLES,
        ]
        .concat();
        let (out, _) = pipe(respond, &file, &args);
        assert!(out.stdout.is_empty() && !out.status.success());
        let error: serde_json::Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(error["first_unfinished"], 1, "{error}");
        assert!(
            error["error"]["message"]
                .as_str()
                .unwrap()
                .contains("whole file"),
            "{error}"
        );
    }
}

#[test]
fn a_stopped_session_with_only_the_second_lookup_pending_still_needs_row_one() {
    let file = PAIR.replace("C\t.\tPASS", "C\t.\tLowQual");
    for check in ["count", "family", "ordinary"] {
        hgvs_loopback::serve(
            |_call| (200, "{}".into(), vec![]),
            |url| {
                let session = hgvs_sh::Vcf::read_with_cancel(
                    std::io::Cursor::new(file.clone()),
                    hgvs_sh::Cancel::new(),
                )
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap());
                let line = Some("pass and two_hits");
                let err = match check {
                    "count" => session.count(line).unwrap_err(),
                    "family" => session.family_counts(line).unwrap_err(),
                    _ => session.count(Some("pass and gene = CFTR")).unwrap_err(),
                };
                let pairs = check != "ordinary";
                assert_eq!(
                    err.first_unfinished(),
                    Some(if pairs { 1 } else { 2 }),
                    "{err}"
                );
                assert_eq!(err.to_string().contains("whole file"), pairs, "{err}");
                Ok(())
            },
        )
        .unwrap();
    }
}

#[test]
fn refusing_to_drop_a_note_on_the_second_hit_requires_the_whole_file() {
    let file = PAIR.replace("G\t.\tPASS\t.", "G\t.\tPASS\tHGVS_my_note=keep");
    let path = std::env::temp_dir().join(format!("two-hits-{}.tsv", std::process::id()));
    hgvs_loopback::serve(
        |call| super::in_a_page::complete(&service, call),
        |url| {
            let err = hgvs_sh::VcfStream::read(std::io::Cursor::new(file))
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap())
                .filter("two_hits")
                .save(&path)
                .unwrap_err();
            assert!(err.to_string().contains("lose a note"), "{err}");
            assert_eq!(err.first_unfinished(), Some(1));
            assert!(err.to_string().contains("whole file"), "{err}");
            assert!(!path.exists());
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn stopping_during_replay_needs_both_rows_again() {
    hgvs_loopback::serve(
        |call| super::in_a_page::complete(&service, call),
        |url| {
            let cancel = hgvs_sh::Cancel::new();
            let mut rows = hgvs_sh::VcfStream::read(PAIR.as_bytes())
                .unwrap()
                .with_client(&hgvs_sh::Client::new(url).unwrap())
                .filter("two_hits")
                .with_cancel(cancel.clone())
                .into_iter();
            assert_eq!(rows.next().unwrap().unwrap().row, 1);
            cancel.cancel();
            let err = rows.next().unwrap().unwrap_err();
            assert_eq!(err.first_unfinished(), Some(1));
            assert!(err.to_string().contains("whole file"), "{err}");
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn a_missing_gene_leaves_only_its_own_allele_unknown() {
    let cmd = [
        "--json",
        "vcf",
        "-",
        "--filter",
        "two_hits",
        "--fields",
        "clinvar",
        "--keep-unknown",
    ];
    for kind in [
        "reference_mismatch",
        "internal_error",
        "no_overlap",
        "empty",
    ] {
        let answer = |call: &Call| {
            let (status, data, h) = service(call);
            let mut data: serde_json::Value = serde_json::from_str(&data).unwrap();
            for item in data["results"].as_array_mut().unwrap() {
                if !item["input"].as_str().unwrap().contains("|102|") {
                    continue;
                }
                match kind {
                    "empty" => {
                        item["names"] = json!([]);
                        item["names_available"] = json!(0);
                    }
                    "no_overlap" => {
                        item["names"] = json!([{"transcript":"NM_000001.1","gene":"Separate","canonical":false,"error":{"code":"no_overlap","message":"Not here."}}]);
                    }
                    _ => {
                        *item = json!({"status":"error","input":item["input"],"error":{"code":kind,"message":"No answer."}})
                    }
                }
            }
            (status, data.to_string(), h)
        };
        let (out, _) = pipe(answer, PAIR, &cmd);
        assert_eq!(summary(&out)["alleles_unknown"], 1, "{kind}");
        assert_eq!(
            rows(&out)
                .iter()
                .map(|r| r["row"].clone())
                .collect::<Vec<_>>(),
            [2],
            "{kind}"
        );
        let mut page = Page::open(
            &answer,
            PAIR,
            &json!({"filter":"two_hits","keepUnknown":true}),
        )
        .unwrap();
        let result = page
            .wait(&json!({"do":"page","from":0,"count":10}))
            .unwrap();
        let entries = result["entries"].as_array().unwrap();
        assert_eq!(
            entries.iter().map(|e| e["row"].clone()).collect::<Vec<_>>(),
            [2],
            "{kind}"
        );
        assert_eq!(page.progress()["unknown"], 1);
    }
}

#[test]
fn missing_quality_does_not_override_exclusions_or_fetch_their_genes() {
    let line = "quality > 30 and two_hits";
    for (kid, dad, mum, asked) in [
        ("0/0", "0/0", "0/1", false),
        ("1/1", "0/0", "0/1", false),
        ("0/1", "0/0", "1/1", false),
        ("0/1", "0/1", "0/0", true),
    ] {
        let file = PAIR
            .replace("C\t.\tPASS", "C\t50\tPASS")
            .replace("GT\t0/1\t0/0\t0/1", &format!("GT\t{kid}\t{dad}\t{mum}"));
        let check = |call: &Call| {
            if call.method == "POST" {
                assert_eq!(call.body.contains("|102|"), asked, "{}", call.body);
            }
            service(call)
        };
        let (out, _) = pipe(
            check,
            &file,
            &[
                "--json",
                "vcf",
                "-",
                "--fields",
                "clinvar",
                "--filter",
                line,
                "--keep-unknown",
            ],
        );
        assert_eq!(summary(&out)["alleles_unknown"], 0);
        assert!(rows(&out).is_empty());
        let mut page =
            Page::open(&check, &file, &json!({"filter":line,"keepUnknown":true})).unwrap();
        assert_eq!(page.progress()["unknown"], 0);
        assert_eq!(page.progress()["listed"], 0);
    }
}

#[test]
fn a_diagram_can_ask_about_phase_first() {
    let file = PAIR
        .replace("GT\t0/1\t0/1\t0/0", "GT:PS\t1|0:7\t./.\t./.")
        .replace("GT\t0/1\t0/0\t0/1", "GT:PS\t0|1:7\t./.\t./.");
    let mut page = Page::open(&service, &file, &json!({"columns":["position"]})).unwrap();
    let call = json!({"do":"diagram","kind":"family","within":"two_hits"});
    let pending = page.wait(&call).unwrap();
    assert!(pending.get("soFar").is_some(), "{pending}");
    page.work().unwrap();
    let result = page.wait(&call).unwrap();
    assert_eq!(result["whole"]["count"], 2, "{result}");
}

#[test]
fn two_hits_counts_report_the_unresolved_allele_and_explain_offline_use() {
    let text = include_str!("../../../../conformance/files/family-hits.vcf");
    let q = &serde_json::from_str::<serde_json::Value>(include_str!(
        "../../../../conformance/files/questions.json"
    ))
    .unwrap()["twoHits"];
    let (local, calls) = pipe(service, text, &["vcf", "-", "--counts", "--no-lookup"]);
    assert!(calls.is_empty());
    assert!(String::from_utf8_lossy(&local.stdout).contains(q["omitted"].as_str().unwrap()));
    let (out, _) = pipe(
        |call| super::in_a_page::complete(&service, call),
        text,
        &[
            "vcf",
            "-",
            "--counts",
            "--json",
            "--filter",
            "two_hits and pass",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let find = |part: &str| rows.iter().find(|r| r["part"] == part).unwrap();
    assert_eq!(find("two_hits.count")["count"], q["yes"]);
    assert_eq!(find("two_hits.unknown")["count"], q["unknown"]);
    assert_eq!(find("two_hits.unknown")["filter"], "");
}
