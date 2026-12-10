use std::process::Command;

fn invoke(args: &[&str]) -> std::process::Output {
    let directory = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_svm-replay"))
        .current_dir(directory.path())
        .args(args)
        .env_remove("API_ALCHEMY")
        .output()
        .unwrap()
}

fn text(args: &[&str]) -> String {
    let output = invoke(args);
    assert!(output.status.success(), "{args:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn version_aliases_print_the_same_version() {
    let expected = concat!("svm-replay ", env!("CARGO_PKG_VERSION"), "\n");
    for arg in ["--version", "-V", "-v", "-version", "--v", "--V", "version"] {
        let output = invoke(&[arg]);
        assert_eq!(output.status.code(), Some(0), "{arg}");
        assert_eq!(output.stdout, expected.as_bytes(), "{arg}");
        assert!(output.stderr.is_empty(), "{arg}");
    }
}

#[test]
fn version_aliases_do_not_enable_other_spellings_or_swallow_arguments() {
    for args in [
        ["-verbose"].as_slice(),
        &["version", "extra"],
        &["--", "-v"],
    ] {
        assert_eq!(invoke(args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn version_is_discoverable_in_help_and_completions() {
    let help = text(&["--help"]);
    let version = text(&["version", "--help"]);
    assert!(version.contains("Print the installed version"));
    let flags = ["-v", "-V", "--version", "-version", "--v", "--V"];
    for form in flags {
        assert!(help.contains(form), "help lacks {form}");
    }
    for shell in ["bash", "elvish", "fish", "powershell", "zsh"] {
        let completion = text(&["completions", shell]);
        for form in flags {
            let found = if shell == "fish" {
                match form {
                    "-v" => completion.contains(" -s v "),
                    "-V" => completion.contains(" -s V "),
                    "--v" => completion.contains(" -l v "),
                    "--V" => completion.contains(" -l V "),
                    "--version" => completion.contains(" -l version "),
                    "-version" => completion.contains(" -o version "),
                    _ => unreachable!(),
                }
            } else {
                completion.match_indices(form).any(|(i, _)| {
                    (i == 0 || completion.as_bytes()[i - 1] != b'-')
                        && !completion
                            .as_bytes()
                            .get(i + form.len())
                            .is_some_and(u8::is_ascii_alphanumeric)
                })
            };
            assert!(found, "{shell} completion lacks {form}");
        }
    }
}
