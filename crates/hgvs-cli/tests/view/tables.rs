//! A table in a real terminal: from its name to the file of `hgvs table`, and what stays of a
//! correction if somebody ends the viewer from outside.

use super::super::check_table::recorded;
use super::command;
use super::terminal::{drive, is_given_back};
use hgvs_loopback::serve;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

const PEOPLE: &str = "Patient\tGene\tTranscript\tcDNA\tProtein\nP1\tKRAS\tNM_004985.5\tc.34G>A\tp.(Gly12Ser)\nP2\tKRAS\t\tc.34T>A\t\n";

/// Drive the viewer over a table, and say how it ended, with the folder that it was in. The terminal
/// gets only what changes, so a step waits for one word where nothing stood before.
fn view(name: &str, url: &str, steps: Value) -> (Value, PathBuf) {
    let folder = std::env::temp_dir().join(format!("hgvs-tables-{name}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let folder = folder.canonicalize().unwrap();
    let path = folder.join("people.tsv");
    fs::write(&path, PEOPLE).unwrap();
    let binary = command().get_program().to_string_lossy().into_owned();
    let cmd = json!([binary, "view", path, "--url", url]);
    (drive(json!({"cmd":cmd, "steps":steps})), folder)
}

#[test]
fn a_table_is_looked_up_and_saved_as_the_command_does() {
    let look = |url: &str| {
        let (end, folder) = view(
            "saves",
            url,
            json!([
                {"wait":"look 2 variants up"}, {"send":"\r"}, {"wait":"people.tsv"}, {"send":"y"},
                {"wait":"All"}, {"send":"s"}, {"wait":"Save"}, {"send":"\r"},
                {"wait":"people-checked.tsv"}, {"wait":"rows."}, {"send":"q"}
            ]),
        );
        assert_eq!((&end["code"], &end["same"]), (&json!(0), &json!(true)));
        let theirs = folder.join("theirs.tsv");
        let mut run = command();
        run.arg("table").arg(folder.join("people.tsv"));
        run.arg("-o").arg(&theirs).args(["--url", url]);
        assert!(run.output().unwrap().status.success());
        let ours = fs::read_to_string(folder.join("people-checked.tsv")).unwrap();
        assert_eq!(ours, fs::read_to_string(theirs).unwrap());
        fs::remove_dir_all(folder).unwrap();
        Ok(())
    };
    serve(recorded, look).unwrap();
}

#[test]
fn an_end_from_outside_still_shows_the_corrections() {
    let look = |url: &str| {
        let (end, folder) = view(
            "ends",
            url,
            json!([
                {"wait":"look 2 variants up"}, {"send":"\r"}, {"wait":"people.tsv"}, {"send":"y"},
                {"wait":"All"}, {"send":"\r\rn"}, {"wait":"should"},
                {"send":"\u{1b}[H\u{1b}[3~\u{1b}[3~\u{1b}[3~\u{1b}[3~\u{1b}[3~\u{1b}[3~\u{1b}[3~c.35G>A p.Gly12Asp\r"},
                {"wait":"Corrected"}, {"signal":"SIGTERM"}
            ]),
        );
        let said = end["said"].as_str().unwrap();
        assert_eq!((&end["code"], &end["same"]), (&json!(143), &json!(true)));
        let (screen, after) = said
            .rsplit_once("These corrections weren’t saved:")
            .unwrap();
        assert!(is_given_back(screen), "{said}");
        assert!(after.contains("Row 3: c.35G>A p.Gly12Asp"), "{after:?}");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
        Ok(())
    };
    serve(recorded, look).unwrap();
}
