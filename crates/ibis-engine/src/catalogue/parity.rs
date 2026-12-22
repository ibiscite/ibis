//! A translation follows English message for message (decision 0080).
//!
//! A translation may lack a message, which English then says. What it has
//! must fit English: the same ids, variables, references and attributes, no
//! `.cli` or `.agent` (English's alone), and every plural form its language
//! needs.
use fluent_syntax::ast::{CallArguments, Entry, Expression, InlineExpression, Pattern, PatternElement, VariantKey};
use fluent_syntax::parser;
use intl_pluralrules::{PluralCategory, PluralRuleType, PluralRules};
use std::collections::{BTreeMap, BTreeSet};

/// CLDR's plural category names, as Fluent variant keys spell them.
const CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// Each language’s name in that language,
/// which Settings shows in every language, so a reader finds their own.
pub const OWN_NAME: &str = "language-name-";

/// Attributes only English carries: what to do at a terminal or as an agent.
pub(crate) const ENGLISH_ONLY: [&str; 4] = ["cli", "agent", "cli-form", "cli-options"];

#[derive(Default)]
struct Facts {
    attributes: BTreeSet<String>,
    variables: BTreeSet<String>,
    /// Variables a select expression reads.
    selectors: BTreeSet<String>,
    /// Variables a select expression keys by a number (`[0]`).
    numbered: BTreeSet<String>,
    references: BTreeSet<String>,
    /// Each plural selector's variable and the category keys it lists.
    plurals: Vec<(String, BTreeSet<String>)>,
    /// The variables outside the attributes only English has.
    shared: BTreeSet<String>,
    own_name: Option<String>,
    /// A tool that could not write a letter left a question mark for it.
    damaged: bool,
}

fn inline(expression: &InlineExpression<&str>, facts: &mut Facts) {
    match expression {
        InlineExpression::VariableReference { id } => {
            facts.variables.insert(id.name.to_owned());
        }
        InlineExpression::MessageReference { id, .. } => {
            facts.references.insert(id.name.to_owned());
        }
        InlineExpression::TermReference { id, arguments, .. } => {
            facts.references.insert(format!("-{}", id.name));
            if let Some(arguments) = arguments {
                call(arguments, facts);
            }
        }
        InlineExpression::FunctionReference { arguments, .. } => call(arguments, facts),
        InlineExpression::Placeable { expression } => placeable(expression, facts),
        InlineExpression::StringLiteral { .. } | InlineExpression::NumberLiteral { .. } => {}
    }
}

fn call(arguments: &CallArguments<&str>, facts: &mut Facts) {
    for argument in &arguments.positional {
        inline(argument, facts);
    }
    for argument in &arguments.named {
        inline(&argument.value, facts);
    }
}

/// The variable a selector reads, through `NUMBER($count)` too.
fn selected(selector: &InlineExpression<&str>) -> Option<String> {
    match selector {
        InlineExpression::VariableReference { id } => Some(id.name.to_owned()),
        InlineExpression::FunctionReference { arguments, .. } => arguments.positional.first().and_then(selected),
        _ => None,
    }
}

fn placeable(expression: &Expression<&str>, facts: &mut Facts) {
    match expression {
        Expression::Inline(expression) => inline(expression, facts),
        Expression::Select { selector, variants } => {
            inline(selector, facts);
            if let Some(variable) = selected(selector) {
                if variants
                    .iter()
                    .any(|variant| matches!(variant.key, VariantKey::NumberLiteral { .. }))
                {
                    facts.numbered.insert(variable.clone());
                }
                facts.selectors.insert(variable);
            }
            let keys: BTreeSet<String> = variants
                .iter()
                .filter_map(|variant| match &variant.key {
                    VariantKey::Identifier { name } => Some((*name).to_owned()),
                    VariantKey::NumberLiteral { .. } => None,
                })
                .collect();
            if let Some(variable) = selected(selector)
                && keys
                    .iter()
                    .any(|key| CATEGORIES.contains(&key.as_str()) && key != "other")
            {
                facts.plurals.push((variable, keys));
            }
            for variant in variants {
                pattern(&variant.value, facts);
            }
        }
    }
}

fn pattern(pattern: &Pattern<&str>, facts: &mut Facts) {
    for element in &pattern.elements {
        match element {
            PatternElement::Placeable { expression } => placeable(expression, facts),
            PatternElement::TextElement { value } => {
                facts.damaged |= value.contains("??")
                    || value
                        .split('?')
                        .skip(1)
                        .any(|rest| rest.starts_with(char::is_alphabetic));
            }
        }
    }
}

/// Each message's and term's facts, by id (`-name` for a term).
fn entries(source: &str) -> Result<BTreeMap<String, Facts>, String> {
    let resource = parser::parse(source).map_err(|(_, errors)| {
        errors
            .first()
            .map(|error| format!("does not parse: {error:?}"))
            .unwrap_or_default()
    })?;
    let mut all = BTreeMap::new();
    for entry in &resource.body {
        let (id, value, attributes) = match entry {
            Entry::Message(message) => (message.id.name.to_owned(), message.value.as_ref(), &message.attributes),
            Entry::Term(term) => (format!("-{}", term.id.name), Some(&term.value), &term.attributes),
            _ => continue,
        };
        let mut facts = Facts::default();
        if let Some(value) = value {
            pattern(value, &mut facts);
            if id.starts_with(OWN_NAME)
                && let [PatternElement::TextElement { value }] = value.elements.as_slice()
            {
                facts.own_name = Some((*value).to_owned());
            }
        }
        // A translation leaves out `.cli` and the like, and their variables.
        let (english_only, shared): (Vec<_>, Vec<_>) = attributes
            .iter()
            .partition(|attribute| ENGLISH_ONLY.contains(&attribute.id.name));
        for attribute in shared {
            facts.attributes.insert(attribute.id.name.to_owned());
            pattern(&attribute.value, &mut facts);
        }
        facts.shared = facts.variables.clone();
        for attribute in english_only {
            facts.attributes.insert(attribute.id.name.to_owned());
            pattern(&attribute.value, &mut facts);
        }
        all.insert(id, facts);
    }
    Ok(all)
}

/// The variables each message selects on, in its value or any attribute, by
/// id. A shell table cannot pick a form, so it never binds one of these.
pub fn selectors(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    each(source, |facts| facts.selectors)
}

/// The variables each message selects on with a number as a key (`[0]`), by id.
pub fn numbered(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    each(source, |facts| facts.numbered)
}

/// Each message's variables, in its value or any attribute, by id.
pub fn variables(source: &str) -> BTreeMap<String, BTreeSet<String>> {
    each(source, |facts| facts.variables)
}

fn each(source: &str, fact: impl Fn(Facts) -> BTreeSet<String>) -> BTreeMap<String, BTreeSet<String>> {
    entries(source)
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, _)| !id.starts_with('-'))
        .map(|(id, facts)| (id, fact(facts)))
        .collect()
}

/// The plural categories whole numbers take in this language.
pub fn categories(tag: &str) -> BTreeSet<&'static str> {
    samples(tag)
        .into_keys()
        // Fractions take `other` where whole numbers never do (Russian).
        .chain(["other"])
        .collect()
}

/// The first two whole numbers up to 1000 that take each plural category in
/// this language, or one where a category has only one (English `one`).
pub fn samples(tag: &str) -> BTreeMap<&'static str, Vec<u32>> {
    // CLDR keeps rules by language, and a few by region (`pt-PT`).
    let Some(rules) = [tag, tag.split('-').next().unwrap_or(tag)]
        .into_iter()
        .filter_map(|tag| tag.parse::<unic_langid::LanguageIdentifier>().ok())
        .find_map(|language| PluralRules::create(language, PluralRuleType::CARDINAL).ok())
    else {
        return BTreeMap::from([("other", vec![0, 2])]);
    };
    let mut samples: BTreeMap<&'static str, Vec<u32>> = BTreeMap::new();
    for number in 0..=1000_u32 {
        let Ok(category) = rules.select(number) else {
            continue;
        };
        let numbers = samples
            .entry(match category {
                PluralCategory::ZERO => "zero",
                PluralCategory::ONE => "one",
                PluralCategory::TWO => "two",
                PluralCategory::FEW => "few",
                PluralCategory::MANY => "many",
                PluralCategory::OTHER => "other",
            })
            .or_default();
        if numbers.len() < 2 {
            numbers.push(number);
        }
    }
    samples
}

/// What in `translation`, a catalogue for `tag`, does not fit `english`.
pub fn problems(english: &str, translation: &str, tag: &str) -> Vec<String> {
    let english = match entries(english) {
        Ok(english) => english,
        Err(error) => return vec![format!("English {error}")],
    };
    let translation = match entries(translation) {
        Ok(translation) => translation,
        Err(error) => return vec![format!("{tag} {error}")],
    };
    let needed = categories(tag);
    let mut found = Vec::new();
    for (id, facts) in &translation {
        let Some(source) = english.get(id) else {
            found.push(format!("{id}: English has no such message"));
            continue;
        };
        if id.starts_with(OWN_NAME) && (facts.own_name.is_none() || facts.own_name != source.own_name) {
            found.push(format!("{id}: a language keeps its own name in every language"));
            continue;
        }
        if facts.damaged && !source.damaged {
            found.push(format!("{id}: question marks stand where letters were lost"));
        }
        for attribute in &facts.attributes {
            if ENGLISH_ONLY.contains(&attribute.as_str()) {
                found.push(format!("{id}: .{attribute} is English's alone"));
            } else if !source.attributes.contains(attribute) {
                found.push(format!("{id}: English has no .{attribute}"));
            }
        }
        for attribute in &source.attributes {
            if !ENGLISH_ONLY.contains(&attribute.as_str()) && !facts.attributes.contains(attribute) {
                found.push(format!("{id}: .{attribute} is missing"));
            }
        }
        for variable in facts.variables.difference(&source.variables) {
            found.push(format!("{id}: English has no ${variable}"));
        }
        // A dropped name or title loses what the sentence is about, and a
        // phrase or summary macOS keys by its variables no longer matches.
        for variable in source.shared.difference(&facts.variables) {
            found.push(format!("{id}: ${variable} is missing"));
        }
        for reference in &facts.references {
            if !english.contains_key(reference) {
                found.push(format!("{id}: refers to {reference}, which English lacks"));
            } else if !translation.contains_key(reference) {
                // A message falls back whole, so what it refers to must be
                // in its own language too.
                found.push(format!("{id}: refers to {reference}, which {tag} lacks"));
            }
        }
        for (variable, keys) in &facts.plurals {
            let missing: Vec<_> = needed.iter().filter(|category| !keys.contains(**category)).collect();
            if !missing.is_empty() {
                found.push(format!("{id}: ${variable} lacks the {tag} plural forms {missing:?}"));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "\
-brand = Ibis
kept = { $count ->
    [one] Kept one PDF.
   *[other] Kept { $count } PDFs.
}
open = Open { -brand }
    .app = Choose a library.
    .cli = See: ibis --help { $topic }
quit = Quit { $name }
language-name-fr = Français
";

    #[test]
    fn a_fitting_translation_passes_and_may_leave_messages_to_english() {
        let arabic = "\
kept = { $count ->
    [zero] لم يُحفظ أي ملف.
    [one] حُفظ ملف واحد.
    [two] حُفظ ملفان.
    [few] حُفظت { $count } ملفات.
    [many] حُفظ { $count } ملفًا.
   *[other] حُفظ { $count } ملف.
}
";
        assert_eq!(problems(ENGLISH, arabic, "ar"), Vec::<String>::new());
        assert_eq!(
            problems(
                ENGLISH,
                "-brand = Ibis\nopen = Abrir { -brand }\n    .app = Elija una biblioteca.\n",
                "es"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn misfits_are_named() {
        let german = "\
kept = { $count ->
   *[other] { $total } PDFs behalten.
}
open = Öffnen { -name }
    .cli = Siehe: ibis --help
extra = Nicht in Englisch
quit = Beenden
language-name-fr = Französisch
";
        assert_eq!(
            problems(ENGLISH, german, "de"),
            [
                "extra: English has no such message",
                "kept: English has no $total",
                "language-name-fr: a language keeps its own name in every language",
                "open: .cli is English's alone",
                "open: .app is missing",
                "open: refers to -name, which English lacks",
                "quit: $name is missing",
            ]
        );
        let russian = "kept = { $count ->\n    [one] Один.\n   *[other] { $count }.\n}\nopen = Открыть { -brand }\n    .app = Выберите библиотеку.\n";
        assert_eq!(
            problems(ENGLISH, russian, "ru"),
            [
                r#"kept: $count lacks the ru plural forms ["few", "many"]"#,
                "open: refers to -brand, which ru lacks",
            ]
        );
    }

    #[test]
    fn lost_letters_are_named_and_questions_are_not() {
        let check = |text: &str| problems("ask = Allow?\n", &format!("ask = {text}\n"), "ja").len();
        assert_eq!(check("許可しますか? はい"), 0);
        assert_eq!(check("??"), 1);
        assert_eq!(check("A?adir"), 1);
    }

    #[test]
    fn languages_have_their_cldr_categories() {
        assert_eq!(
            categories("ar"),
            BTreeSet::from(["zero", "one", "two", "few", "many", "other"])
        );
        assert_eq!(categories("ja"), BTreeSet::from(["other"]));
        assert_eq!(categories("en-US"), BTreeSet::from(["one", "other"]));
        assert_eq!(categories("ru"), BTreeSet::from(["one", "few", "many", "other"]));
    }
}
