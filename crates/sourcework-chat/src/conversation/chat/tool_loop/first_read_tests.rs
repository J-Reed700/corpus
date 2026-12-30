//! The first read, run through the whole loop: it answers, or the turn goes
//! on as though it had not been asked.

use super::super::first_read::READ_ON;
use super::*;

const BEST: &str = "The best passages. When did the bridge open?";
const WHOLE: &str = "Every passage. When did the bridge open?";

fn turn() -> Turn<'static> {
    Turn {
        message: WHOLE,
        first_read: Some(BEST),
        sources: Vec::new(),
        time_budget: TURN_TIME,
        source: None,
    }
}

async fn ask(model: &Arc<Model>, rounds: usize, id: &str, turn: Turn<'_>) -> Run {
    let runtime = FakeRuntime {
        tools: Some(Web::with_pages_of(400)),
        ..FakeRuntime::default()
    };
    let tools = [tool("fetch_url_content")];
    run_turn(runtime, model, &tools, ROOMY, rounds, id, turn).await
}

fn shown(run: &Run) -> String {
    let mut text = String::new();
    for event in &run.events {
        if event.status.as_deref() == Some("retry_reset") {
            text.clear();
        }
        text.push_str(event.content.as_deref().unwrap_or_default());
    }
    text
}

fn ever_shown(run: &Run) -> String {
    run.events
        .iter()
        .filter_map(|event| event.content.as_deref())
        .collect()
}

#[tokio::test]
async fn an_answer_from_the_best_passages_ends_the_turn() {
    let model = Model::new([CompletionResponse::from_text("It opened in 1932.")]);
    let run = ask(&model, 5, "first-read-answers", turn()).await;

    let requests = model.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(last_text(&requests[0]), BEST);
    assert_eq!(shown(&run), "It opened in 1932.");
    let outcome = run.outcome.unwrap();
    assert_eq!(outcome.response, "It opened in 1932.");
    assert!(outcome.from_first_read);
    assert_eq!(outcome.timings.iterations, 1);
}

#[tokio::test]
async fn a_model_that_needs_more_is_sent_the_whole_request_and_the_word_is_never_shown() {
    for reply in [
        READ_ON,
        " READ_ON\n",
        "READ_ON.",
        "`READ_ON`",
        "**READ_ON**",
    ] {
        let model = Model::new([
            CompletionResponse::from_text(reply),
            CompletionResponse::from_text("It opened in 1932."),
        ]);
        let run = ask(&model, 5, "first-read-reads-on", turn()).await;

        let requests = model.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(last_text(&requests[1]), WHOLE);
        assert!(
            requests[1]
                .input()
                .iter()
                .all(|item| !item.text().contains(READ_ON) && !item.text().contains(BEST)),
            "nothing of the first read is carried on"
        );
        assert_eq!(ever_shown(&run), "It opened in 1932.");
        let outcome = run.outcome.unwrap();
        assert!(!outcome.from_first_read);
        assert_eq!(outcome.timings.iterations, 2);
        assert_eq!(outcome.response, "It opened in 1932.");
    }
}

#[tokio::test]
async fn answers_with_identifiers_containing_read_on_succeed_on_first_read() {
    for reply in [
        "READ_ONLY mode prevents writes.",
        "Use READ_ONCE(ptr) to load it safely.",
        "Set THREAD_ON to enable concurrency.",
    ] {
        let model = Model::new([CompletionResponse::from_text(reply)]);
        let run = ask(&model, 5, "first-read-ident", turn()).await;

        assert_eq!(model.requests().len(), 1);
        assert_eq!(shown(&run), reply);
        let outcome = run.outcome.unwrap();
        assert!(outcome.from_first_read);
        assert_eq!(outcome.timings.iterations, 1);
        assert_eq!(outcome.response, reply);
    }
}

#[tokio::test]
async fn a_first_read_cut_off_with_empty_text_falls_back_to_the_whole_request() {
    let mut empty = CompletionResponse::from_text("");
    empty.finish_reason = "length".into();
    // A cloud model ends the reply early; the bundled server returns an error.
    for (id, cut_off) in [
        ("first-read-cutoff", Scripted::Reply(empty)),
        ("first-read-server-cutoff", Scripted::CutOff),
    ] {
        let model = Model::new([
            cut_off,
            Scripted::Reply(CompletionResponse::from_text("It opened in 1932.")),
        ]);
        let run = ask(&model, 5, id, turn()).await;

        let requests = model.requests();
        assert_eq!(requests.len(), 2, "{id}");
        assert_eq!(last_text(&requests[1]), WHOLE);
        let outcome = run.outcome.unwrap();
        assert!(!outcome.from_first_read);
        assert_eq!(outcome.timings.iterations, 2);
        assert_eq!(outcome.response, "It opened in 1932.");
    }
}

/// A model that writes a sentence before the word has it taken back.
#[tokio::test]
async fn what_was_said_before_the_word_is_taken_back() {
    let model = Model::new([
        CompletionResponse::from_text("The passages do not say. READ_ON"),
        CompletionResponse::from_text("It opened in 1932."),
    ]);
    let run = ask(&model, 5, "first-read-takes-back", turn()).await;
    assert_eq!(shown(&run), "It opened in 1932.");
    assert_eq!(run.outcome.unwrap().response, "It opened in 1932.");
}

/// A tool call means the passages fell short. It is not run: what it would
/// look for may be among the passages not shown yet. No round is spent.
#[tokio::test]
async fn a_tool_call_reads_on_and_spends_no_round() {
    let model = Model::new([
        reads(&[PAGE_A]),
        reads(&[PAGE_B]),
        CompletionResponse::from_text("It opened in 1932."),
    ]);
    let run = ask(&model, 2, "first-read-calls", turn()).await;

    let requests = model.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(last_text(&requests[1]), WHOLE);
    assert!(results_mentioning(&requests[2], PAGE_A).is_empty());
    assert_eq!(results_mentioning(&requests[2], PAGE_B).len(), 1);
    assert_eq!(run.outcome.unwrap().timings.tool_call_count, 1);
}

#[tokio::test]
async fn a_first_read_the_deadline_cuts_off_leaves_the_whole_request_to_answer() {
    let model = Model::new([
        Scripted::After(
            Duration::from_secs(60),
            CompletionResponse::from_text("never finished"),
        ),
        // The fallback answer starts with READ_ON so a leaked hold would swallow it.
        Scripted::Reply(CompletionResponse::from_text(
            "READ_ON was never held here.",
        )),
    ]);
    let turn = Turn {
        time_budget: Duration::from_millis(300),
        ..turn()
    };
    let run = ask(&model, 5, "first-read-late", turn).await;
    assert_eq!(shown(&run), "READ_ON was never held here.");
    assert_eq!(
        run.outcome.unwrap().response,
        "READ_ON was never held here."
    );
    let requests = model.requests();
    assert!(requests[1]
        .input()
        .iter()
        .any(|item| item.text().contains(WHOLE)));
    assert!(requests[1].no_time_limit);
}
