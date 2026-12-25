//! An empty cell and silence each mean that we looked and nothing was wrong, also with `--quiet`.

use super::{HEADER, ONE_PERSON, in_a_page, pipe, service};
use hgvs_loopback::Call;
use serde_json::{Value, json};

const HEADS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";

/// What `hgvs OPTIONS vcf - ARGS` writes, says and exits with.
fn run(vcf: &str, options: &[&str], args: &[&str]) -> (String, String, Option<i32>) {
    let args = [options, &["vcf", "-"], args].concat();
    let service = |call: &Call| in_a_page::complete(&answering, call);
    let out = pipe(service, vcf, &args).0;
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (text(out.stdout), text(out.stderr), out.status.code())
}

/// The stand-in, which fails on `T` and has no gnomAD at place 9.
fn answering(call: &Call) -> (u16, String, Vec<(String, String)>) {
    let (status, body, head) = service(call);
    let Ok(mut reply) = serde_json::from_str::<Value>(&body) else {
        return (status, body, head);
    };
    let fields =
        serde_json::from_str::<Value>(&call.body).unwrap_or_default()["fields"].to_string();
    for row in reply["results"].as_array_mut().into_iter().flatten() {
        let input = row["input"].as_str().unwrap().to_owned();
        if input.split('|').nth(3) == Some("T") {
            *row = json!({"status": "error", "input": input, "error": {"code": "timeout", "message": "Too slow"}});
        } else if fields.contains("gnomad") && row["status"] == "ok" {
            let is_far = input.contains("|9|");
            row["gnomad"] = json!({"status": if is_far { "not_covered" } else { "not_seen" }});
            // Only what was asked for comes back.
            if is_far && fields.contains("gnomad.reason") {
                row["gnomad"]["reason"] = json!("Nobody read it");
            }
            if !fields.contains("clinvar") {
                row.as_object_mut().unwrap().remove("clinvar");
            }
        }
    }
    if fields.contains("gnomad") {
        reply["releases"]["gnomad"] = json!("4.1");
    }
    (status, reply.to_string(), head)
}

#[test]
fn a_row_that_could_not_be_judged_is_counted_when_quiet_too() {
    let filter = ["--no-lookup", "--filter", "depth >= 20"];
    let vcf = format!(
        "{HEADER}##INFO=<ID=DP,Number=1,Type=Integer,Description=\"d\">\n{}\tFORMAT\tS\nchr1\t1\ta\tG\tA\t1\tPASS\t.\tGT:DP\t0/1:30\nchr1\t2\tb\tG\tA\t1\tPASS\t.\tGT:DP\t0/1:.\n",
        HEADS.trim_end()
    );
    let line = "1 row was left out because it couldn't be judged. 1 allele couldn't be judged: a value is missing. Add --keep-unknown to see it.\n";
    for form in [&["--out-format", "vcf"][..], &[]] {
        let args = [&filter[..], form].concat();
        let (written, said, code) = run(&vcf, &["-q"], &args);
        assert_eq!(said, line, "{form:?}");
        let (loud, _, usual) = run(&vcf, &[], &args);
        assert_eq!((written, code), (loud, usual));
    }
    let (_, said, code) = run(&vcf, &["-q", "--json"], &filter);
    let said: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(
        said,
        json!({"rows_unknown": 1, "alleles_unknown": 1, "alleles_unknown_reasons": {"a value is missing": 1}})
    );
    assert_eq!(code, Some(0));
    // Whoever keeps them sees them, and nothing is missing.
    let kept = [&filter[..], &["--keep-unknown"]].concat();
    assert_eq!(run(&vcf, &["-q"], &kept).1, "");
    let all = ["--no-lookup", "--filter", "position > 0"];
    assert_eq!(run(ONE_PERSON, &["-q"], &all).1, "");
}

#[test]
fn a_filter_that_misses_answers_says_so_when_quiet_too() {
    let vcf = format!(
        "{HEADER}{HEADS}chr1\t2\tnear\tG\tA\t1\tPASS\t.\nchr1\t9\tfar\tG\tA\t1\tPASS\t.\nchr1\t5\tlost\tG\tT\t1\tPASS\t.\n"
    );
    let (_, said, code) = run(&vcf, &["-q"], &["--filter", "gnomad_af < 0.01"]);
    assert_eq!(code, Some(4), "{said}");
    assert!(said.contains("the service failed"), "{said}");
    assert!(
        said.contains("gnomAD can't say how common 1 of the alleles looked up is"),
        "{said}"
    );
    let (_, said, _) = run(&vcf, &["-q"], &["--filter", "gene = BRCA1"]);
    assert!(said.contains("No lookup found the gene BRCA1."), "{said}");
}

#[test]
fn a_chosen_column_says_why_it_has_no_answer() {
    let vcf = format!(
        "{HEADER}{HEADS}chr1\t1\tgood\tG\tA\t1\tPASS\t.\nchr1\t5\tlost\tG\tT\t1\tPASS\t.\nchr1\t6\twrong\tG\tN\t1\tPASS\t.\nchr1\t7\tstar\tG\t*\t1\tPASS\t.\n"
    );
    let (table, _, code) = run(&vcf, &["--tsv"], &["--columns", "id,quality,clinvar"]);
    assert_eq!(
        table,
        "id\tquality\tclinvar\ngood\t1\t\nlost\t1\tcouldn't be looked up\nwrong\t1\trefused\nstar\t1\tnot looked up\n"
    );
    assert_eq!(code, Some(4));
    // The status says it better.
    let (table, _, _) = run(&vcf, &["--tsv"], &["--columns", "id,status,clinvar"]);
    assert_eq!(
        table,
        "id\tstatus\tclinvar\ngood\tok\t\nlost\terror\t\nwrong\terror\t\nstar\tnot_looked_up\t\n"
    );
}

/// A service that says this about the names of every variant.
fn naming(names: Value) -> impl Fn(&Call) -> (u16, String, Vec<(String, String)>) {
    move |call| {
        let (status, body, head) = in_a_page::complete(&service, call);
        let Ok(mut reply) = serde_json::from_str::<Value>(&body) else {
            return (status, body, head);
        };
        let asked: Value = serde_json::from_str(&call.body).unwrap();
        let has_clinvar = asked["fields"].to_string().contains("clinvar");
        if !has_clinvar {
            reply["releases"] = json!({"names": "2026-12-23"});
        }
        for row in reply["results"].as_array_mut().into_iter().flatten() {
            if !has_clinvar {
                row.as_object_mut().unwrap().remove("clinvar");
            }
            for (key, value) in names.as_object().unwrap() {
                row[key] = value.clone();
            }
        }
        (status, reply.to_string(), head)
    }
}

/// A transcript can be refused while the variant isn't.
#[test]
fn a_transcript_without_a_name_says_so() {
    let vcf = format!("{HEADER}{HEADS}chr1\t1\tx\tG\tA\t1\tPASS\t.\n");
    let table = |names: Value, columns: &str| {
        let service = naming(names);
        let args = ["--tsv", "vcf", "-", "--columns", columns];
        let out = pipe(service, &vcf, &args).0;
        let said = String::from_utf8(out.stderr).unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines().nth(1).unwrap_or(&said).to_owned()
    };
    let error = json!({"code": "out_of_bounds", "message": "Too far"});
    let name = |more: Value| {
        let mut name = json!({"transcript": "NM_1.1", "gene": "KRAS", "canonical": true});
        for (key, value) in more.as_object().unwrap() {
            name[key] = value.clone();
        }
        json!({"names": [name], "names_available": 1})
    };
    let refused = || name(json!({"error": error}));
    assert_eq!(table(refused(), "gene,hgvs_c"), "KRAS\trefused");
    assert_eq!(
        table(refused(), "hgvs_c,name.error_code"),
        "\tout_of_bounds"
    );
    let protein = || {
        name(
            json!({"hgvs_c": "NM_1.1:c.1A>G", "protein": {"prediction": "refused", "error": error}}),
        )
    };
    assert_eq!(table(protein(), "gene,protein"), "KRAS\trefused");
    assert_eq!(table(protein(), "protein,protein.prediction"), "\trefused");
    let none = || json!({"names": [], "names_available": 2, "genes_without_canonical": ["KRAS"]});
    assert_eq!(table(none(), "id,gene"), "x\tno default transcript");
    assert_eq!(table(none(), "gene,genes_without_canonical"), "\tKRAS");
}

/// The words are for a table that somebody saves. A page takes a cell for the value.
#[test]
fn a_page_shows_an_empty_cell_where_a_table_has_a_word() {
    let vcf = format!("{HEADER}{HEADS}chr1\t1\tx\tG\tA\t1\tPASS\t.\n");
    let error = json!({"code": "out_of_bounds", "message": "Too far"});
    let refused =
        json!({"transcript": "NM_1.1", "gene": "KRAS", "canonical": true, "error": error});
    let mut withheld = refused.clone();
    withheld.as_object_mut().unwrap().remove("error");
    withheld["hgvs_c"] = json!("NM_1.1:c.1A>G");
    withheld["protein"] = json!({"prediction": "refused", "error": error});
    let none = json!({"state": "none"});
    // What it says, the columns, what the page shows, what it saves, and the column that says why.
    let cases = [
        (
            json!({"names": [refused], "names_available": 1}),
            ["gene", "hgvs_c"],
            json!(["KRAS", ""]),
            "KRAS\trefused",
            ("name.error_code", json!("out_of_bounds")),
        ),
        (
            json!({"names": [withheld], "names_available": 1}),
            ["hgvs_c", "protein"],
            json!(["NM_1.1:c.1A>G", ""]),
            "NM_1.1:c.1A>G\trefused",
            ("protein.prediction", json!("refused")),
        ),
        (
            json!({"names": [], "names_available": 2, "genes_without_canonical": ["KRAS"]}),
            ["gene", "consequence"],
            json!([none, none]),
            "no default transcript\tno default transcript",
            ("genes_without_canonical", json!("KRAS")),
        ),
    ];
    for (names, columns, shown, saved, (why, reason)) in cases {
        let service = naming(names);
        let ask = |columns: &[&str]| json!({"columns": columns});
        let mut page = in_a_page::Page::open(&service, &vcf, &ask(&columns)).unwrap();
        assert_eq!(page.cells(), [shown], "{columns:?}");
        let columns = json!(columns);
        let table = page.save_as("tsv", &columns).unwrap();
        assert_eq!(table.lines().nth(1), Some(saved));
        let mut page = in_a_page::Page::open(&service, &vcf, &ask(&[why])).unwrap();
        assert_eq!(page.cells(), [json!([reason])]);
    }
}

/// Sorted by a value of its transcripts, a variant is there once for each, and not in their order.
#[test]
fn a_line_on_its_own_has_the_word_of_its_own_transcript() {
    let vcf = format!("{HEADER}{HEADS}chr1\t1\tx\tG\tA\t1\tPASS\t.\n");
    let error = json!({"code": "out_of_bounds", "message": "Too far"});
    let service = naming(json!({"names_available": 3, "names": [
        {"transcript": "NM_1.1", "gene": "KRAS", "canonical": true, "hgvs_c": "NM_1.1:c.1A>G"},
        {"transcript": "NM_2.1", "gene": "BRAF", "canonical": true, "hgvs_c": "NM_2.1:c.2A>G"},
        {"transcript": "NM_3.1", "gene": "ATM", "canonical": true, "error": error},
    ]}));
    let columns = ["gene", "hgvs_c"];
    let asked = ["--transcripts", "all", "--columns", "gene,hgvs_c"];
    for (order, lines) in [
        (
            &["--sort", "gene"][..],
            "ATM\trefused\nBRAF\tNM_2.1:c.2A>G\nKRAS\tNM_1.1:c.1A>G\n",
        ),
        (
            &["--sort", "gene desc"],
            "KRAS\tNM_1.1:c.1A>G\nBRAF\tNM_2.1:c.2A>G\nATM\trefused\n",
        ),
        (
            &["--filter", "gene in (ATM, KRAS)"],
            "KRAS\tNM_1.1:c.1A>G\nBRAF\tNM_2.1:c.2A>G\nATM\trefused\n",
        ),
        (
            &[],
            "KRAS\tNM_1.1:c.1A>G\nBRAF\tNM_2.1:c.2A>G\nATM\trefused\n",
        ),
    ] {
        let args = [&["--tsv", "vcf", "-"], &asked[..], order].concat();
        let out = pipe(&service, &vcf, &args).0;
        let wanted = format!("gene\thgvs_c\n{lines}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), wanted, "{order:?}");
        let mut ask = json!({"transcripts": "all", "columns": columns});
        if let [name, value] = order {
            ask[&name[2..]] = json!(value);
        }
        let mut page = in_a_page::Page::open(&service, &vcf, &ask).unwrap();
        assert_eq!(page.save("tsv").unwrap(), wanted, "{order:?}");
        let shown = page.cells();
        let refused = shown.iter().find(|line| line[0] == "ATM").unwrap();
        assert_eq!(refused, &json!(["ATM", ""]));
    }
}

/// The quote in front is for a spreadsheet.
#[test]
fn a_page_shows_a_text_of_the_file_as_it_is() {
    let vcf = format!("{HEADER}{HEADS}chr1\t1\t=1+1\tG\tA\t1\t-low\t.\n");
    let ask = json!({"columns": ["id", "filter", "hgvs_my_note"]});
    let mut page = in_a_page::Page::open(&service, &vcf, &ask).unwrap();
    let note = json!({"do": "set_note", "row": 1, "alt": "A", "text": "- ask again"});
    page.ask(&note).unwrap();
    assert_eq!(page.cells(), [json!(["=1+1", "-low", "- ask again"])]);
    let table = page.save("tsv").unwrap();
    assert_eq!(table.lines().nth(1), Some("'=1+1\t'-low\t'- ask again"));
}

#[test]
fn a_page_saves_the_same_words() {
    let vcf = format!(
        "{HEADER}{HEADS}chr1\t1\tgood\tG\tA\t1\tPASS\t.\nchr1\t6\twrong\tG\tN\t1\tPASS\t.\nchr1\t7\tstar\tG\t*\t1\tPASS\t.\n"
    );
    let ask = json!({"columns": ["id", "clinvar"]});
    let mut page = in_a_page::Page::open(&service, &vcf, &ask).unwrap();
    assert_eq!(
        page.save("tsv").unwrap(),
        "id\tclinvar\ngood\t\nwrong\trefused\nstar\tnot looked up\n"
    );
}

#[test]
fn a_cell_from_a_file_never_runs_as_a_formula() {
    let evil = ["=HYPERLINK(1)", "+1+1", "-1+1", "@SUM(1)", "\"open"];
    let rows: String = (1..)
        .zip(evil)
        .map(|(place, id)| format!("chr1\t{place}\t{id}\tG\tA\t-1.5\t=1+1\tDP=5\n"))
        .collect();
    let vcf = format!("{HEADER}{HEADS}{rows}");
    let (table, _, _) = run(
        &vcf,
        &["--tsv"],
        &["--no-lookup", "--columns", "id,filter,quality"],
    );
    let cells: Vec<Vec<_>> = table
        .lines()
        .skip(1)
        .map(|line| line.split('\t').collect())
        .collect();
    for (cells, id) in cells.iter().zip(evil) {
        let id = format!("'{id}");
        assert_eq!(cells[..], [&*id, "'=1+1", "-1.5"]);
    }
    assert_eq!(cells.len(), evil.len());
    // The usual columns, and what a page saves.
    let (table, _, _) = run(&vcf, &["--tsv"], &["--fields", "clinvar"]);
    let mut page = in_a_page::Page::open(&service, &vcf, &json!({"columns": ["id"]})).unwrap();
    let saved = page.save("tsv").unwrap();
    for id in evil {
        assert!(table.contains(&format!("\t'{id}\t")), "{table}");
        assert!(saved.contains(&format!("'{id}\n")), "{saved}");
    }
    // A VCF stays as it is.
    let (written, _, _) = run(&vcf, &[], &["--no-lookup", "--out-format", "vcf"]);
    assert_eq!(written, vcf);
}

#[test]
fn a_name_from_a_list_never_runs_as_a_formula() {
    let list = "=HYPERLINK(1)\n@SUM(1)\n";
    let answer = |call: &Call| {
        let asked: Value = serde_json::from_str(&call.body).unwrap_or_default();
        let rows = asked["variants"].as_array().into_iter().flatten();
        let rows: Vec<_> = rows
            .map(|input| json!({"status": "error", "input": input, "error": {"code": "invalid_input", "message": "No name"}}))
            .collect();
        let reply = json!({"assembly": "GRCh38", "releases": {"clinvar": "x"}, "results": rows});
        (200, reply.to_string(), Vec::new())
    };
    for command in ["annotate", "search", "parse"] {
        let out = pipe(answer, list, &["--tsv", command, "-"]).0;
        let table = String::from_utf8(out.stdout).unwrap();
        for name in list.lines() {
            assert!(
                table.contains(&format!("\n'{name}\t")),
                "{command}: {table}"
            );
        }
    }
}
