//! What a recall card of each format may contain. Pure checks, run before
//! a card version is saved.
use crate::portability_dto::{LearningRecallCardFormat, LearningRecallContentDto};
use sourcework_core::shared::error::{AppError, Result};
use std::collections::HashSet;

fn invalid(message: impl Into<String>) -> AppError {
    AppError::InvalidInput(message.into())
}

/// What stands for a hidden passage of a cloze prompt.
const BLANK: &str = "＿＿＿＿";

/// The prompt as it is put to the learner: a cloze prompt is stored whole, so
/// its deletions are hidden. Longer ones go first, since one may hold another.
pub(crate) fn asked_prompt(prompt: &str, cloze_deletions: &[String]) -> String {
    let mut hidden: Vec<&str> = cloze_deletions
        .iter()
        .map(String::as_str)
        .filter(|deletion| !deletion.is_empty())
        .collect();
    hidden.sort_by_key(|deletion| std::cmp::Reverse(deletion.len()));
    hidden
        .into_iter()
        .fold(prompt.to_owned(), |text, deletion| hide(&text, deletion))
}

/// Hides `passage` wherever it stands as words of its own, so that hiding "is"
/// leaves "this" whole. One that only occurs inside longer text, as in
/// languages written without spaces, is hidden there.
fn hide(text: &str, passage: &str) -> String {
    let joins = |edge: Option<char>, neighbour: Option<char>| {
        edge.is_some_and(char::is_alphanumeric) && neighbour.is_some_and(char::is_alphanumeric)
    };
    let mut shown = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    let mut found = false;
    while let Some((lead, tail)) = rest.split_once(passage) {
        shown.push_str(lead);
        before = lead.chars().next_back().or(before);
        let inside_a_word = joins(before, passage.chars().next())
            || joins(passage.chars().next_back(), tail.chars().next());
        shown.push_str(if inside_a_word { passage } else { BLANK });
        found |= !inside_a_word;
        before = passage.chars().next_back();
        rest = tail;
    }
    if found {
        shown.push_str(rest);
        shown
    } else {
        text.replace(passage, BLANK)
    }
}

/// A card's question as it is put to the learner. `content_json` is its
/// recall profile's, which a card outside a course has none of.
pub(crate) fn asked_question(question: &str, content_json: Option<&str>) -> Result<String> {
    let Some(content_json) = content_json else {
        return Ok(question.to_owned());
    };
    let content: LearningRecallContentDto =
        serde_json::from_str(content_json).map_err(|error| {
            AppError::InvalidState(format!("Invalid saved recall content: {error}"))
        })?;
    Ok(asked_prompt(question, &content.cloze_deletions))
}

pub(crate) fn validate_content(
    format: LearningRecallCardFormat,
    content: &LearningRecallContentDto,
) -> Result<()> {
    if content.prompt.trim().is_empty() || content.answer.trim().is_empty() {
        return Err(invalid("A recall card needs a prompt and an answer."));
    }
    let invalid_multiple_choice = content.options.len() < 2
        || content
            .options
            .iter()
            .any(|choice| choice.trim().is_empty())
        || content
            .options
            .iter()
            .map(|choice| choice.trim().to_lowercase())
            .collect::<HashSet<_>>()
            .len()
            != content.options.len()
        || content
            .correct_option_index
            .is_none_or(|index| index >= content.options.len())
        || content
            .correct_option_index
            .and_then(|index| content.options.get(index))
            .is_none_or(|choice| choice.trim() != content.answer.trim());
    match format {
        LearningRecallCardFormat::MultipleChoice if invalid_multiple_choice => {
            return Err(invalid(
                "Multiple-choice recall needs at least 2 unique options and a valid correct option.",
            ));
        }
        LearningRecallCardFormat::MultipleChoice => {}
        _ if !content.options.is_empty() || content.correct_option_index.is_some() => {
            return Err(invalid(
                "Only multiple-choice recall cards can contain answer options.",
            ));
        }
        _ => {}
    }
    if format == LearningRecallCardFormat::Cloze {
        if content.cloze_deletions.is_empty()
            || content
                .cloze_deletions
                .iter()
                .any(|deletion| deletion.trim().is_empty() || !content.prompt.contains(deletion))
            || content
                .cloze_deletions
                .iter()
                .map(|deletion| deletion.trim().to_lowercase())
                .collect::<HashSet<_>>()
                .len()
                != content.cloze_deletions.len()
        {
            return Err(invalid(
                "Cloze deletions must be unique, non-empty text present in the prompt.",
            ));
        }
    } else if !content.cloze_deletions.is_empty() {
        return Err(invalid("Only cloze cards can contain cloze deletions."));
    }
    if format == LearningRecallCardFormat::CodePrediction
        && content
            .language
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        return Err(invalid("Code-prediction cards require a language name."));
    }
    if format != LearningRecallCardFormat::CodePrediction && content.language.is_some() {
        return Err(invalid(
            "Only code-prediction cards can name a programming language.",
        ));
    }
    Ok(())
}
