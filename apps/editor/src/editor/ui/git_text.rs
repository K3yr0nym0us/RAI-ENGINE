//! Git problems in the user's words.

use crate::editor::cli::Locale;
use crate::editor::git::GitProblem;
use crate::editor::i18n::tr;

pub(crate) fn problem_text(locale: Locale, problem: &GitProblem) -> String {
    let with_detail = |text: &'static str, detail: &str| format!("{} {detail}", tr(locale, text));
    match problem {
        GitProblem::Missing => tr(
            locale,
            "Git is not installed. Install it and reopen the editor.",
        )
        .to_string(),
        GitProblem::InsideOtherRepository => tr(
            locale,
            "This folder is inside another Git repository, so Git actions are disabled here.",
        )
        .to_string(),
        GitProblem::UnsafeConfig(key) => with_detail(
            "This repository's settings would run external programs, so Git actions are disabled:",
            key,
        ),
        GitProblem::NoIdentity => with_detail(
            "Git does not know who you are. Run these commands once:",
            "git config --global user.name \"Name\" · git config --global user.email \"you@example.com\"",
        ),
        GitProblem::NoRemote => tr(locale, "This project has no remote repository.").to_string(),
        GitProblem::Detached => tr(locale, "There is no current branch to push.").to_string(),
        GitProblem::TimedOut => tr(locale, "Git took too long and was stopped.").to_string(),
        GitProblem::Failed(detail) => with_detail("Git failed:", detail),
    }
}
