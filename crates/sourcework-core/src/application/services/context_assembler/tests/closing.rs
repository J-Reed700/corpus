//! Asking the same request with fewer of its documents.

use super::*;

fn planned() -> ContextPlan {
    let mut request = request(None, &[], 32_768);
    // Given out of rank order: the plan ranks them, and the shorter message
    // keeps the best by rank, not by position.
    request.document_evidence = [(0, 1.0), (1, 4.0), (2, 2.0), (3, 3.0)]
        .into_iter()
        .map(|(index, rank)| RankedEvidence {
            label: format!("Document {index}"),
            content: format!("What document {index} says."),
            rank,
        })
        .collect();
    assembler().assemble(&request).unwrap()
}

#[test]
fn a_shorter_message_keeps_the_best_documents_and_opens_as_the_whole_one_does() {
    let plan = planned();
    let whole = plan.messages.last().unwrap().text().into_owned();
    let closing = plan.closing.as_ref().unwrap();
    assert_eq!(closing.documents(), 4);

    let shorter = closing.with_best_documents(2, &[], |kept| format!("Asked of {kept:?}"));
    assert_eq!(shorter.documents, [1, 3]);
    let text = shorter.message.text().into_owned();
    assert!(text.ends_with("Asked of [1, 3]"), "{text}");
    assert!(!text.contains("Document 0") && !text.contains("Document 2"));

    let end_of_kept = whole.find("- Document 2").unwrap();
    let shared = whole
        .bytes()
        .zip(text.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    assert!(
        shared + 1 >= end_of_kept,
        "the shared start ends at {shared}, before the kept documents do ({end_of_kept})"
    );
}

/// Kept beside the best, not in place of one of them.
#[test]
fn a_shorter_message_keeps_the_documents_it_is_told_to_whatever_their_rank() {
    let plan = planned();
    let closing = plan.closing.as_ref().unwrap();
    // Document 0 ranks last of the four.
    let shorter = closing.with_best_documents(2, &[0], |_| QUESTION.to_owned());
    assert_eq!(shorter.documents, [0, 1, 3]);
}

#[test]
fn a_shorter_message_keeps_every_saved_memory() {
    let block = |label: &str, doc_index, memory: Option<&str>| KeptEvidenceBlock {
        label: label.into(),
        block: format!("- {label}"),
        doc_index,
        optional_memory_id: memory.map(str::to_owned),
    };
    let closing = ClosingMessage::new(
        render::FinalUserMessage::new(QUESTION, day()),
        vec![
            block("first", Some(0), None),
            block("second", Some(1), None),
            block("remembered", None, Some("m1")),
        ],
    );
    let shorter = closing.with_best_documents(1, &[], |_| QUESTION.to_owned());
    let text = shorter.message.text().into_owned();
    assert!(text.contains("- first") && text.contains("- remembered"));
    assert!(!text.contains("- second"));
    assert_eq!(shorter.documents, [0]);
}
