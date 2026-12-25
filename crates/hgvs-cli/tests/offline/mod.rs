//! Run the installed executable with settings that would prevent a lookup.
use super::command;
use hgvs_loopback::scripted;
use std::{
    io,
    process::{Output, Stdio},
};

fn offline(args: &[&str]) -> io::Result<Output> {
    let (out, calls) = scripted(&[], |url| {
        command()
            .env("HGVS_URL", url)
            .env("HGVS_API_KEY", "offline-sentinel")
            .env("HGVS_TIMEOUT_MS", "bad")
            .env("HGVS_CONFIG", "missing-sentinel")
            .args(args)
            .output()
    })?;
    assert!(calls.is_empty(), "unexpected request for {args:?}");
    for stream in [&out.stdout, &out.stderr] {
        assert!(
            !String::from_utf8_lossy(stream).contains("sentinel"),
            "settings leaked for {args:?}"
        );
    }
    Ok(out)
}

#[test]
fn help_and_version_ignore_invalid_settings() -> io::Result<()> {
    for args in [&["-h"][..], &["--help"], &["--url", "invalid", "--help"]] {
        let out = offline(args)?;
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "failed {args:?}"
        );
        let help = String::from_utf8_lossy(&out.stdout);
        assert!(help.ends_with('\n'), "missing final newline");
        for word in [
            "Usage: hgvs",
            "completions",
            "man",
            "HGVS_URL",
            "anonymous",
            "docs/commands.md",
        ] {
            assert!(help.contains(word), "missing {word} for {args:?}");
        }
    }
    for args in [
        &["help", "annotate"][..],
        &["annotate", "--help"],
        &["--config", "missing", "annotate", "test", "-h"],
    ] {
        let out = offline(args)?;
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "failed {args:?}"
        );
        let help = String::from_utf8_lossy(&out.stdout);
        for word in [
            "Usage: hgvs annotate",
            "--fields",
            "--transcripts",
            "chr7|140753336|A|T",
            "13961",
        ] {
            assert!(help.contains(word), "missing {word} for {args:?}");
        }
    }
    for flag in ["-V", "--version"] {
        let out = offline(&[flag])?;
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "failed {flag}"
        );
        assert_eq!(
            out.stdout,
            concat!("hgvs ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
        );
    }
    Ok(())
}

#[test]
fn manual_and_four_shells_use_the_installed_grammar() -> io::Result<()> {
    for (args, marker) in [
        (&["man"][..], ".TH"),
        (&["completions", "bash"], "complete -"),
        (&["completions", "zsh"], "#compdef hgvs"),
        (&["completions", "fish"], "complete -c hgvs"),
        (&["completions", "powershell"], "Register-ArgumentCompleter"),
    ] {
        let out = offline(args)?;
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "failed {args:?}"
        );
        let script = String::from_utf8_lossy(&out.stdout);
        assert!(script.ends_with('\n'), "missing newline for {args:?}");
        for word in [marker, "hgvs", "annotate", "transcripts", "completions"] {
            assert!(script.contains(word), "missing {word} for {args:?}");
        }
        if let ["completions", shell] = args {
            let field = if *shell == "fish" {
                "-l fields"
            } else {
                "--fields"
            };
            assert!(script.contains(field), "missing {field} for {args:?}");
        }
    }
    Ok(())
}

#[test]
fn usage_and_key_errors_precede_network() -> io::Result<()> {
    let out = offline(&["annotte"])?;
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty(), "usage on stdout");
    let suggestion = String::from_utf8_lossy(&out.stderr);
    assert!(
        suggestion.contains("a similar subcommand exists: 'annotate'")
            && suggestion.contains("--help")
            && !suggestion.contains("transcripts"),
        "unexpected correction {suggestion}"
    );
    for args in [
        &["completions", "elvish"][..],
        &["completions", "unsupported-shell"],
        &["annotte"],
    ] {
        let out = offline(&[&["--json"], args].concat())?;
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty(), "usage on stdout");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&out.stderr)?["error"]["code"],
            "usage"
        );
    }
    assert_eq!(offline(&["info"])?.status.code(), Some(5));
    Ok(())
}

#[test]
fn closing_a_pipe_during_generation_is_quiet() -> io::Result<()> {
    let mut child = command()
        .args(["completions", "bash"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    drop(child.stdout.take());
    let out = child.wait_with_output()?;
    assert!(
        out.status.success() && out.stderr.is_empty(),
        "broken pipe produced a diagnostic"
    );
    Ok(())
}

#[test]
fn man_renders_subcommands_and_refuses_unknown_pages() -> io::Result<()> {
    let help = String::from_utf8_lossy(&offline(&["--help"])?.stdout).into_owned();
    let subs: Vec<String> = help
        .split_once("\nCommands:\n")
        .unwrap()
        .1
        .lines()
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| *n != "help")
        .map(str::to_owned)
        .collect();
    assert!(subs.len() >= 15, "too few subcommands: {subs:?}");

    let mut pages: Vec<(Vec<&str>, Vec<&str>)> = subs
        .iter()
        .map(|s| (vec!["man", s.as_str()], vec![s.as_str()]))
        .collect();
    pages.extend([
        (vec!["man", "parse"], vec!["--fail-on-item-error"]),
        (vec!["man", "annotate"], vec!["--transcripts"]),
        (vec!["man", "shell"], vec!["--save-history"]),
        (vec!["man", "table"], vec!["--header-row"]),
        (vec!["man", "vcf"], vec!["--filter"]),
        (vec!["man", "config"], vec!["show", "path", "init"]),
        (vec!["man", "config", "show"], vec!["show", "--batch-size"]),
        (vec!["man", "config", "path"], vec!["path", "--config"]),
        (vec!["man", "config", "init"], vec!["init", "--config"]),
    ]);
    for (args, expected) in pages {
        let out = offline(&args)?;
        assert!(
            out.status.success() && out.stderr.is_empty(),
            "failed {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let page = String::from_utf8_lossy(&out.stdout).replace("\\-", "-");
        let name = *args.last().unwrap();
        let th = page
            .lines()
            .find(|l| l.starts_with(".TH "))
            .unwrap_or_else(|| panic!("missing .TH in {args:?}"));
        assert!(
            th.to_ascii_lowercase().contains(name),
            ".TH header {th:?} must name {name:?} for {args:?}"
        );
        assert!(page.ends_with('\n'));
        for needle in expected {
            assert!(page.contains(needle), "missing {needle:?} in {args:?}");
        }
    }

    for (args, needle) in [
        (&["man", "nonexistent"][..], "Available subcommands:"),
        (&["man", "help"], "Available subcommands:"),
        (&["man", "parse", "extra"], "'parse' has no subcommands"),
    ] {
        let out = offline(args)?;
        assert_eq!(out.status.code(), Some(2), "expected exit 2 for {args:?}");
        assert!(out.stdout.is_empty(), "usage leaked to stdout for {args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(needle), "missing {needle:?} in {err:?}");
    }

    for flag in ["--json", "--tsv"] {
        let out = offline(&[flag, "man", "nonexistent"])?;
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        let err: serde_json::Value = serde_json::from_slice(&out.stderr)?;
        assert_eq!(err["error"]["code"], "usage");
    }
    Ok(())
}
