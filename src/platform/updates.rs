//! Looking for a newer version when the reader asks, on the web and in the
//! Android app. The page brings the function used here: `web/index.html` in a
//! browser, `bridge.js` in the app. Computers have `crate::update`.

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Answer {
    Newest,
    /// The app offers it below the page; a browser loads the page again.
    Newer { version: String },
    /// It is being downloaded already.
    Busy,
    Unreached,
}

#[cfg(target_family = "wasm")]
pub fn can_check() -> bool {
    super::reminders::host("vesperCheckUpdate").is_some()
}

#[cfg(target_family = "wasm")]
pub async fn check() -> Answer {
    let answer = super::reminders::ask("vesperCheckUpdate", true.into()).await;
    answer.and_then(|a| serde_json::from_slice(&a).ok()).unwrap_or(Answer::Unreached)
}

#[cfg(test)]
mod tests {
    use super::Answer;

    #[test]
    fn answers_of_the_page_are_understood() {
        let read = |json| serde_json::from_str::<Answer>(json).unwrap();
        assert_eq!(read(r#"{"state":"newest"}"#), Answer::Newest);
        assert_eq!(read(r#"{"state":"newer","version":"1.2.3"}"#), Answer::Newer { version: "1.2.3".into() });
        assert_eq!(read(r#"{"state":"busy"}"#), Answer::Busy);
        assert_eq!(read(r#"{"state":"unreached"}"#), Answer::Unreached);
    }
}
