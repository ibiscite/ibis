//! Whether two descriptions name the same paper. Printing a paper twice is a
//! small nuisance and printing the wrong one is not, so doubt means two.

use crate::contract::Csl;
use serde_json::Value;

/// What a record says of its paper, in words that can be compared.
#[derive(Debug, Clone, Default)]
pub struct Description {
    doi: Option<String>,
    title: Vec<String>,
    author: Option<Vec<String>>,
    year: Option<String>,
    edition: Option<String>,
    volume: Option<String>,
    issue: Option<String>,
}

impl Description {
    pub fn of(csl: &Csl) -> Self {
        let text = |field| {
            let text = match csl.get(field)? {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => return None,
            };
            Some(words(&text).join(" ")).filter(|text| !text.is_empty())
        };
        Self {
            doi: crate::identifier::csl_doi(csl).map(|doi| doi.to_lowercase()),
            title: csl.get("title").and_then(Value::as_str).map(words).unwrap_or_default(),
            author: csl
                .get("author")
                .or_else(|| csl.get("editor"))
                .and_then(|names| names.get(0))
                .and_then(|name| name.get("family").or_else(|| name.get("literal")))
                .and_then(Value::as_str)
                .map(words),
            year: csl.get("issued").and_then(year),
            edition: text("edition").map(|edition| {
                // 2, 2nd and 2nd ed. are one edition.
                let number: String = edition.chars().take_while(char::is_ascii_digit).collect();
                if number.is_empty() { edition } else { number }
            }),
            volume: text("volume"),
            issue: text("issue"),
        }
    }

    /// The title's words, by which descriptions worth comparing are found.
    pub fn title(&self) -> &[String] {
        &self.title
    }

    pub fn year(&self) -> Option<&str> {
        self.year.as_deref()
    }

    /// Whether something said by both makes them different papers. What only
    /// one of them says does not, nor does a subtitle only one of them has.
    pub fn contradicts(&self, other: &Self) -> bool {
        fn differ<T: PartialEq>(one: Option<&T>, other: Option<&T>) -> bool {
            one.zip(other).is_some_and(|(one, other)| one != other)
        }
        differ(self.doi.as_ref(), other.doi.as_ref())
            || differ(self.author.as_ref(), other.author.as_ref())
            || differ(self.year.as_ref(), other.year.as_ref())
            || differ(self.edition.as_ref(), other.edition.as_ref())
            || differ(self.volume.as_ref(), other.volume.as_ref())
            || differ(self.issue.as_ref(), other.issue.as_ref())
            || !self.title.starts_with(&other.title) && !other.title.starts_with(&self.title)
    }

    /// Whether they are sure to be one paper: one DOI under one title, in one
    /// year and edition, and nothing against it.
    pub fn same(&self, other: &Self) -> bool {
        self.doi.is_some()
            && self.doi == other.doi
            && !self.title.is_empty()
            && self.title == other.title
            && self.year == other.year
            && self.edition == other.edition
            && !self.contradicts(other)
    }
}

/// The words of a text without markup, case, accents or punctuation.
pub fn words(text: &str) -> Vec<String> {
    crate::search::normalize(&crate::model::strip_markup(text))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The year of a CSL date, also of one kept as its source wrote it.
pub fn year(date: &Value) -> Option<String> {
    let part = date.pointer("/date-parts/0/0");
    part.and_then(|year| {
        year.as_i64()
            .map(|year| year.to_string())
            .or_else(|| year.as_str().map(str::to_owned))
    })
    .or_else(|| {
        let text = date.get("literal").or_else(|| date.get("raw"))?.as_str()?;
        crate::citable::literal_year(text).map(|(year, _)| year.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn description(change: Value) -> Description {
        let mut csl = json!({
            "type": "article-journal", "title": "Signals from <i>invented</i> shores", "DOI": "10.5555/Shores",
            "author": [{"family": "Møller", "given": "M."}], "issued": {"date-parts": [[2024]]}, "volume": "3"
        });
        for (field, value) in change.as_object().unwrap() {
            if value.is_null() {
                csl.as_object_mut().unwrap().remove(field);
            } else {
                csl[field] = value.clone();
            }
        }
        Description::of(&csl.as_object().unwrap().clone().into())
    }

    /// Each pair with whether it is sure to be one paper, and whether it
    /// cannot be. Neither means that nobody can tell.
    #[test]
    fn pairs_have_one_answer_in_both_directions() {
        let paper = json!({});
        for (one, other, same, apart) in [
            (&paper, json!({}), true, false),
            (
                &paper,
                json!({"DOI": "https://doi.org/10.5555/shores", "title": "Signals from Invented Shores."}),
                true,
                false,
            ),
            (
                &paper,
                json!({"author": [{"family": "Moller"}], "issued": {"date-parts": [["2024", 5]]}}),
                true,
                false,
            ),
            (&paper, json!({"volume": null, "abstract": "Exported"}), true, false),
            (
                &paper,
                json!({"title": "Signals from invented shores: a review"}),
                false,
                false,
            ),
            (&paper, json!({"DOI": null}), false, false),
            (&paper, json!({"issued": null}), false, false),
            (&paper, json!({"edition": "2"}), false, false),
            (&paper, json!({"issued": {"date-parts": [[2012]]}}), false, true),
            (&paper, json!({"DOI": "10.5555/preprint"}), false, true),
            (&paper, json!({"title": "Rivers release carbon"}), false, true),
            (&paper, json!({"author": [{"family": "Reed"}]}), false, true),
            (&paper, json!({"volume": 4}), false, true),
            (&json!({"edition": "2nd ed."}), json!({"edition": 2}), true, false),
            (&json!({"edition": "1"}), json!({"edition": "2"}), false, true),
            (&json!({"title": null}), json!({"title": null}), false, false),
        ] {
            let (left, right) = (description(one.clone()), description(other.clone()));
            for (left, right) in [(&left, &right), (&right, &left)] {
                assert_eq!(
                    (left.same(right), left.contradicts(right)),
                    (same, apart),
                    "{one} {other}"
                );
            }
        }
    }
}
