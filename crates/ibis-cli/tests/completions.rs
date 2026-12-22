//! Each shell completes from the generated script alone. The `ibis` it finds on
//! PATH is a stand-in that records being run, which completion must never do.
#![cfg(all(test, unix))]

use ibis_engine::test_support::TestHome;
use std::{os::unix::fs::PermissionsExt, path::Path};

/// A line up to the cursor, one candidate it must offer and one it must not.
const CASES: [(&str, &str, &str); 9] = [
    ("ibis co", "completions", "cite"),
    ("ibis __", "", "__picker_daemon"),
    ("ibis cite --format ", "pandoc", "refs.bib"),
    ("ibis cite --format=pan", "pandoc", "refs.bib"),
    ("ibis --file ref", "refs.bib", "cite"),
    ("ibis --file two", "two words", "cite"),
    ("ibis --file search ci", "cite", "refs.bib"),
    ("ibis help ci", "cite", "refs.bib"),
    ("ibis agents ", "setup", "refs.bib"),
];

const BASH: &str = r#"source "$SCRIPT"
while IFS= read -r line; do
  read -ra COMP_WORDS <<<"$line"
  [[ "$line" == *' ' ]] && COMP_WORDS+=('')
  COMP_CWORD=$((${#COMP_WORDS[@]} - 1)); _ibis
  (IFS='|'; echo "${COMPREPLY[*]}")
done"#;

const FISH: &str = r#"source $SCRIPT
while read -l line
  complete -C "$line" | string replace -r '\t.*' '' | string join '|'; or echo
end"#;

// Zsh completes only inside its line editor, so a widget runs in a pseudoterminal.
const ZSH: &str = r#"zmodload zsh/zpty
answer() { local n=0; while [[ ! -s done ]] && ((n++ < 200)); do sleep 0.05; zpty -r -t z x; done; rm -f done }
zpty -b z zsh -i; answer
while IFS= read -r line; do
  print -rn -- "$line" > line; zpty -n -w z $'\C-X'; answer
  print -r -- "${(j:|:)${(f)"$(<found)"}}"
done"#;
const ZSHRC: &str = r#"PS1=; root=$PWD; cd work; autoload -Uz compinit; compinit -u -D; source $SCRIPT
compadd() { local -a hits; builtin compadd -A hits "$@"; print -rl -- $hits >> $root/found; builtin compadd "$@" }
probe() { : > $root/found; BUFFER=$(<$root/line); CURSOR=$#BUFFER; zle complete-word; BUFFER=; print x > $root/done }
zle -N probe; bindkey '^X' probe; print x > $root/done"#;

fn completes(shell: &str, driver: &str) {
    let home = TestHome::new().unwrap();
    let root = home.path();
    if !home
        .command(shell)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success())
    {
        eprintln!("{shell} not found; its completions are skipped");
        return;
    }
    let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
    std::fs::create_dir_all(root.join("work/two words")).unwrap();
    std::fs::create_dir(root.join("bin")).unwrap();
    write("work/refs.bib", "");
    write(
        "bin/ibis",
        &format!("#!/bin/sh\n: > '{}'\n", root.join("called").display()),
    );
    std::fs::set_permissions(root.join("bin/ibis"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let script = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["completions", shell])
        .output()
        .unwrap();
    assert!(script.status.success());
    std::fs::write(root.join("script"), script.stdout).unwrap();
    write(".zshrc", ZSHRC);
    write("driver", driver);
    let lines: String = CASES.iter().map(|(line, ..)| format!("{line}\n")).collect();
    write("lines", &lines);

    let path = format!("{}:{}", root.join("bin").display(), std::env::var("PATH").unwrap());
    let folder = if shell == "zsh" {
        root.to_owned()
    } else {
        root.join("work")
    };
    let out = home
        .command(shell)
        .arg(root.join("driver"))
        .current_dir(folder)
        .env("PATH", path)
        .env("ZDOTDIR", root)
        .env("SCRIPT", root.join("script"))
        .stdin(std::fs::File::open(root.join("lines")).unwrap())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).replace('\\', "");
    let answers: Vec<&str> = text.lines().collect();
    assert_eq!(
        answers.len(),
        CASES.len(),
        "{shell}: {text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for ((line, offered, withheld), answer) in CASES.iter().zip(answers) {
        let offers = |word: &str| answer.split('|').any(|hit| hit.trim_end_matches('/').ends_with(word));
        assert!(offers(offered), "{shell} [{line}] lacks {offered}: {answer}");
        assert!(!offers(withheld), "{shell} [{line}] offers {withheld}: {answer}");
    }
    assert!(!Path::exists(&root.join("called")), "{shell} ran ibis to complete");
}

#[test]
fn bash_completes_from_the_script_alone() {
    completes("bash", BASH);
}

#[test]
fn zsh_completes_from_the_script_alone() {
    completes("zsh", ZSH);
}

#[test]
fn fish_completes_from_the_script_alone() {
    completes("fish", FISH);
}
