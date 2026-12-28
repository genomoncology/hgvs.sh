//! A saved file beside the one of `hgvs vcf`, and what stays of notes and files when the viewer ends
//! in a real terminal.

use super::looking_up::rest;
use super::stand_in::{from_case, made, reply, with};
use super::terminal::{drive, is_given_back};
use super::{case, command};
use hgvs_sh::{Client, PedFile, SaveAs, SaveWhat, VcfView, vcf::Roles};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// A folder that goes with the test.
struct Desk(PathBuf);

impl Desk {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("hgvs-notes-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder.canonicalize().unwrap())
    }

    fn names(&self) -> Vec<String> {
        let files = fs::read_dir(&self.0).unwrap();
        let name = |file: std::io::Result<fs::DirEntry>| {
            file.unwrap().file_name().to_string_lossy().into_owned()
        };
        let mut names: Vec<_> = files.map(name).collect();
        names.sort();
        names
    }

    fn put(&self, rows: usize) -> PathBuf {
        let path = self.0.join("few.vcf");
        let row = |at| format!("chr1\t{at}\t.\tG\tA\t50\tPASS\t.\n");
        let head = "##fileformat=VCFv4.2\n##reference=GRCh38\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n";
        fs::write(
            &path,
            head.to_owned() + &(1..=rows).map(row).collect::<String>(),
        )
        .unwrap();
        path
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wish(path: PathBuf, look_up: bool) -> SaveAs {
    SaveAs {
        path,
        what: SaveWhat::Rows,
        with_hidden_notes: true,
        look_up,
        replace: false,
    }
}

fn save(view: &mut VcfView, wish: &SaveAs) {
    view.save_as(wish).unwrap();
    rest(view);
    view.take_saved().expect("it is over").unwrap();
}

/// Every sort of file that `hgvs vcf` writes, with and without a filter, an order and a service.
#[test]
fn a_saved_file_is_the_one_of_hgvs_vcf() {
    let desk = Desk::new("same");
    let check = |name: &str, filter: &str, url: Option<&str>| {
        let file = case(name);
        let ped = file.with_file_name("family.ped");
        let ped = ped.exists().then_some(ped);
        let mut view = VcfView::open(&file).unwrap();
        let read = ped.as_ref().map(|path| PedFile::read(path).unwrap());
        assert!(view.say_who(Roles::default(), read).unwrap());
        rest(&mut view);
        if let Some(url) = url {
            view.look_up(&Client::new(url).unwrap()).unwrap();
            rest(&mut view);
        }
        view.set_filter(filter).unwrap();
        if !filter.is_empty() {
            // Down, and only a table has the order.
            let mut columns = view.columns().iter();
            let position = columns
                .position(|column| column.name == "position")
                .unwrap();
            assert!(view.sort_by(position).unwrap() && view.sort_by(position).unwrap());
        }
        view.look_all_up();
        rest(&mut view);
        for ending in ["vcf", "vcf.gz", "tsv", "xlsx"] {
            let (ours, theirs) = (
                desk.0.join(format!("ours.{ending}")),
                desk.0.join(format!("theirs.{ending}")),
            );
            save(&mut view, &wish(ours.clone(), url.is_some()));
            let mut run = command();
            let format = ending.strip_suffix(".gz").unwrap_or(ending);
            run.arg("vcf").arg(&file).args(["--out-format", format]);
            run.arg("--output").arg(&theirs);
            if !filter.is_empty() {
                // Without a question nobody's values are read.
                ped.iter().for_each(|ped| {
                    run.arg("--ped").arg(ped);
                });
                run.args(["--filter", filter]);
                if !ending.starts_with("vcf") {
                    run.args(["--sort", "chromosome desc, position desc"]);
                }
            }
            match url {
                Some(url) => run.args(["--url", url]),
                None => run.arg("--no-lookup"),
            };
            let out = run.output().unwrap();
            assert!(out.status.success(), "{out:?}");
            assert!(
                fs::read(&ours).unwrap() == fs::read(&theirs).unwrap(),
                "{name} {filter} {ending} {url:?}\n{}\n----\n{}",
                String::from_utf8_lossy(&fs::read(&ours).unwrap()),
                String::from_utf8_lossy(&fs::read(&theirs).unwrap()),
            );
            fs::remove_file(ours).unwrap();
            fs::remove_file(theirs).unwrap();
        }
    };
    for (name, filter) in [
        ("single-sample/variants.vcf", "depth > 20"),
        ("family-boy/variants.vcf", "new_in_child"),
        ("family-boy/variants.vcf", "father.depth > 1 and depth > 1"),
        ("tumor-normal/variants.vcf", "tumor.allele_fraction > 0.1"),
        ("caller-merged.vcf", "position > 0"),
    ] {
        check(name, filter, None);
    }
    let look = |url: &str| {
        for filter in ["", "rare"] {
            check("family-boy/variants.vcf", filter, Some(url));
        }
    };
    let replies = case("family-boy/replies.json");
    let replies = serde_json::from_slice(&fs::read(replies).unwrap()).unwrap();
    with(|_, call| reply(call, from_case(&replies)), look);
    // Nothing else was left there.
    assert!(desk.names().is_empty(), "{:?}", desk.names());
}

/// With notes it is the file that the package writes for the same ones.
#[test]
fn a_saved_file_with_notes_is_the_one_of_the_package() {
    let desk = Desk::new("package");
    let file = case("single-sample/variants.vcf");
    let mut view = VcfView::open(&file).unwrap();
    let mut whole = hgvs_sh::Vcf::open(&file).unwrap();
    rest(&mut view);
    for (at, text) in [(0, "first; =2"), (3, "ü\nand more")] {
        let row = view.rows(at, 1).remove(0);
        view.set_note(row.row, &row.alt, text).unwrap();
        whole.set_note(row.row, &row.alt, text).unwrap();
    }
    for ending in ["vcf", "tsv"] {
        let (ours, theirs) = (
            desk.0.join(format!("ours.{ending}")),
            desk.0.join(format!("theirs.{ending}")),
        );
        save(&mut view, &wish(ours.clone(), false));
        whole.save(&theirs).unwrap();
        assert_eq!(
            fs::read_to_string(ours).unwrap(),
            fs::read_to_string(theirs).unwrap()
        );
    }
}

fn view(path: &Path, steps: Value) -> Value {
    let binary = command().get_program().to_string_lossy().into_owned();
    drive(json!({"cmd":[binary, "view", path], "steps":steps}))
}

/// Ctrl+C asks. Somebody who ends it from outside can't be asked, so the notes stand in the terminal.
#[test]
fn an_end_from_outside_still_shows_the_notes() {
    let desk = Desk::new("ends");
    let path = desk.put(3);
    let write = [
        json!({"wait":"3 variants"}),
        json!({"send":"n"}),
        json!({"wait":"Note on"}),
        json!({"send":"for later\r"}),
        json!({"wait":"1 unsaved"}),
    ];
    let steps = |last: &[Value]| Value::from([&write[..], last].concat());
    let asked = steps(&[
        json!({"send":"\u{3}"}),
        json!({"wait":"1 note isn’t saved"}),
        json!({"send":"x"}),
    ]);
    let end = view(&path, asked);
    assert_eq!((&end["code"], &end["same"]), (&json!(130), &json!(true)));
    assert!(!end["said"].as_str().unwrap().contains("weren’t saved"));
    let end = view(&path, steps(&[json!({"signal":"SIGTERM"})]));
    let said = end["said"].as_str().unwrap();
    assert_eq!((&end["code"], &end["same"]), (&json!(143), &json!(true)));
    let (screen, after) = said.rsplit_once("These notes weren’t saved:").unwrap();
    assert!(is_given_back(screen), "{said}");
    assert!(after.contains("chr1:1 G>A: for later"), "{after:?}");
    assert_eq!(desk.names(), ["few.vcf"]);
    // So does what somebody was still writing, beside the note as it was.
    let writes = [
        json!({"send":"n, or never"}),
        json!({"wait":", or never"}),
        json!({"signal":"SIGTERM"}),
    ];
    let end = view(&path, steps(&writes));
    let said = end["said"].as_str().unwrap();
    let (_, after) = said.rsplit_once("These notes weren’t saved:").unwrap();
    assert!(after.contains("chr1:1 G>A: for later\r\n"), "{after:?}");
    let draft = "chr1:1 G>A: for later, or never (was still being written)";
    assert!(after.contains(draft), "{after:?}");
}

/// A terminal marks a pasted text, and then its letters are no keys.
#[test]
fn a_paste_in_a_real_terminal_presses_no_key() {
    let desk = Desk::new("paste");
    let path = desk.put(3);
    let end = view(
        &path,
        json!([
            {"wait":"3 variants"}, {"send":"\u{1b}[200~q\rq\u{1b}[201~"}, {"send":"n"}, {"wait":"Note on"},
            {"send":"\u{1b}[200~one\rtwo\u{1b}[201~"}, {"wait":"one↵two"}, {"send":"\u{1b}"},
            {"quiet":1}, {"send":"q"}
        ]),
    );
    assert_eq!((&end["code"], &end["same"]), (&json!(0), &json!(true)));
}

/// Nobody presses a key while the disk and the service work, and the screen goes on all the same.
#[test]
fn a_save_and_a_look_up_end_on_the_screen_without_a_key() {
    let desk = Desk::new("ends-alone");
    // Of a small file the disk is the last to be done, mostly after the last drawing.
    for rows in [5; 10].into_iter().chain([100_000]) {
        let path = desk.put(rows);
        let end = view(
            &path,
            json!([
                {"wait":"variants"}, {"send":"s"}, {"wait":"nothing that is looked up"},
                {"send":"\r"}, {"wait":"Saved few-copy"}, {"send":"q"}
            ]),
        );
        assert_eq!(end["code"], 0, "{end}");
    }

    let path = desk.put(5);
    let binary = command().get_program().to_string_lossy().into_owned();
    let answer = |_, call: &hgvs_loopback::Call| {
        if call.path == "/annotate" {
            std::thread::park_timeout(std::time::Duration::from_secs(3));
        }
        reply(call, made)
    };
    let look = |url: &str| {
        let end = drive(
            json!({"cmd":[binary, "view", "--lookup", "--url", url, path], "steps":[
                {"wait":"5 variants"}, {"send":"s"}, {"wait":"First 5 variants to look up"},
                {"wait":"All of it is looked up."}, {"send":"q"}
            ]}),
        );
        assert_eq!(end["code"], 0, "{end}");
    };
    with(answer, look);
}

/// The disk is full, as far as a program can tell: no file may grow further. The notes stay, and
/// nothing is left of the file.
#[test]
fn a_full_disk_keeps_the_notes() {
    let desk = Desk::new("full");
    let path = desk.put(50_000);
    let binary = command().get_program().to_string_lossy().into_owned();
    let shell = "trap '' XFSZ; ulimit -f 100; exec \"$0\" view \"$1\"";
    let end = drive(
        json!({"cmd":["/bin/sh", "-c", shell, binary, path], "steps":[
            {"wait":"50,000 variants"}, {"send":"n"}, {"wait":"Note on"}, {"send":"mine\r"},
            {"wait":"1 unsaved"}, {"send":"s"}, {"wait":"nothing that is looked up"}, {"send":"\r"},
            {"wait":"isn’t saved"}, {"send":"\u{1b}"}, {"wait":"1 unsaved note"},
            {"send":"q"}, {"wait":"Stay here"}, {"send":"x"}
        ]}),
    );
    assert_eq!(end["code"], 0, "{end}");
    assert_eq!(desk.names(), ["few.vcf"]);
}

/// The terminal goes while a large file is saved. Nothing is left of it.
#[test]
fn a_closed_terminal_leaves_no_half_file() {
    let desk = Desk::new("closed");
    let path = desk.put(400_000);
    for last in [json!({"hang_up":2}), json!({"signal":"SIGTERM"})] {
        let end = view(
            &path,
            json!([
                {"wait":"400,000 variants"}, {"send":"s"}, {"wait":"nothing that is looked up"}, {"send":"\r"},
                {"wait":"variants written"}, last.clone()
            ]),
        );
        assert_ne!(end["code"], 0, "{end}");
        assert_eq!(desk.names(), ["few.vcf"], "{last}");
    }
}
