//! What the assembler says it will carry, against what it then carries.
//!
//! Recall searches only for what the prompt leaves out, so a wrong answer here
//! either hides a message from it or pays for one twice.

use super::*;
use crate::application::ports::conversation_memory::PreparedMemory;

fn transcript(messages: i64) -> Vec<SourceMessage> {
    (1..=messages)
        .map(|index| {
            let role = if index % 2 == 1 {
                SourceRole::User
            } else {
                SourceRole::Assistant
            };
            message(
                index,
                role,
                &format!("Turn {index}: {}", "detail ".repeat(60)),
            )
        })
        .collect()
}

/// The transcript messages a plan holds word for word, by sequence.
fn carried_by(plan: &ContextPlan, transcript: &[SourceMessage]) -> Vec<i64> {
    let sent = text_of(plan);
    transcript
        .iter()
        .filter(|source| sent.iter().any(|(_, content)| *content == source.content))
        .map(|source| source.sequence)
        .collect()
}

#[test]
fn the_messages_named_are_the_messages_carried() {
    let recent = transcript(40);
    let unanchored = snapshot(Vec::new(), Some("Earlier work summarized."), 40);
    let mut anchored = snapshot(Vec::new(), Some("Earlier work summarized."), 40);
    anchored.summary_through_sequence = Some(34);
    // Memory that must be carried takes room from the recent turns.
    let prepared = PreparedMemory {
        revisions: None,
        mandatory: vec!["Never deploy on a Friday. ".repeat(40)],
        optional: Vec::new(),
    };

    let mut sizes = std::collections::BTreeSet::new();
    for capacity in [4_096, 8_192, 16_384, 65_536] {
        for memory in [&unanchored, &anchored] {
            for prepared in [None, Some(&prepared)] {
                let mut base = request(Some(memory), &recent, capacity);
                base.recent_reaches_start = true;
                let named = assembler().carried_recent(&base, prepared).expect("window");
                let plan = assembler()
                    .assemble_with_memory(&base, prepared)
                    .expect("plan");

                let carried = carried_by(&plan, &recent);
                let expected: Vec<i64> = recent
                    .iter()
                    .map(|source| source.sequence)
                    .filter(|sequence| named.from_sequence.is_some_and(|from| *sequence >= from))
                    .collect();
                assert_eq!(carried, expected, "{capacity}: {named:?}");
                assert_eq!(
                    named.whole_transcript,
                    carried.len() == recent.len(),
                    "{capacity}: {named:?}"
                );
                sizes.insert(carried.len());
            }
        }
    }
    assert!(
        sizes.len() > 2 && sizes.contains(&recent.len()),
        "the sizes should cover a full window and several partial ones: {sizes:?}"
    );
}

#[test]
fn a_window_that_holds_every_candidate_is_not_the_whole_of_a_longer_conversation() {
    let recent = transcript(4);
    let memory = snapshot(Vec::new(), None, 4);
    let mut base = request(Some(&memory), &recent, 65_536);

    base.recent_reaches_start = false;
    let named = assembler().carried_recent(&base, None).expect("window");
    assert_eq!(named.from_sequence, Some(1));
    assert!(!named.whole_transcript);

    base.recent_reaches_start = true;
    let named = assembler().carried_recent(&base, None).expect("window");
    assert!(named.whole_transcript);
}
