//! The flow matrix: what a researcher does with the picker over several
//! summons (first run, switching apps and formats, changing or editing the
//! library, Zotero starting, quitting or sharing, typing fast, Escape, page
//! shorthand, several references, undo, an engine restart, a large library),
//! driven through the real private engine a shell starts (`ibis
//! __picker_stdio`) in a private home. Each cell records what the person sees:
//! the rows, the notice and the delivered text.
//!
//! The table goes to `target/matrix/flows.md`; see `matrix/mod.rs`. Zotero
//! cells serve an invented library on Zotero's own port, so they run only
//! where nothing else holds it. Every record is invented.
#![cfg(test)]

use crate::matrix;
use crate::zotero_port;

use ibis_engine::protocol::{read_response_frame, write_frame};
use ibis_engine::test_support::TestHome;
use matrix::zotero::{Zotero, zotero_item};
use matrix::{Known, Matrix, Outcome};
use serde_json::{Value, json};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::time::{Duration, Instant};

const IBIS: &str = env!("CARGO_BIN_EXE_ibis");
// The private engine names apps as its own platform does.
#[cfg(not(windows))]
const VS_CODE: &str = "com.microsoft.VSCode";
#[cfg(not(windows))]
const WORD: &str = "com.microsoft.Word";
#[cfg(not(windows))]
const CHROME: &str = "com.google.Chrome";
#[cfg(not(windows))]
const OBSIDIAN: &str = "md.obsidian";
#[cfg(windows)]
const VS_CODE: &str = "Code.exe";
#[cfg(windows)]
const WORD: &str = "WINWORD.EXE";
#[cfg(windows)]
const CHROME: &str = "chrome.exe";
#[cfg(windows)]
const OBSIDIAN: &str = "Obsidian.exe";

/// Failures reported elsewhere: (setup, case, report).
const KNOWN: &[Known] = &[];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// A shell's private engine, on its standard streams.
struct Picker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next: u64,
}

impl Picker {
    fn start(home: &TestHome) -> Self {
        let mut child = home
            .command(IBIS)
            .arg("__picker_stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            next: 1,
        }
    }

    /// One request and the engine's whole reply.
    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        write_frame(
            &mut self.input,
            &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
        )
        .unwrap();
        read_response_frame(&mut self.output).unwrap().unwrap()
    }

    fn choose(&mut self, file: &Path) -> Value {
        self.call("settings/change", json!({"operation":"choose-file","file":file}))
    }

    fn open(&mut self, app: &str, site: Option<&str>, resume: bool) -> Value {
        self.call(
            "picker/open",
            json!({"app":app,"site":site,"language":"en-US","resume":resume}),
        )
    }

    fn act(&mut self, intent: Value) -> Value {
        self.call("picker/act", intent)
    }

    fn typed(&mut self, query: &str) -> Value {
        self.act(json!({"intent":"type","query":query}))
    }

    /// Return on a reply's preview, copying; a granted delivery is acknowledged.
    fn deliver(&mut self, reply: &Value) -> Value {
        let preview = &state(reply)["screen"]["preview"];
        let delivered = self.call(
            "picker/deliver",
            json!({"ticket":preview["ticket"],"content_hash":preview["content_hash"],"intent":{"action":"copy"},
                "delivery":"0123456789abcdef0123456789abcdef"}),
        );
        if delivered["result"].is_object() {
            write_frame(&mut self.input, &json!(true)).unwrap();
        }
        delivered
    }

    /// The engine ends abruptly, as when the computer sleeps through a crash.
    fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Picker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The picker state in a reply to `picker/open` or `picker/act`.
fn state(reply: &Value) -> &Value {
    let result = &reply["result"];
    if result["state"].is_object() {
        &result["state"]
    } else {
        result
    }
}

/// What the person sees, in one line.
fn seen(reply: &Value) -> String {
    if let Some(error) = reply.get("error") {
        return format!("refused: {}", error["data"]["code"].as_str().unwrap_or("?"));
    }
    if let Some(text) = reply["result"]["text"].as_str() {
        return format!("delivered: {text}");
    }
    let state = state(reply);
    let mut parts = Vec::new();
    let rows: Vec<String> = state["screen"]["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|section| section["rows"].as_array().cloned().unwrap_or_default())
        .take(3)
        .map(|row| {
            format!(
                "{} {}",
                row["citation_key"].as_str().unwrap_or("·"),
                row["title"].as_str().unwrap_or("(no title)")
            )
        })
        .collect();
    if !rows.is_empty() {
        parts.push(format!("rows: {}", rows.join(" / ")));
    }
    let empty = &state["screen"]["empty"];
    if let Some(title) = empty["title"].as_str() {
        parts.push(format!("screen: {title} — {}", empty["detail"].as_str().unwrap_or("")));
    }
    for (label, value) in [
        ("reads as", &state["reads_as"]),
        ("notice", &state["screen"]["notice"]["text"]),
        ("preview", &state["screen"]["preview"]["text"]),
        ("format", &state["screen"]["format_context"]),
    ] {
        if let Some(text) = value.as_str() {
            parts.push(format!("{label}: {text}"));
        }
    }
    for status in state["status"].as_array().into_iter().flatten() {
        parts.push(format!("status: {}", status["text"].as_str().unwrap_or("")));
    }
    // What people read, without the isolate marks around names.
    ibis_engine::catalogue::unmarked(&parts.join("; "))
}

fn preview(reply: &Value) -> &str {
    state(reply)["screen"]["preview"]["text"].as_str().unwrap_or_default()
}

fn expect(reply: &Value, wanted: &str, describe: &str) -> Result<(), String> {
    if seen(reply).contains(wanted) {
        Ok(())
    } else {
        Err(format!("expected {describe}: `{wanted}`"))
    }
}

/// A private home with the invented BibTeX library chosen.
fn with_library() -> (TestHome, PathBuf, Picker) {
    let home = TestHome::new().unwrap();
    let library = home.path().join("refs.bib");
    std::fs::copy(fixture("matrix/bibtex.bib"), &library).unwrap();
    let mut picker = Picker::start(&home);
    assert!(picker.choose(&library)["result"].is_object());
    (home, library, picker)
}

fn first_run(matrix: &mut Matrix) {
    let setup = "first run, nothing chosen";
    let home = TestHome::new().unwrap();
    let mut picker = Picker::start(&home);
    let opened = picker.open(VS_CODE, None, false);
    matrix.check(
        setup,
        "picker",
        "open",
        &seen(&opened),
        expect(
            &opened,
            "No library chosen — Choose Zotero or a library file.",
            "a choose-library screen",
        ),
    );
    let typed = picker.typed("lantern");
    matrix.check(
        setup,
        "picker",
        "type before choosing",
        &seen(&typed),
        expect(&typed, "No library chosen", "the same screen"),
    );
    let missing = picker.choose(&home.path().join("missing.bib"));
    matrix.check(
        setup,
        "settings",
        "choose a file that is not there",
        &missing.to_string(),
        if missing.get("error").is_some() {
            Ok(())
        } else {
            Err("expected a refusal".into())
        },
    );
}

fn switching_apps(matrix: &mut Matrix) {
    let setup = "switching apps between summons";
    let (_home, _library, mut picker) = with_library();
    for (app, site, remember, wanted) in [
        (VS_CODE, None, Some("apa"), "(Vale & Øster, 2024)"),
        (WORD, None, None, "(Vale & Øster, 2024)"),
        (CHROME, Some("overleaf.com"), None, "\\autocite{vale2024}"),
        (CHROME, Some("typst.app"), None, "@vale2024"),
        (OBSIDIAN, None, None, "[@vale2024]"),
        (VS_CODE, None, None, "(Vale & Øster, 2024)"),
    ] {
        let opened = picker.open(app, site, false);
        let mut reply = picker.typed("vale");
        if let Some(format) = remember {
            reply = picker.call(
                "picker/change-format",
                json!({"action":"remember","expected":state(&reply)["format_scope"],"format":format}),
            );
        }
        let shown = seen(&reply);
        let delivered = picker.deliver(&reply);
        let case = format!(
            "{}{}",
            site.unwrap_or(app),
            if remember.is_some() { ", remember APA" } else { "" }
        );
        matrix.check(
            setup,
            "picker",
            &case,
            &format!("{} → {}", seen(&opened), seen(&delivered)),
            expect(&delivered, wanted, "the delivered text"),
        );
        if shown.contains(&format!("Suggested for {app}")) || shown.contains(&format!("Remembered for {app}")) {
            matrix.confusing("the format line names the app by its bundle ID unless the shell sends its name");
        }
    }
}

fn formats(matrix: &mut Matrix) {
    let setup = "format per app, per citation, Forget";
    let (_home, _library, mut picker) = with_library();
    picker.open(VS_CODE, None, false);
    let reply = picker.typed("vale");
    let remembered = picker.call(
        "picker/change-format",
        json!({"action":"remember","expected":state(&reply)["format_scope"],"format":"apa"}),
    );
    matrix.check(
        setup,
        "picker",
        "remember APA for VS Code",
        &seen(&remembered),
        expect(&remembered, "Remembered for", "the remembered line"),
    );
    let once = picker.act(json!({"intent":"use-format","id":"chicago-author-date"}));
    matrix.check(
        setup,
        "picker",
        "Chicago for this citation only",
        &seen(&once),
        expect(&once, "applies to this paste only", "a one-time format"),
    );
    let forgot = picker.call(
        "picker/change-format",
        json!({"action":"forget","expected":state(&once)["format_scope"]}),
    );
    matrix.check(
        setup,
        "picker",
        "Forget",
        &seen(&forgot),
        expect(&forgot, "[@vale2024]", "the suggestion again"),
    );
    picker.open(VS_CODE, None, false);
    let reopened = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "next summon after Forget",
        &seen(&reopened),
        expect(&reopened, "preview: [@vale2024]", "the suggestion"),
    );
    matrix.push(
        setup,
        "picker",
        "a format per document",
        "",
        Outcome::Missing("the picker knows the app and site, not the document; projects reach only the command line"),
    );
}

fn changing_libraries(matrix: &mut Matrix) {
    let setup = "changing the library";
    let (home, library, mut picker) = with_library();
    picker.open(VS_CODE, None, false);
    picker.typed("vale");
    let other = home.path().join("other.bib");
    std::fs::write(
        &other,
        "@book{oro2015,title={A Book of Bridges},author={Oro, Teo},year={2015}}\n",
    )
    .unwrap();
    picker.choose(&other);
    let same = picker.typed("oro");
    matrix.check(
        setup,
        "picker",
        "choose another file while open, same summon",
        &seen(&same),
        if seen(&same).contains("oro2015") || seen(&same).contains("Nothing in refs matches") {
            Ok(())
        } else {
            Err("expected either library's answer".into())
        },
    );
    if seen(&same).contains("Nothing in refs matches") {
        matrix.confusing("the open picker still searches the old library, and says \"Nothing in refs matches\"");
    }
    picker.open(VS_CODE, None, false);
    let next = picker.typed("oro");
    matrix.check(
        setup,
        "picker",
        "next summon",
        &seen(&next),
        expect(&next, "oro2015 A Book of Bridges", "the new library"),
    );
    matrix.push(
        setup,
        "picker",
        "add a second library",
        "",
        Outcome::Missing("the picker reads one library; choosing a file replaces Zotero or the last file"),
    );

    picker.choose(&library);
    picker.open(VS_CODE, None, false);
    picker.typed("vale");
    let text = std::fs::read_to_string(&library).unwrap();
    std::fs::write(
        &library,
        text.replace("Lanterns at the Edge of Maps", "Lanterns Beyond the Edge"),
    )
    .unwrap();
    let started = Instant::now();
    let mut reply = picker.open(VS_CODE, None, false);
    let first = seen(&picker.typed("vale"));
    while started.elapsed() < Duration::from_secs(10) && !seen(&reply).contains("Beyond") {
        std::thread::sleep(Duration::from_millis(100));
        picker.open(VS_CODE, None, false);
        reply = picker.typed("vale");
    }
    matrix.check(
        setup,
        "picker",
        ".bib edited between summons",
        &seen(&reply),
        expect(&reply, "Lanterns Beyond the Edge", "the edited title"),
    );
    if first.contains("Edge of Maps") {
        matrix.confusing(&format!(
            "a summon right after saving still shows the old title for about {} ms",
            started.elapsed().as_millis() / 100 * 100
        ));
    }
    std::fs::write(&library, "@book{vale2024,title={Broken").unwrap();
    std::thread::sleep(Duration::from_secs(2));
    picker.open(VS_CODE, None, false);
    let broken = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "the file saved half-written",
        &seen(&broken),
        expect(&broken, "status: 1 entry to check", "a status line"),
    );
    std::fs::remove_file(&library).unwrap();
    std::thread::sleep(Duration::from_secs(2));
    picker.open(VS_CODE, None, false);
    let gone = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "the file deleted",
        &seen(&gone),
        expect(&gone, "moved or was deleted", "a notice"),
    );
    if !seen(&gone).contains("not there") && !seen(&gone).contains("moved") && !seen(&gone).contains("missing") {
        matrix.confusing("the notice does not say the file is gone, only that it could not be refreshed");
    }

    let home = TestHome::new().unwrap();
    let empty = home.path().join("empty.bib");
    std::fs::write(&empty, "").unwrap();
    let mut picker = Picker::start(&home);
    picker.choose(&empty);
    picker.open(VS_CODE, None, false);
    let typed = picker.typed("vale");
    matrix.check(
        "an empty .bib",
        "picker",
        "type",
        &seen(&typed),
        expect(&typed, "Nothing in empty matches", "no matches"),
    );
    matrix.confusing("an empty library looks the same as a search with no match");
}

fn typing(matrix: &mut Matrix) {
    let setup = "typing";
    let (_home, _library, mut picker) = with_library();
    let settings = picker.call(
        "settings/change",
        json!({"operation":"set","key":"small_surprises","value":false}),
    );
    assert_eq!(settings["result"]["preferences"]["small_surprises"], false);
    picker.open(VS_CODE, None, false);
    let early = picker.typed("m");
    let late = picker.typed("muller");
    let delivered = picker.deliver(&early);
    matrix.check(
        setup,
        "picker",
        "Return on an older reply showing the same citation",
        &seen(&delivered),
        expect(&delivered, "delivered: [@muller2019]", "the citation shown"),
    );
    let newer = picker.typed("vale");
    let refused = picker.deliver(&late);
    matrix.check(
        setup,
        "picker",
        "Return on an older reply after the citation changed",
        &format!("{} → {}", seen(&newer), seen(&refused)),
        expect(&refused, "refused: cancelled", "nothing delivered"),
    );
    for (query, wanted) in [
        ("vale 12", "reads as: Page 12; preview: [@vale2024, p. 12]"),
        (
            "see vale 12",
            "reads as: Page 12 · “see” before; preview: [see @vale2024, p. 12]",
        ),
        ("vale, ch. 3", "reads as: Chapter 3; preview: [@vale2024, chap. 3]"),
        ("vale p. 12-14", "preview: [@vale2024, pp. 12-14]"),
    ] {
        let reply = picker.typed(query);
        matrix.check(
            "page shorthand",
            "picker",
            query,
            &seen(&reply),
            expect(&reply, wanted, "the page"),
        );
    }
    let setup = "several references";
    for (case, query, wanted) in [
        ("two by name with ;", "vale; kim", "[@vale2024; @kim2018]"),
        (
            "keys with commas",
            "vale2024, muller2019, kim2018",
            "[@vale2024; @muller2019; @kim2018]",
        ),
        (
            "three keys separated by spaces",
            "vale2024 muller2019 kim2018",
            "[@vale2024; @muller2019; @kim2018]",
        ),
    ] {
        let reply = picker.typed(query);
        matrix.check(
            setup,
            "picker",
            case,
            &seen(&reply),
            expect(&reply, wanted, "every reference"),
        );
    }
    picker.act(json!({"intent":"clear-search"}));
    picker.typed("vale 12");
    picker.act(json!({"intent":"add"}));
    picker.typed("kim");
    let both = picker.act(json!({"intent":"add"}));
    matrix.check(
        setup,
        "picker",
        "add, add",
        &seen(&both),
        expect(&both, "[@vale2024, p. 12; @kim2018]", "both"),
    );
    let undone = picker.act(json!({"intent":"undo"}));
    matrix.check(
        setup,
        "picker",
        "undo",
        &seen(&undone),
        expect(&undone, "preview: [@vale2024, p. 12]", "the first again"),
    );
    let again = picker.act(json!({"intent":"undo"}));
    matrix.check(
        setup,
        "picker",
        "undo twice",
        &seen(&again),
        expect(&again, "preview: [@vale2024, p. 12]", "no change"),
    );
    matrix.confusing("undo goes back one step only");

    let setup = "Escape and summon again";
    picker.typed("muller");
    let cleared = picker.act(json!({"intent":"clear-search"}));
    matrix.check(
        setup,
        "picker",
        "Escape with text clears the field",
        &seen(&cleared),
        if state(&cleared)["query"] == "" && preview(&cleared) == "[@vale2024, p. 12]" {
            Ok(())
        } else {
            Err("expected the field empty and the citation kept".into())
        },
    );
    picker.act(json!({"intent":"dismiss"}));
    let resumed = picker.open(VS_CODE, None, false);
    matrix.check(
        setup,
        "picker",
        "Escape again, then the shortcut",
        &seen(&resumed),
        expect(&resumed, "preview: [@vale2024, p. 12]", "the citation resumed"),
    );
    picker.act(json!({"intent":"dismiss"}));
    let elsewhere = picker.open(WORD, None, false);
    matrix.check(
        setup,
        "picker",
        "the shortcut in another app",
        &seen(&elsewhere),
        expect(
            &elsewhere,
            "preview: (Vale & Øster, 2024, p. 12)",
            "the draft in Word's format",
        ),
    );
    let over = picker.act(json!({"intent":"start-over"}));
    matrix.check(
        setup,
        "picker",
        "Start Over",
        &seen(&over),
        if state(&over)["citation"].as_array().is_some_and(Vec::is_empty) {
            Ok(())
        } else {
            Err("expected an empty citation".into())
        },
    );
}

fn restart(matrix: &mut Matrix) {
    let setup = "engine restart mid-citation";
    let (home, _library, mut picker) = with_library();
    picker.open(VS_CODE, None, false);
    picker.typed("vale");
    picker.act(json!({"intent":"add"}));
    picker.kill();
    let mut picker = Picker::start(&home);
    let recovered = picker.open(VS_CODE, None, true);
    matrix.check(
        setup,
        "picker",
        "the shell reconnects and resumes",
        &seen(&recovered),
        expect(&recovered, "preview: [@vale2024]", "the citation"),
    );
    picker.act(json!({"intent":"dismiss"}));
    drop(picker);
    let mut picker = Picker::start(&home);
    let summoned = picker.open(VS_CODE, None, false);
    matrix.check(
        setup,
        "picker",
        "after a restart, a plain summon",
        &seen(&summoned),
        expect(
            &summoned,
            "screen: Search by anything in your library.",
            "an empty draft",
        ),
    );
}

fn large_library(matrix: &mut Matrix) {
    let setup = "a large library";
    let count: usize = std::env::var("IBIS_MATRIX_LARGE")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(10_000);
    let home = TestHome::new().unwrap();
    let library = home.path().join("large.bib");
    let mut text = String::new();
    for n in 0..count {
        text.push_str(&format!(
            "@article{{inv{n},author={{Author{n}, Ada and Second, Bo}},title={{Invented study number {n} of tides}},journal={{Journal of Invented Studies}},year={{{}}}}}\n",
            1950 + n % 75
        ));
    }
    text.push_str("@book{needle2026,author={Vale, Ada},title={A Needle in the Invented Stack},year={2026}}\n");
    std::fs::write(&library, text).unwrap();
    let mut picker = Picker::start(&home);
    let started = Instant::now();
    picker.choose(&library);
    let opened = picker.open(VS_CODE, None, false);
    let open_ms = started.elapsed().as_millis();
    let started = Instant::now();
    let found = picker.typed("needle");
    let type_ms = started.elapsed().as_millis();
    let started = Instant::now();
    let broad = picker.typed("invented");
    let broad_ms = started.elapsed().as_millis();
    matrix.check(
        setup,
        "picker",
        &format!("{count} references: choose and open, then type"),
        &format!(
            "{} ; open {open_ms} ms, a rare word {type_ms} ms, a word in every title {broad_ms} ms",
            seen(&found)
        ),
        if seen(&found).contains("needle2026") && opened["result"].is_object() && broad["result"].is_object() {
            Ok(())
        } else {
            Err("expected the needle".into())
        },
    );
}

fn zotero(matrix: &mut Matrix) {
    let setup = "Zotero";
    let items = || vec![zotero_item("VALEK234", "vale2024", "Lanterns at the Edge of Maps")];
    let Some(server) = Zotero::start_on(23119, items(), None) else {
        matrix.push(
            setup,
            "picker",
            "every Zotero flow",
            "",
            Outcome::Unsupported("not run: something on this computer holds Zotero's port"),
        );
        return;
    };
    let home = TestHome::new().unwrap();
    let mut picker = Picker::start(&home);
    let chosen = picker.call("settings/change", json!({"operation":"choose-zotero"}));
    matrix.check(
        setup,
        "settings",
        "choose Zotero while it runs",
        "",
        if chosen["result"].is_object() {
            Ok(())
        } else {
            Err(chosen.to_string())
        },
    );
    picker.open(VS_CODE, None, false);
    let open = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "cite from Zotero",
        &seen(&open),
        expect(&open, "preview: [@vale2024]", "the Zotero item"),
    );
    let mut odd = server.unexpected.lock().unwrap().clone();
    drop(server);
    let not_run = |matrix: &mut Matrix| {
        matrix.push(
            setup,
            "picker",
            "the rest",
            "",
            Outcome::Unsupported("not run: something took Zotero's port"),
        );
    };
    // Held closed at once, so no real Zotero can answer in its place.
    let Some(closed_port) = zotero_port::hold_closed() else {
        return not_run(matrix);
    };
    picker.open(VS_CODE, None, false);
    let quit = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "Zotero quit between summons",
        &seen(&quit),
        expect(&quit, "preview: [@vale2024]", "the last read kept"),
    );
    if !seen(&quit).contains("notice") && !seen(&quit).contains("status") {
        matrix.confusing("nothing says Zotero has quit and these are the last references read");
    }
    let delivered = picker.deliver(&quit);
    matrix.check(
        setup,
        "picker",
        "Return after Zotero quit",
        &seen(&delivered),
        expect(&delivered, "delivered: [@vale2024]", "the citation"),
    );
    drop(picker);
    let mut picker = Picker::start(&home);
    picker.open(VS_CODE, None, false);
    let closed = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "Zotero closed when the engine starts",
        &seen(&closed),
        // macOS says no library is found; Windows that a closed Zotero's
        // library cannot be read.
        if ["No Zotero library was found", "cannot be read while it is closed"]
            .iter()
            .any(|said| seen(&closed).contains(said))
        {
            Ok(())
        } else {
            Err("expected the picker to say Zotero is closed".into())
        },
    );
    drop(closed_port);
    let Some(server) = Zotero::start_on(23119, items(), None) else {
        return not_run(matrix);
    };
    picker.open(VS_CODE, None, false);
    let started = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "Zotero started between summons",
        &seen(&started),
        expect(&started, "preview: [@vale2024]", "the Zotero item"),
    );
    server.sharing_off.store(true, std::sync::atomic::Ordering::Relaxed);
    drop(picker);
    let mut picker = Picker::start(&home);
    picker.open(VS_CODE, None, false);
    let off = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "sharing turned off",
        &seen(&off),
        if seen(&off).contains("Allow other applications") || seen(&off).contains("shar") {
            Ok(())
        } else {
            Err("expected how to turn sharing on".into())
        },
    );
    server.sharing_off.store(false, std::sync::atomic::Ordering::Relaxed);
    picker.open(VS_CODE, None, false);
    let on = picker.typed("vale");
    matrix.check(
        setup,
        "picker",
        "sharing turned on mid-session, next summon",
        &seen(&on),
        expect(&on, "preview: [@vale2024]", "the Zotero item"),
    );
    odd.extend(server.unexpected.lock().unwrap().iter().cloned());
    let odd = odd.join("; ");
    matrix.check(
        setup,
        "fake Zotero",
        "only Zotero's own requests",
        &odd,
        if odd.is_empty() {
            Ok(())
        } else {
            Err("unexpected requests".into())
        },
    );
}

#[test]
fn flow_matrix() {
    let mut matrix = Matrix::default();
    if cfg!(target_os = "linux") {
        matrix.push(
            "every flow",
            "picker",
            "Linux",
            "",
            Outcome::Missing("Ibis knows no Linux app yet, so the picker cannot tell VS Code from Word"),
        );
        return matrix.finish("flows", &[]);
    }
    first_run(&mut matrix);
    switching_apps(&mut matrix);
    formats(&mut matrix);
    changing_libraries(&mut matrix);
    typing(&mut matrix);
    restart(&mut matrix);
    large_library(&mut matrix);
    zotero(&mut matrix);
    matrix.finish("flows", KNOWN);
}
