use super::{Target, Work, document};
use ibis_core::contract::home::{HomeFinding, HomeFindingKind, HomeResult};

impl Work {
    pub(super) fn compare_reply(&self, path: &str, reply: &str) -> Result<HomeResult, String> {
        self.phase("home-checking")?;
        let document = self.standing(path)?;
        let report = crate::reviewer_reply::compare(
            document::absolute(&document.path, self.words)?,
            document::absolute(reply, self.words)?,
            self.words.0,
            &self.cancel,
        )
        .map_err(|error| self.words.error(error))?;
        let file = std::path::Path::new(reply)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let message = format!("{file} · {}", report.summary(self.words.0));
        let findings = report
            .findings
            .into_iter()
            .filter(crate::reviewer_reply::Finding::needs_review)
            .map(|row| HomeFinding {
                kind: HomeFindingKind::Quote,
                text: row.display(self.words.0),
                location: None,
                place: None,
                action: row.replacement.map(|text| {
                    self.action(Target::CopyReply {
                        text,
                        message: self.words.get("reply-copied"),
                    })
                }),
            })
            .collect();
        let mut result = document::report(message, findings, None);
        if let HomeResult::Report { report } = &mut result {
            report
                .actions
                .push(self.action(Target::RevealReply { path: reply.to_owned() }));
        }
        Ok(result)
    }
}
