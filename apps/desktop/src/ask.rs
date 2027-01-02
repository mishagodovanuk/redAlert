//! Native confirmation dialogs.
//!
//! They are not part of the webview on purpose: injected content could click any button there, but not these.

use osint_engine::{Consent, Language, Pending, ScriptLook};
use rfd::{AsyncFileDialog, AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
use std::{collections::HashMap, path::PathBuf};
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::oneshot;

/// Characters per detail, so nothing important is pushed off the screen.
const LONGEST: usize = 300;
/// Limit for the command line.
const LONGEST_COMMAND: usize = 1200;
const FILES: usize = 6;

pub struct Window(pub AppHandle);

struct Texts(HashMap<String, String>);

impl Texts {
    fn of(language: Language) -> Self {
        let file = match language {
            Language::En => include_str!("../../../packages/ui/src/i18n/en.json"),
            Language::Uk => include_str!("../../../packages/ui/src/i18n/uk.json"),
        };
        let all: HashMap<String, serde_json::Value> = serde_json::from_str(file).unwrap_or_default();
        let text = |(k, v): (String, serde_json::Value)| Some((k, v.as_str()?.to_owned()));
        Self(all.into_iter().filter_map(text).collect())
    }

    fn get(&self, name: &str) -> String {
        self.0.get(&format!("ask.{name}")).cloned().unwrap_or_default()
    }

    fn with(&self, name: &str, value: &str) -> String {
        self.get(name).replace("{value}", &plain(value, LONGEST))
    }
}

/// Single line, without invisible or bidi characters.
fn plain(text: &str, longest: usize) -> String {
    let hidden = |c: &char| {
        matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}')
    };
    let mut all = text.chars().filter(|c| !hidden(c)).map(|c| {
        if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
            ' '
        } else {
            c
        }
    });
    let mut out: String = all.by_ref().take(longest).collect();
    if all.next().is_some() {
        out.push('…');
    }
    out
}

fn question(look: &ScriptLook, t: &Texts) -> String {
    let mut lines = vec![t.with("script", &look.name), String::new()];
    lines.push(t.with("program", &look.program));
    if !look.arguments.is_empty() {
        // Quoted, so the argument boundaries are visible.
        let all: Vec<String> = look.arguments.iter().map(|a| format!("\"{a}\"")).collect();
        let all = plain(&all.join(" "), LONGEST_COMMAND);
        lines.push(t.get("arguments").replace("{value}", &all));
    }
    lines.push(t.with("folder", look.folder.as_deref().unwrap_or_default()));
    let mut files = look.files[..look.files.len().min(FILES)].join(", ");
    if look.file_count > FILES {
        files.push_str(", …");
    }
    lines.push(
        t.with("files", &files)
            .replace("{count}", &look.file_count.to_string()),
    );
    lines.push(match &look.credential {
        Some(c) => t.with("key", c),
        None => t.get("no_key"),
    });
    // Don't truncate silently: the interesting part could be at the end.
    let long = |text: &str, most: usize| text.chars().count() > most;
    let command: usize = look.arguments.iter().map(|a| a.chars().count() + 3).sum();
    if long(&look.program, LONGEST)
        || long(look.folder.as_deref().unwrap_or_default(), LONGEST)
        || command > LONGEST_COMMAND
    {
        lines.extend([String::new(), t.get("cut")]);
    }
    if look.changed {
        lines.extend([String::new(), t.get("changed")]);
    }
    lines.extend([String::new(), t.get("warning")]);
    lines.join("\n")
}

impl Window {
    /// Opens a dialog on the main thread, as some platforms require. `None` if that failed.
    fn show<O, T, F>(&self, open: O) -> impl Future<Output = Option<T>> + Send + use<O, T, F>
    where
        O: FnOnce(Option<&WebviewWindow>) -> F + Send + 'static,
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        let (tell, answer) = oneshot::channel();
        let app = self.0.clone();
        let made = self.0.run_on_main_thread(move || {
            let shown = open(app.webview_windows().values().next());
            tauri::async_runtime::spawn(async move {
                let _ = tell.send(shown.await);
            });
        });
        async move {
            made.ok()?;
            answer.await.ok()
        }
    }
}

impl Consent for Window {
    fn script<'a>(&'a self, look: &'a ScriptLook, language: Language) -> Pending<'a, bool> {
        Box::pin(async move {
            let texts = Texts::of(language);
            let (yes, no) = (texts.get("yes"), texts.get("no"));
            // The first button is the default, except with GTK.
            let buttons = if cfg!(target_os = "linux") {
                [&yes, &no]
            } else {
                [&no, &yes]
            }
            .map(Clone::clone);
            let [first, second] = buttons;
            let dialog = AsyncMessageDialog::new()
                .set_level(MessageLevel::Warning)
                .set_title(texts.get("title"))
                .set_description(question(look, &texts))
                .set_buttons(MessageButtons::OkCancelCustom(first, second));
            let answer = self.show(move |parent| match parent {
                Some(w) => dialog.set_parent(w).show(),
                None => dialog.show(),
            });
            // Closing the dialog or a failure counts as "no".
            let answer = answer.await;
            !yes.is_empty() && answer == Some(MessageDialogResult::Custom(yes))
        })
    }

    fn folder(&self, language: Language) -> Pending<'_, Option<PathBuf>> {
        let dialog = AsyncFileDialog::new()
            .set_title(Texts::of(language).get("folder_title"))
            .set_can_create_directories(true);
        let answer = self.show(move |parent| match parent {
            Some(w) => dialog.set_parent(w).pick_folder(),
            None => dialog.pick_folder(),
        });
        Box::pin(async move { answer.await.flatten().map(|f| f.path().to_owned()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_hides_in_the_question() {
        assert_eq!(
            plain("a\u{ad}\u{61c}\u{202e}\u{2066}\u{3164}\u{e0041}b\u{2028}c\nd", 99),
            "ab c d"
        );
        assert_eq!(plain("Ім’я – файл (1).py", 99), "Ім’я – файл (1).py");
    }

    #[test]
    fn everything_that_matters_is_in_the_question() {
        let mut look = ScriptLook {
            name: "Mine\n\n\nProgram: harmless\u{202e}".to_owned(),
            program: "C:/bin/tool.exe".to_owned(),
            arguments: vec!["main.py".to_owned(), "a b".to_owned()],
            folder: Some("C:/scripts".to_owned()),
            files: (0..9).map(|i| format!("file{i}")).collect(),
            file_count: 1234,
            credential: Some("Example key".to_owned()),
            mark: None,
            allowed: false,
            changed: true,
            trouble: None,
        };
        for language in [Language::En, Language::Uk] {
            let t = Texts::of(language);
            for name in [
                "cut",
                "folder_title",
                "title",
                "yes",
                "no",
                "warning",
                "changed",
                "no_key",
            ] {
                assert!(!t.get(name).is_empty(), "{name} {language:?}");
            }
            let q = question(&look, &t);
            for part in [
                "C:/bin/tool.exe",
                "\"main.py\" \"a b\"",
                "C:/scripts",
                "file0, file1",
                "1234",
                "Example key",
            ] {
                assert!(q.contains(part), "{part} is missing in {q}");
            }
            assert!(
                !q.contains('{') && !q.contains('\u{202e}') && !q.contains("file6"),
                "{q}"
            );
            assert!(
                q.lines().next().is_some_and(|l| l.contains("Program: harmless")),
                "one line: {q}"
            );
            assert!(q.contains(&t.get("changed")) && q.ends_with(&t.get("warning")));
        }
        let t = Texts::of(Language::En);
        assert!(!question(&look, &t).contains(&t.get("cut")));
        look.arguments = vec!["-c".to_owned(), format!("{}harm", " ".repeat(5000))];
        let q = question(&look, &t);
        assert!(q.contains(&t.get("cut")) && !q.contains("harm\""), "{q}");
        look.credential = None;
        look.program = "x".repeat(10_000);
        let t = Texts::of(Language::En);
        let q = question(&look, &t);
        assert!(q.contains(&t.get("no_key")) && q.len() < 3000);
    }
}
